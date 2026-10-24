//! Explicit miter and patch junctions for two adjacent cage edges at a quad corner.
use super::*;
use quad_chain_bevel::{add_checked_face, source_normal};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Junction {
    Miter,
    Patch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// Physical travel along each radial source edge, less than half its length.
    /// Two corresponding fractions define a bilinear sample in every quadrant;
    /// this is not a perpendicular or geodesic offset distance.
    pub width: f64,
    pub profile: Vec<[f64; 2]>,
    pub junction: Junction,
}

#[derive(Clone)]
pub(super) struct Sample {
    pub(super) position: [f64; 3],
    pub(super) uv: [f32; 2],
    pub(super) uv1: Option<[f32; 2]>,
    pub(super) color: Option<[f32; 4]>,
}
pub(super) fn blend<const N: usize>(v: &[[f32; N]], w: &[f64]) -> Result<[f32; N], ModelError> {
    boundary_resample::interpolate(
        v,
        &w.iter()
            .enumerate()
            .map(|(i, &x)| (i, x))
            .collect::<Vec<_>>(),
    )
}
fn length(v: [f64; 3]) -> f64 {
    dot(v, v).sqrt()
}
pub(super) fn sample(
    source: &PolyMesh,
    owner: FaceId,
    center: VertexId,
    width: f64,
) -> Result<Sample, ModelError> {
    let face = &source.faces[&owner];
    let i = face.vertices.iter().position(|&v| v == center).unwrap();
    let ids: [VertexId; 4] = std::array::from_fn(|k| face.vertices[(i + k) % 4]);
    let c = source.vertices[&center].map(f64::from);
    let distances: [f64; 2] = [ids[1], ids[3]].map(|v| {
        length(std::array::from_fn(|k| {
            f64::from(source.vertices[&v][k]) - c[k]
        }))
    });
    if distances
        .iter()
        .any(|&d| !d.is_finite() || width >= 0.5 * d)
    {
        return Err(unsupported(
            "quad corner bevel width must be less than half every radial edge",
        ));
    }
    let [x, y] = distances.map(|d| width / d);
    let w = [(1. - x) * (1. - y), x * (1. - y), x * y, (1. - x) * y];
    let field = |values: &Vec<[f32; 2]>| -> Result<[f32; 2], ModelError> {
        blend(&std::array::from_fn::<_, 4, _>(|k| values[(i + k) % 4]), &w)
    };
    Ok(Sample {
        position: std::array::from_fn(|k| {
            (0..4)
                .map(|j| w[j] * f64::from(source.vertices[&ids[j]][k]))
                .sum()
        }),
        uv: field(&face.corner_uvs)?,
        uv1: source
            .game_attributes
            .uv1
            .get(&owner)
            .map(field)
            .transpose()?,
        color: source
            .game_attributes
            .colors
            .get(&owner)
            .map(|values| blend(&std::array::from_fn::<_, 4, _>(|k| values[(i + k) % 4]), &w))
            .transpose()?,
    })
}

/// The selected radial edges meet on one source quad. The complete center star
/// consists of four quads and a simple eight-vertex boundary. Both arm ends taper
/// to their retained radial vertices. No arbitrary junction network is inferred.
///
/// Let I/O be the bilinear samples in the inner/opposite source quads, and K_A,
/// K_B the other two quadrant samples. Miter uses C+l*(I-C)+r*(O-C) for both
/// arms. Patch adds 0.5*(1-l-r)*(K_arm-C) separately and fills the resulting lens.
/// Shoulder boundary fields are retained. Inner/opposite shoulders sample their
/// own UV charts; the other shoulders transport their original center UVs.
/// Colors at shared moved corners sample I/O's quadrant consistently. Band/patch
/// UV channels receive independent unit charts.
pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let s = params.profile.len();
    if !params.width.is_finite()
        || params.width <= 0.
        || !(2..=17).contains(&s)
        || params.profile.first() != Some(&[1., 0.])
        || params.profile.last() != Some(&[0., 1.])
        || params
            .profile
            .iter()
            .any(|p| p.iter().any(|x| !x.is_finite() || *x < 0.) || p[0] + p[1] > 1.)
        || params
            .profile
            .windows(2)
            .any(|p| p[0][0] <= p[1][0] || p[0][1] >= p[1][1])
    {
        return Err(invalid(
            "quad corner bevel requires positive finite width and 2..17 strictly progressing convex profile samples from [1,0] to [0,1]",
        ));
    }
    if params.junction == Junction::Patch
        && (s < 3 || params.profile[1..s - 1].iter().any(|p| p[0] + p[1] >= 1.))
    {
        return Err(invalid(
            "quad corner patch requires at least three samples and strictly interior intermediate profile weights",
        ));
    }
    if edges.len() != 2 || edges[0] == edges[1] {
        return Err(invalid(
            "quad corner bevel requires exactly two distinct adjacent edges",
        ));
    }
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .ok_or_else(|| invalid("missing quad corner bevel edge"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let common = selected[0]
        .vertices
        .iter()
        .copied()
        .filter(|v| selected[1].vertices.contains(v))
        .collect::<Vec<_>>();
    if common.len() != 1 {
        return Err(unsupported(
            "quad corner bevel edges must share exactly one center",
        ));
    }
    let center = common[0];
    let tips = selected
        .iter()
        .map(|e| *e.vertices.iter().find(|&&v| v != center).unwrap())
        .collect::<BTreeSet<_>>();
    if source.edges.len() > 32768
        || source.vertices.len().saturating_add(2 * s) > 16384
        || source.faces.len().saturating_add(3 * (s - 1) + 4) > 4096
    {
        return Err(unsupported(
            "quad corner bevel exceeds source/output resource bounds",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let incident = source
        .faces
        .iter()
        .filter_map(|(&id, f)| f.vertices.contains(&center).then_some(id))
        .collect::<Vec<_>>();
    if incident.len() != 4
        || source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&center))
            .count()
            != 4
    {
        return Err(unsupported(
            "quad corner bevel requires a complete valence-four center star",
        ));
    }
    let mut quadrants = BTreeMap::new();
    for &id in &incident {
        let f = &source.faces[&id];
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(unsupported(
                "quad corner bevel center star must contain only quads",
            ));
        }
        let k = f.vertices.iter().position(|&v| v == center).unwrap();
        quadrants.insert(
            f.vertices[(k + 1) % 4],
            (id, f.vertices[(k + 2) % 4], f.vertices[(k + 3) % 4]),
        );
    }
    if quadrants.len() != 4 {
        return Err(unsupported(
            "quad corner bevel requires an oriented disk star",
        ));
    }
    let inner = quadrants
        .iter()
        .find(|(a, (_, _, b))| tips.contains(a) && tips.contains(b))
        .map(|(&a, _)| a)
        .ok_or_else(|| {
            unsupported("quad corner bevel selected edges must be adjacent, not opposite")
        })?;
    let mut radial = vec![inner];
    let mut owners = vec![];
    let mut outer = vec![];
    for i in 0..4 {
        let &(owner, opposite, next) = quadrants
            .get(&radial[i])
            .ok_or_else(|| unsupported("quad corner bevel star is not connected and oriented"))?;
        owners.push(owner);
        outer.push(opposite);
        radial.push(next);
    }
    if radial[4] != radial[0]
        || radial[..4]
            .iter()
            .copied()
            .chain(outer.iter().copied())
            .collect::<BTreeSet<_>>()
            .len()
            != 8
    {
        return Err(unsupported(
            "quad corner bevel requires a simple eight-vertex outer star boundary",
        ));
    }
    radial.pop();
    let base = &source.faces[&owners[0]];
    let has_uv1 = source.game_attributes.uv1.contains_key(&owners[0]);
    let has_color = source.game_attributes.colors.contains_key(&owners[0]);
    let mut shared_colors = BTreeMap::new();
    for &owner in &owners {
        let f = &source.faces[&owner];
        if f.material != base.material
            || f.shading != base.shading
            || source.game_attributes.uv1.contains_key(&owner) != has_uv1
            || source.game_attributes.colors.contains_key(&owner) != has_color
        {
            return Err(unsupported(
                "quad corner bevel requires uniform material/shading and channel presence across its star",
            ));
        }
        if let Some(colors) = source.game_attributes.colors.get(&owner) {
            for (&v, &color) in f.vertices.iter().zip(colors) {
                if shared_colors
                    .insert(v, color)
                    .is_some_and(|old| old != color)
                {
                    return Err(unsupported(
                        "quad corner bevel cannot merge conflicting shared-vertex colors",
                    ));
                }
            }
        }
    }
    for &e in edges {
        if source.edges[&e].seam || source.edges[&e].crease != 0. {
            return Err(unsupported(
                "quad corner bevel rejects seam/crease on retired selected edges",
            ));
        }
    }
    let samples = owners
        .iter()
        .map(|&owner| sample(source, owner, center, params.width))
        .collect::<Result<Vec<_>, _>>()?;
    let c = source.vertices[&center].map(f64::from);
    let mut mesh = source.clone();
    for &id in &owners {
        mesh.faces.remove(&id);
        mesh.game_attributes.uv1.remove(&id);
        mesh.game_attributes.colors.remove(&id);
    }
    mesh.vertices.remove(&center);
    let mut targets = BTreeMap::new();
    let mut colors = BTreeMap::new();
    let mut rows = [vec![], vec![]];
    let mut new_point = |mesh: &mut PolyMesh,
                         position: [f64; 3],
                         color: Option<[f32; 4]>|
     -> Result<VertexId, ModelError> {
        let id = add_vertex(mesh, boundary_extrude::represented(position, params.width)?)?;
        targets.insert(id, position);
        if let Some(value) = color {
            colors.insert(id, value);
        }
        Ok(id)
    };
    for (j, p) in params.profile.iter().enumerate() {
        let q = 1. - p[0] - p[1];
        for arm in 0..2 {
            if arm == 1 && (params.junction == Junction::Miter || j == 0 || j + 1 == s) {
                rows[1].push(rows[0][j]);
                continue;
            }
            let side = if arm == 0 { 3 } else { 1 };
            let position = std::array::from_fn(|k| {
                c[k] + p[0] * (samples[0].position[k] - c[k])
                    + p[1] * (samples[2].position[k] - c[k])
                    + if params.junction == Junction::Patch {
                        0.5 * q * (samples[side].position[k] - c[k])
                    } else {
                        0.
                    }
            });
            let color = if has_color {
                Some(blend(
                    &[
                        samples[0].color.unwrap(),
                        samples[2].color.unwrap(),
                        if params.junction == Junction::Patch {
                            blend(
                                &[shared_colors[&center], samples[side].color.unwrap()],
                                &[0.5, 0.5],
                            )?
                        } else {
                            shared_colors[&center]
                        },
                    ],
                    &[p[0], p[1], q],
                )?)
            } else {
                None
            };
            rows[arm].push(new_point(&mut mesh, position, color)?);
        }
    }
    let mut roles: BTreeMap<String, Vec<FaceId>> = [
        "faces",
        "bevel",
        "shoulders",
        "tips",
        "junction",
        "arm_a",
        "arm_b",
    ]
    .into_iter()
    .map(|x| (x.into(), vec![]))
    .collect();
    let mut provenance = BTreeMap::new();
    let mut band_edges = BTreeSet::new();
    let mut policies = BTreeMap::new();
    for i in 0..4 {
        let owner = owners[i];
        let parent = &source.faces[&owner];
        let endpoint = if i == 0 { 0 } else { s - 1 };
        let sampled_corner = &samples[if i == 0 { 0 } else { 2 }];
        let center_corner = parent.vertices.iter().position(|&v| v == center).unwrap();
        let transported_uv = if i == 0 || i == 2 {
            sampled_corner.uv
        } else {
            parent.corner_uvs[center_corner]
        };
        let vertices = vec![rows[0][endpoint], radial[i], outer[i], radial[(i + 1) % 4]];
        let indices = vertices
            .iter()
            .map(|v| parent.vertices.iter().position(|w| w == v))
            .collect::<Vec<_>>();
        let uv = indices
            .iter()
            .map(|i| i.map_or(transported_uv, |k| parent.corner_uvs[k]))
            .collect();
        let (id, _) = add_checked_face(
            &mut mesh,
            vertices.clone(),
            uv,
            parent,
            &targets,
            source_normal(source, owner)?,
        )?;
        if has_uv1 {
            let field = &source.game_attributes.uv1[&owner];
            let transported_uv1 = if i == 0 || i == 2 {
                sampled_corner.uv1.unwrap()
            } else {
                field[center_corner]
            };
            mesh.game_attributes.uv1.insert(
                id,
                indices
                    .iter()
                    .map(|i| i.map_or(transported_uv1, |k| field[k]))
                    .collect(),
            );
        }
        if has_color {
            let field = &source.game_attributes.colors[&owner];
            mesh.game_attributes.colors.insert(
                id,
                indices
                    .iter()
                    .map(|i| i.map_or(sampled_corner.color.unwrap(), |k| field[k]))
                    .collect(),
            );
        }
        roles.get_mut("faces").unwrap().push(id);
        roles.get_mut("shoulders").unwrap().push(id);
        provenance.insert(id, vec![owner]);
    }
    let normals = owners
        .iter()
        .map(|&id| source_normal(source, id))
        .collect::<Result<Vec<_>, _>>()?;
    for arm in 0..2 {
        let tip = radial[arm];
        let adjacent = if arm == 0 { 3 } else { 1 };
        let normal = std::array::from_fn(|k| normals[0][k] + normals[adjacent][k]);
        for j in 0..s - 1 {
            let vertices = if arm == 0 {
                vec![tip, rows[arm][j], rows[arm][j + 1]]
            } else {
                vec![tip, rows[arm][j + 1], rows[arm][j]]
            };
            let uv = vec![[0., 0.], [1., 0.], [0., 1.]];
            let (id, _) =
                add_checked_face(&mut mesh, vertices.clone(), uv, base, &targets, normal)?;
            if has_uv1 {
                mesh.game_attributes
                    .uv1
                    .insert(id, mesh.faces[&id].corner_uvs.clone());
            }
            if has_color {
                mesh.game_attributes.colors.insert(
                    id,
                    vertices
                        .iter()
                        .map(|v| colors.get(v).copied().unwrap_or_else(|| shared_colors[v]))
                        .collect(),
                );
            }
            for k in 0..3 {
                band_edges.insert(key([vertices[k], vertices[(k + 1) % 3]]));
            }
            for role in [
                "faces",
                "bevel",
                "tips",
                if arm == 0 { "arm_a" } else { "arm_b" },
            ] {
                roles.get_mut(role).unwrap().push(id);
            }
            roles.entry(format!("profile_{j}")).or_default().push(id);
            provenance.insert(id, vec![owners[0], owners[adjacent]]);
        }
    }
    if params.junction == Junction::Patch {
        let normal = std::array::from_fn(|k| normals.iter().map(|n| n[k]).sum());
        for j in 0..s - 1 {
            let vertices = vec![rows[0][j], rows[1][j], rows[1][j + 1], rows[0][j + 1]];
            let (id, keep) = add_checked_face(
                &mut mesh,
                vertices.clone(),
                vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                base,
                &targets,
                normal,
            )?;
            if has_uv1 {
                mesh.game_attributes
                    .uv1
                    .insert(id, mesh.faces[&id].corner_uvs.clone());
            }
            if has_color {
                mesh.game_attributes
                    .colors
                    .insert(id, keep.iter().map(|&k| colors[&vertices[k]]).collect());
            }
            for k in 0..4 {
                if vertices[k] != vertices[(k + 1) % 4] {
                    band_edges.insert(key([vertices[k], vertices[(k + 1) % 4]]));
                }
            }
            for role in ["faces", "bevel", "junction"] {
                roles.get_mut(role).unwrap().push(id);
            }
            roles.entry(format!("profile_{j}")).or_default().push(id);
            provenance.insert(id, owners.clone());
        }
    }
    for &v in &radial[2..] {
        let old = source
            .edges
            .values()
            .find(|e| key(e.vertices) == key([center, v]))
            .unwrap();
        policies.insert(key([rows[0][s - 1], v]), (old.seam, old.crease));
    }
    rebuild_edges(&mut mesh)?;
    for e in mesh.edges.values_mut() {
        if band_edges.contains(&key(e.vertices)) {
            e.seam = true;
        }
        if let Some(&(seam, crease)) = policies.get(&key(e.vertices)) {
            e.seam = seam;
            e.crease = crease;
        }
    }
    for (&id, old) in &source.edges {
        if let Some(retained) = mesh.edges.get(&id)
            && old != retained
        {
            return Err(unsupported(
                "quad corner bevel changed retained edge policy",
            ));
        }
    }
    boundary_resample::audit(&mesh, &targets, &roles["faces"])?;
    spatial::reject_intersections_with_positions(&mesh, &targets)?;
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    for (j, (&a, &b)) in rows[0].iter().zip(&rows[1]).enumerate() {
        let mut vertices = vec![a, b];
        vertices.sort();
        vertices.dedup();
        let pairs = if vertices.len() == 2 {
            BTreeSet::from([key([vertices[0], vertices[1]])])
        } else {
            BTreeSet::new()
        };
        result.vertex_roles.insert(format!("profile_{j}"), vertices);
        boundary_extrude::install_edge_role(&mut result, &format!("profile_{j}"), &pairs);
    }
    for (name, j) in [("rail_inner", 0), ("rail_outer", s - 1)] {
        let point = rows[0][j];
        result.vertex_roles.insert(name.into(), vec![point]);
        let pairs = [key([radial[0], point]), key([radial[1], point])]
            .into_iter()
            .collect();
        boundary_extrude::install_edge_role(&mut result, name, &pairs);
    }
    let tips = vec![radial[0], radial[1]];
    result.vertex_roles.insert("tips".into(), tips.clone());
    let pairs = band_edges
        .into_iter()
        .filter(|p| p.iter().any(|v| tips.contains(v)))
        .collect();
    boundary_extrude::install_edge_role(&mut result, "tips", &pairs);
    Ok(result)
}
