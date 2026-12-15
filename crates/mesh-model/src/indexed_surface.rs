//! Authored indexed polygon surfaces, retained without welding or topology repair.
use super::*;

pub const MAX_VERTICES: usize = 16_384;
pub const MAX_FACES: usize = 16_384;
pub const MAX_CORNERS: usize = 65_536;
pub const MAX_FACE_CORNERS: usize = 64;
pub const MAX_GROUPS: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T = f64> {
    pub positions: Vec<[T; 3]>,
    /// Zero-based positions indices, one boundary per polygon; winding is authored.
    pub faces: Vec<Vec<u32>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub face_groups: BTreeMap<String, Vec<u32>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub vertex_groups: BTreeMap<String, Vec<u32>>,
    pub coordinate_bound: T,
    pub max_rounding_error: T,
    pub material: u32,
}
impl<T> Params<T> {
    /// Bound work and validate all recipe-local references before conversion/allocation.
    pub fn check_structure(&self) -> Result<usize, ModelError> {
        if !(3..=MAX_VERTICES).contains(&self.positions.len())
            || !(1..=MAX_FACES).contains(&self.faces.len())
        {
            return Err(unsupported(
                "indexed_surface requires 3..16384 positions and 1..16384 faces",
            ));
        }
        let mut corners = 0usize;
        let mut used = vec![false; self.positions.len()];
        for face in &self.faces {
            if !(3..=MAX_FACE_CORNERS).contains(&face.len()) {
                return Err(unsupported(
                    "indexed_surface polygon requires 3..64 corners",
                ));
            }
            corners = corners
                .checked_add(face.len())
                .ok_or_else(|| unsupported("indexed_surface corner overflow"))?;
            if corners > MAX_CORNERS {
                return Err(unsupported("indexed_surface exceeds 65536 corners"));
            }
            let mut unique = BTreeSet::new();
            for &index in face {
                let Some(slot) = used.get_mut(index as usize) else {
                    return Err(invalid("indexed_surface face index out of range"));
                };
                if !unique.insert(index) {
                    return Err(invalid("indexed_surface repeats a vertex in a face"));
                }
                *slot = true;
            }
        }
        if used.contains(&false) {
            return Err(invalid(
                "indexed_surface requires every supplied position to be used",
            ));
        }
        let mut memberships = 0usize;
        for (groups, count) in [
            (&self.face_groups, self.faces.len()),
            (&self.vertex_groups, self.positions.len()),
        ] {
            if groups.len() > MAX_GROUPS {
                return Err(unsupported("indexed_surface exceeds 64 groups per domain"));
            }
            for (name, indices) in groups {
                if name.is_empty()
                    || name.len() > 64
                    || !name.as_bytes()[0].is_ascii_alphabetic()
                    || !name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                {
                    return Err(invalid(
                        "indexed_surface group names require 1..64 ASCII letters/digits/underscores starting with a letter",
                    ));
                }
                memberships = memberships.saturating_add(indices.len());
                if memberships > MAX_CORNERS {
                    return Err(unsupported(
                        "indexed_surface exceeds 65536 group memberships",
                    ));
                }
                if indices.is_empty()
                    || indices.iter().any(|&i| i as usize >= count)
                    || indices.iter().copied().collect::<BTreeSet<_>>().len() != indices.len()
                {
                    return Err(invalid(
                        "indexed_surface group requires nonempty unique in-range indices",
                    ));
                }
            }
        }
        Ok(corners)
    }
}

pub(crate) fn build(source: &PolyMesh, p: &Params) -> Result<OperationPlan, ModelError> {
    let corners = p.check_structure()?;
    if !p.coordinate_bound.is_finite()
        || p.coordinate_bound <= 0.
        || !p.max_rounding_error.is_finite()
        || p.max_rounding_error < 0.
    {
        return Err(invalid(
            "indexed_surface requires positive finite coordinate_bound and nonnegative finite max_rounding_error",
        ));
    }
    let triangles = corners - 2 * p.faces.len();
    let existing_triangles = source
        .faces
        .values()
        .try_fold(0usize, |total, f| {
            total
                .checked_add(f.vertices.len().saturating_sub(2))?
                .checked_add(f.hole_starts.len().checked_mul(2)?)
        })
        .ok_or_else(|| unsupported("indexed_surface source triangle budget overflow"))?;
    if source.vertices.len().saturating_add(p.positions.len()) > 100_000
        || source.faces.len().saturating_add(p.faces.len()) > 100_000
        || existing_triangles.saturating_add(triangles) > spatial::MAX_TRIANGLES
    {
        return Err(unsupported(
            "indexed_surface exceeds entity or derived triangle budgets",
        ));
    }
    source
        .next_id
        .checked_add((p.positions.len() + p.faces.len() + corners) as u64)
        .ok_or_else(|| invalid("indexed_surface ID capacity exhausted"))?;
    validate(source)?;
    let mut positions = Vec::with_capacity(p.positions.len());
    for authored in &p.positions {
        let mut represented = [0.; 3];
        for k in 0..3 {
            represented[k] =
                mesh_core::checked_f32(authored[k], p.coordinate_bound, p.max_rounding_error)
                    .map_err(|_| {
                        unsupported("indexed_surface coordinate exceeds authored precision bounds")
                    })?;
            if authored[k] != 0. && represented[k] == 0. {
                return Err(unsupported("indexed_surface coordinate underflows f32"));
            }
        }
        positions.push(represented);
    }
    let mut mesh = source.clone();
    let ids = positions
        .into_iter()
        .map(|q| add_vertex(&mut mesh, q))
        .collect::<Result<Vec<_>, _>>()?;
    let mut faces = Vec::with_capacity(p.faces.len());
    for face in &p.faces {
        // Ordinary polygons retain native planarity, triangulation and contact
        // guards. A caller must explicitly author triangles for a warped patch.
        faces.push(add_face(
            &mut mesh,
            face.iter().map(|&i| ids[i as usize]).collect(),
            vec![[0., 0.]; face.len()],
            p.material,
        )?);
    }
    rebuild_edges(&mut mesh)?;
    validate(&mesh)?;
    let mut roles = BTreeMap::from([
        ("faces".into(), faces.clone()),
        ("surface".into(), faces.clone()),
    ]);
    for (name, indices) in &p.face_groups {
        roles.insert(
            format!("group_{name}"),
            indices.iter().map(|&i| faces[i as usize]).collect(),
        );
    }
    let mut plan = game::explicit_plan(source, mesh, roles)?;
    plan.vertex_roles.insert("points".into(), ids.clone());
    for (name, indices) in &p.vertex_groups {
        plan.vertex_roles.insert(
            format!("group_{name}"),
            indices.iter().map(|&i| ids[i as usize]).collect(),
        );
    }
    Ok(plan)
}
