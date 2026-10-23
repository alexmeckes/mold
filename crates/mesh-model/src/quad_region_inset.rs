//! Authored spatial rings around a connected quad disk, retaining cap connectivity.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub boundary_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    /// Each ring follows source boundary winding, starting at boundary_anchor.
    /// Coordinates are authored world-space positions, never physical offsets.
    pub rings: Vec<Vec<[f32; 3]>>,
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_with_cap(source, faces, params, None)
}

pub(crate) fn build_with_cap(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
    cap_interior: Option<&BTreeMap<VertexId, [f32; 3]>>,
) -> Result<OperationPlan, ModelError> {
    if !(2..=32).contains(&faces.len()) || !(1..=4).contains(&params.rings.len()) {
        return Err(invalid(
            "quad region inset requires 2..32 source quads and 1..4 authored rings",
        ));
    }
    if source.edges.len() > 32768 || source.vertices.len() > 16384 || source.faces.len() > 4096 {
        return Err(unsupported(
            "quad region inset exceeds source topology budgets",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("quad region inset faces must be distinct"));
    }
    let original = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "quad region inset requires quads without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&original, None)?;
    if !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || params.boundary_anchor.iter().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "quad region inset requires finite anchor and positive tolerance",
        ));
    }
    let matches = boundary
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let d = sub(source.vertices[v], params.boundary_anchor);
            (dot(d, d) <= f64::from(params.anchor_tolerance).powi(2)).then_some(i)
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(invalid(
            "quad region inset anchor must identify exactly one boundary vertex",
        ));
    }
    boundary.rotate_left(matches[0]);
    let n = boundary.len();
    if params.rings.iter().any(|r| r.len() != n) {
        return Err(invalid(
            "quad region inset rings must match source boundary count",
        ));
    }
    let boundary_set = boundary.iter().copied().collect::<BTreeSet<_>>();
    let interior = original
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .difference(&boundary_set)
        .copied()
        .collect::<Vec<_>>();
    let guide_count = params.rings.len() * n + interior.len();
    let face_count = params.rings.len() * n + faces.len();
    if !(4..=64).contains(&n)
        || guide_count > 64
        || face_count > 64
        || source.vertices.len().saturating_add(guide_count) > 16384
        || source.faces.len().saturating_add(face_count) > 4096
    {
        return Err(unsupported(
            "quad region inset exceeds 64 guides/output quads or topology budgets",
        ));
    }
    let mut points = params.rings.iter().flatten().copied().collect::<Vec<_>>();
    points.extend(
        interior
            .iter()
            .map(|v| cap_interior.map_or(source.vertices[v], |positions| positions[v])),
    );
    let mut quads = vec![];
    for ring in 0..params.rings.len() {
        for i in 0..n {
            quads.push([
                (ring * n + i) as u32,
                (ring * n + (i + 1) % n) as u32,
                ((ring + 1) * n + (i + 1) % n) as u32,
                ((ring + 1) * n + i) as u32,
            ]);
        }
    }
    let band_count = quads.len();
    let cap_indices = boundary
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, (params.rings.len() * n + i) as u32))
        .chain(
            interior
                .iter()
                .enumerate()
                .map(|(i, &v)| (v, ((params.rings.len() + 1) * n + i) as u32)),
        )
        .collect::<BTreeMap<_, _>>();
    quads.extend(
        original
            .iter()
            .map(|q| std::array::from_fn(|i| cap_indices[&q[i]])),
    );
    let mut plan = quad_junction::build(
        source,
        faces,
        &quad_junction::QuadJunctionPatch {
            boundary_anchor: params.boundary_anchor,
            anchor_tolerance: params.anchor_tolerance,
            interior_points: points,
            topology: quad_junction::QuadJunctionTopology::Authored { quads },
            reference: None,
        },
    )?;
    let added = plan.output_roles["faces"].clone();
    plan.output_roles
        .insert("band".into(), added[..band_count].to_vec());
    plan.output_roles
        .insert("cap".into(), added[band_count..].to_vec());
    for (i, group) in added[..band_count].chunks(n).enumerate() {
        plan.output_roles
            .insert(format!("band_{}", i + 1), group.to_vec());
    }
    let all = boundary
        .iter()
        .copied()
        .chain(plan.vertex_roles["interior"].iter().copied())
        .collect::<Vec<_>>();
    let mut all_pairs = BTreeSet::new();
    for i in 0..=params.rings.len() {
        let vertices = all[i * n..(i + 1) * n].to_vec();
        let pairs = (0..n)
            .map(|k| key([vertices[k], vertices[(k + 1) % n]]))
            .collect::<BTreeSet<_>>();
        all_pairs.extend(&pairs);
        boundary_extrude::install_edge_role(&mut plan, &format!("loop_{i}"), &pairs);
        plan.vertex_roles
            .insert(format!("loop_{i}"), vertices.clone());
        if i == 0 || i == params.rings.len() {
            let name = if i == 0 { "outer" } else { "inner" };
            boundary_extrude::install_edge_role(&mut plan, name, &pairs);
            plan.vertex_roles.insert(name.into(), vertices);
        }
    }
    boundary_extrude::install_edge_role(&mut plan, "loops", &all_pairs);
    Ok(plan)
}
