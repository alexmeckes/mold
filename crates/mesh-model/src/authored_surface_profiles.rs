//! Authored projected paths construct conforming profiled quad networks.
//! The selected disk is replaced; its represented source supplies height and fields.
use super::*;

mod contour;
mod finishing;
mod flat;
mod interior;
mod shoulder;
pub use finishing::{
    Ending, EndingStyle, FinishedParams, InteriorFill, InteriorGuide, JunctionBlend, Outlet,
};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AuthoredSurfaceProfileParams")]
pub struct Params<S = f64> {
    pub nodes: Vec<Node<S>>,
    pub paths: Vec<Path>,
    pub section: Section<S>,
    pub turn_segments: u32,
    pub direction: [S; 3],
    pub max_normal_angle_degrees: S,
    pub max_source_deviation: S,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AuthoredSurfaceProfileNode")]
pub struct Node<S = f64> {
    pub position: [S; 3],
    pub radius: S,
    pub width: Option<S>,
    pub floor_width: Option<S>,
    pub depth: Option<S>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Path {
    pub nodes: Vec<u32>,
    pub closed: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "AuthoredSurfaceProfileSection")]
pub struct Section<S = f64> {
    pub width: S,
    pub floor_width: S,
    pub depth: S,
    pub wall_profile: Vec<quad_profile_network::WallKnot<S>>,
    pub floor_collar: S,
    pub shoulder_collar: S,
    pub max_displacement: S,
}
#[derive(Clone)]
struct Point {
    q: [f64; 2],
    z: f64,
}
fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}
fn cross2(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
fn mix(a: [f64; 2], b: [f64; 2], t: f64) -> [f64; 2] {
    std::array::from_fn(|k| a[k] + t * (b[k] - a[k]))
}
#[derive(Clone)]
struct Triangle {
    face: FaceId,
    corners: [usize; 3],
    vertices: [VertexId; 3],
    q: [[f64; 2]; 3],
    p: [[f64; 3]; 3],
}
fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn area(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn weights(q: [f64; 2], t: [[f64; 2]; 3]) -> [f64; 3] {
    let d = area(t[0], t[1], t[2]);
    [
        area(q, t[1], t[2]) / d,
        area(t[0], q, t[2]) / d,
        area(t[0], t[1], q) / d,
    ]
}
fn clip(mut poly: Vec<[f64; 2]>, triangle: [[f64; 2]; 3]) -> Vec<[f64; 2]> {
    for i in 0..3 {
        let a = triangle[i];
        let b = triangle[(i + 1) % 3];
        let old = std::mem::take(&mut poly);
        if old.is_empty() {
            break;
        }
        for j in 0..old.len() {
            let p = old[j];
            let q = old[(j + 1) % old.len()];
            let ap = area(a, b, p);
            let aq = area(a, b, q);
            if ap >= 0. {
                poly.push(p);
            }
            if (ap < 0.) != (aq < 0.) {
                let t = ap / (ap - aq);
                poly.push(std::array::from_fn(|k| p[k] + t * (q[k] - p[k])));
            }
        }
    }
    poly
}
fn polygon_area(p: &[[f64; 2]]) -> f64 {
    if p.len() < 3 {
        return 0.;
    }
    (1..p.len() - 1)
        .map(|i| area(p[0], p[i], p[i + 1]))
        .sum::<f64>()
        * 0.5
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_impl(source, faces, params, None)
}

pub fn build_finished(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &FinishedParams,
) -> Result<OperationPlan, ModelError> {
    finishing::validate(params)?;
    build_impl(source, faces, &params.base, Some(params))
}

fn build_impl(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
    finishing: Option<&FinishedParams>,
) -> Result<OperationPlan, ModelError> {
    boundary_extrude::source_budget(source)?;
    validate(source)?;
    if source.edges.len() > 32768 {
        return Err(unsupported("surface network source edge budget exceeded"));
    }
    if !(1..=256).contains(&faces.len())
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
        || !params.direction.iter().all(|x| x.is_finite())
        || !params.max_normal_angle_degrees.is_finite()
        || params.max_normal_angle_degrees <= 0.
        || params.max_normal_angle_degrees > 60.
        || !params.max_source_deviation.is_finite()
        || params.max_source_deviation <= 0.
    {
        return Err(invalid(
            "surface network requires bounded distinct selections, nonzero direction, angle in (0,60], and positive source deviation",
        ));
    }
    let length = dot(params.direction, params.direction).sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(invalid("surface chart direction must be nonzero finite"));
    }
    let n = params.direction.map(|x| x / length);
    let first_position = source
        .faces
        .get(&faces[0])
        .and_then(|f| f.vertices.first())
        .and_then(|v| source.vertices.get(v))
        .ok_or_else(|| invalid("missing source face"))?
        .map(f64::from);
    let mut lower = first_position;
    let mut upper = first_position;
    for id in faces {
        let face = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing surface patch face"))?;
        for v in &face.vertices {
            let p = source.vertices[v].map(f64::from);
            for k in 0..3 {
                lower[k] = lower[k].min(p[k]);
                upper[k] = upper[k].max(p[k]);
            }
        }
    }
    // A centered chart minimizes avoidable f32 coordinate magnitudes. The
    // lift still uses the original world-space source triangles.
    let origin = std::array::from_fn(|k| lower[k] + (upper[k] - lower[k]) * 0.5);
    let tangent_length = dot(minus(upper, lower), minus(upper, lower)).sqrt();
    if tangent_length <= 0. {
        return Err(invalid("source patch has zero scale"));
    }
    let axis = [1usize, 2, 0]
        .into_iter()
        .min_by(|a, b| n[*a].abs().total_cmp(&n[*b].abs()))
        .unwrap();
    let mut reference = [0.; 3];
    reference[axis] = 1.;
    let axis_x = cross(reference, n);
    let axis_length = dot(axis_x, axis_x).sqrt();
    let x = axis_x.map(|v| v / axis_length);
    let y = cross(n, x);
    let project = |p: [f64; 3]| {
        let d = minus(p, origin);
        [dot(d, x), dot(d, y)]
    };
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let mut patch_vertices = BTreeSet::new();
    let mut incidence = BTreeMap::<[VertexId; 2], usize>::new();
    let mut triangles = Vec::new();
    let mut normals = BTreeMap::<VertexId, [f64; 3]>::new();
    let min_dot = params.max_normal_angle_degrees.to_radians().cos();
    for id in faces {
        let f = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing surface patch face"))?;
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(unsupported("surface patch requires quads without holes"));
        }
        patch_vertices.extend(f.vertices.iter().copied());
        for (a, b) in f.boundary_corner_pairs()? {
            *incidence
                .entry(key([f.vertices[a], f.vertices[b]]))
                .or_default() += 1;
        }
        for corners in face_triangles(source, f)? {
            let vertices = corners.map(|i| f.vertices[i]);
            let p = vertices.map(|v| source.vertices[&v].map(f64::from));
            let q = p.map(project);
            let normal = cross(minus(p[1], p[0]), minus(p[2], p[0]));
            let norm = dot(normal, normal).sqrt();
            if norm <= 0. || dot(normal, n) < min_dot * norm || area(q[0], q[1], q[2]) <= 0. {
                return Err(unsupported(
                    "surface patch exceeds chart normal angle or reverses projection",
                ));
            }
            for v in vertices {
                let sum = normals.entry(v).or_insert([0.; 3]);
                for k in 0..3 {
                    sum[k] += normal[k];
                }
            }
            triangles.push(Triangle {
                face: *id,
                corners,
                vertices,
                q,
                p,
            });
        }
    }
    let boundary = incidence
        .iter()
        .filter(|(_, v)| **v == 1)
        .flat_map(|(e, _)| *e)
        .collect::<BTreeSet<_>>();
    let retiring = patch_vertices
        .difference(&boundary)
        .copied()
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| retiring.contains(v)))
        || source
            .edges
            .values()
            .any(|e| incidence.get(&key(e.vertices)) == Some(&2) && (e.seam || e.crease != 0.))
    {
        return Err(unsupported(
            "surface network cannot retire attached vertices or marked edges",
        ));
    }
    for normal in normals.values_mut() {
        let l = dot(*normal, *normal).sqrt();
        *normal = normal.map(|v| v / l);
    }
    // Positive projected cells alone do not exclude globally overlapping sheets.
    for i in 0..triangles.len() {
        for j in 0..i {
            let a = &triangles[i];
            let b = &triangles[j];
            let overlap = polygon_area(&clip(a.q.to_vec(), b.q));
            let scale = area(a.q[0], a.q[1], a.q[2]).min(area(b.q[0], b.q[1], b.q[2]));
            if overlap > scale * 1e-12 {
                return Err(unsupported(
                    "surface patch is not a single-valued nonoverlapping chart",
                ));
            }
        }
    }
    let mut chart = source.clone();
    chart.faces.retain(|id, _| selected.contains(id));
    chart.vertices.retain(|v, _| patch_vertices.contains(v));
    chart
        .edges
        .retain(|_, e| incidence.contains_key(&key(e.vertices)));
    chart
        .game_attributes
        .uv1
        .retain(|id, _| selected.contains(id));
    chart
        .game_attributes
        .colors
        .retain(|id, _| selected.contains(id));
    for (v, p) in &mut chart.vertices {
        let q = project(source.vertices[v].map(f64::from));
        *p = [q[0] as f32, q[1] as f32, 0.];
        if (f64::from(p[0]) - q[0])
            .abs()
            .max((f64::from(p[1]) - q[1]).abs())
            > tangent_length * 2e-6
        {
            return Err(unsupported("surface chart exceeds represented precision"));
        }
    }
    for f in chart.faces.values_mut() {
        f.quad_diagonal = None;
    }
    // Outlet mouths may retire selected boundary stations, but never an
    // attached exterior owner or marked source-boundary edge.
    if let Some(finish) = finishing {
        for outlet in &finish.outlets {
            let endpoint = finish.base.nodes[outlet.node as usize].position;
            let q = project(endpoint);
            let width = finish.base.nodes[outlet.node as usize]
                .width
                .unwrap_or(params.section.width)
                + params.section.shoulder_collar;
            let mut touched = false;
            for edge in source.edges.values() {
                if incidence.get(&key(edge.vertices)) != Some(&1) {
                    continue;
                }
                let a = project(source.vertices[&edge.vertices[0]].map(f64::from));
                let b = project(source.vertices[&edge.vertices[1]].map(f64::from));
                let d = sub(b, a);
                let length = d[0].hypot(d[1]);
                let t = ((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / (length * length);
                let gap = ((q[0] - a[0]) * d[1] - (q[1] - a[1]) * d[0]).abs() / length;
                if gap <= tangent_length * 1e-10
                    && t > -width / length + 1e-10
                    && t < 1. + width / length - 1e-10
                {
                    touched = true;
                    let owners = source
                        .faces
                        .values()
                        .filter(|f| {
                            f.boundary_corner_pairs().is_ok_and(|pairs| {
                                pairs.iter().any(|(a, b)| {
                                    key([f.vertices[*a], f.vertices[*b]]) == key(edge.vertices)
                                })
                            })
                        })
                        .count();
                    if owners != 1 || edge.seam || edge.crease != 0. {
                        return Err(unsupported(
                            "outlet mouth requires unmarked actual source-boundary edges without exterior owners",
                        ));
                    }
                }
            }
            if !touched {
                return Err(unsupported(
                    "outlet endpoint must lie exactly on an actual source boundary",
                ));
            }
            let mouth_vertices = boundary
                .iter()
                .filter(|v| {
                    let d = sub(project(source.vertices[v].map(f64::from)), q);
                    d[0].hypot(d[1]) < width - tangent_length * 1e-10
                })
                .copied()
                .collect::<BTreeSet<_>>();
            if source.faces.iter().any(|(id, f)| {
                !selected.contains(id) && f.vertices.iter().any(|v| mouth_vertices.contains(v))
            }) {
                return Err(unsupported(
                    "outlet cannot retire mouth vertices attached to unselected exterior faces",
                ));
            }
        }
    }
    let project_source = |v: VertexId| project(source.vertices[&v].map(f64::from));
    let (flat, flat_precise) =
        flat::build(&chart, faces, params, &project, &project_source, finishing)?;
    let generated = flat
        .topology
        .vertices
        .keys()
        .filter(|v| !source.vertices.contains_key(v))
        .copied()
        .collect::<BTreeSet<_>>();
    let sample = |q: [f64; 2]| -> Result<(&Triangle, [f64; 3]), ModelError> {
        triangles
            .iter()
            .find_map(|t| {
                let w = weights(q, t.q);
                if w.iter().all(|v| *v >= -1e-7) {
                    Some((t, w))
                } else {
                    None
                }
            })
            .ok_or_else(|| {
                unsupported("generated surface footprint leaves represented source patch")
            })
    };
    let mut lifted = flat.topology.clone();
    let mut samples = BTreeMap::new();
    let mut precise = BTreeMap::new();
    for v in &generated {
        let p = flat_precise[v];
        let q = [p[0], p[1]];
        let (t, w) = sample(q)?;
        let base: [f64; 3] = std::array::from_fn(|k| (0..3).map(|j| t.p[j][k] * w[j]).sum());
        let normal: [f64; 3] =
            std::array::from_fn(|k| (0..3).map(|j| normals[&t.vertices[j]][k] * w[j]).sum());
        let l = dot(normal, normal).sqrt();
        let target: [f64; 3] = std::array::from_fn(|k| base[k] + p[2] * normal[k] / l);
        let represented = target.map(|v| v as f32);
        if (0..3).any(|k| {
            !represented[k].is_finite()
                || (f64::from(represented[k]) - target[k]).abs() > tangent_length * 2e-6
        }) {
            return Err(unsupported("lifted surface exceeds represented precision"));
        }
        lifted.vertices.insert(*v, represented);
        precise.insert(*v, target);
        samples.insert(*v, (t, w));
    }
    for (v, p) in &mut lifted.vertices {
        if let Some(original) = source.vertices.get(v) {
            *p = *original;
        }
    }
    for (id, f) in &mut lifted.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        for (i, v) in f.vertices.iter().enumerate() {
            if let Some((t, w)) = samples.get(v) {
                let parent = &source.faces[&t.face];
                f.corner_uvs[i] = std::array::from_fn(|k| {
                    (0..3)
                        .map(|j| f64::from(parent.corner_uvs[t.corners[j]][k]) * w[j])
                        .sum::<f64>() as f32
                });
                if let Some(values) = source.game_attributes.uv1.get(&t.face) {
                    lifted.game_attributes.uv1.get_mut(id).unwrap()[i] = std::array::from_fn(|k| {
                        (0..3)
                            .map(|j| f64::from(values[t.corners[j]][k]) * w[j])
                            .sum::<f64>() as f32
                    });
                }
                if let Some(values) = source.game_attributes.colors.get(&t.face) {
                    lifted.game_attributes.colors.get_mut(id).unwrap()[i] =
                        std::array::from_fn(|k| {
                            (0..3)
                                .map(|j| f64::from(values[t.corners[j]][k]) * w[j])
                                .sum::<f64>() as f32
                        });
                }
            }
        }
    }
    for id in &flat.output_roles["faces"] {
        let mut best = None;
        for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
            let mut candidate = lifted.faces[id].clone();
            candidate.quad_diagonal = Some(diagonal);
            let Ok(triangles) = face_triangles(&lifted, &candidate) else {
                continue;
            };
            let mut feature = f64::INFINITY;
            let mut normals = Vec::new();
            let mut valid = true;
            for triangle in triangles {
                let ids = triangle.map(|i| candidate.vertices[i]);
                let ideal = ids.map(|v| {
                    precise
                        .get(&v)
                        .copied()
                        .unwrap_or(lifted.vertices[&v].map(f64::from))
                });
                let represented = ids.map(|v| lifted.vertices[&v].map(f64::from));
                let a = cross(minus(ideal[1], ideal[0]), minus(ideal[2], ideal[0]));
                let b = cross(
                    minus(represented[1], represented[0]),
                    minus(represented[2], represented[0]),
                );
                normals.push(a);
                valid &= dot(a, b) > 1e-6 * (dot(a, a) * dot(b, b)).sqrt();
                for ps in [ideal, represented] {
                    let normal = cross(minus(ps[1], ps[0]), minus(ps[2], ps[0]));
                    for k in 0..3 {
                        let d = minus(ps[(k + 1) % 3], ps[k]);
                        feature = feature.min((dot(normal, normal) / dot(d, d)).sqrt());
                    }
                }
            }
            if let [a, b] = normals.as_slice() {
                valid &= dot(*a, *b) > 1e-6 * (dot(*a, *a) * dot(*b, *b)).sqrt();
            }
            if valid && best.as_ref().is_none_or(|(_, score)| feature > *score) {
                best = Some((diagonal, feature));
            }
        }
        let (diagonal, _) = best.ok_or_else(|| {
            unsupported("surface lift has no positive well-conditioned quad diagonal")
        })?;
        lifted.faces.get_mut(id).unwrap().quad_diagonal = Some(diagonal);
    }
    boundary_resample::audit(&lifted, &precise, &flat.output_roles["faces"]).map_err(|error| {
        let mut feature = f64::INFINITY;
        let mut feature_face = FaceId(0);
        for id in &flat.output_roles["faces"] {
            let face = &lifted.faces[id];
            if let Ok(triangles) = face_triangles(&lifted, face) {
                for triangle in triangles {
                    let positions = triangle.map(|i| {
                        let vertex = face.vertices[i];
                        precise
                            .get(&vertex)
                            .copied()
                            .unwrap_or(lifted.vertices[&vertex].map(f64::from))
                    });
                    let normal = cross(
                        minus(positions[1], positions[0]),
                        minus(positions[2], positions[0]),
                    );
                    for k in 0..3 {
                        let edge = minus(positions[(k + 1) % 3], positions[k]);
                        let altitude = (dot(normal, normal) / dot(edge, edge)).sqrt();
                        if altitude < feature {
                            feature = altitude;
                            feature_face = *id;
                        }
                    }
                }
            }
        }
        let max_error = precise
            .iter()
            .map(|(vertex, position)| {
                (0..3)
                    .map(|k| (position[k] - f64::from(lifted.vertices[vertex][k])).abs())
                    .fold(0., f64::max)
            })
            .fold(0., f64::max);
        unsupported(format!(
            "surface lift precision audit: {error}; minimum triangle altitude \
             {feature} on face {} {:?}; maximum coordinate error {max_error}",
            feature_face.0,
            lifted.faces[&feature_face]
                .vertices
                .iter()
                .map(|v| lifted.vertices[v])
                .collect::<Vec<_>>(),
        ))
    })?;
    for id in &flat.output_roles["faces"] {
        let f = &lifted.faces[id];
        let mut ideal_normals = Vec::new();
        for corners in face_triangles(&lifted, f)? {
            let ids = corners.map(|i| f.vertices[i]);
            let ideal = ids.map(|v| {
                precise
                    .get(&v)
                    .copied()
                    .unwrap_or(lifted.vertices[&v].map(f64::from))
            });
            let represented = ids.map(|v| lifted.vertices[&v].map(f64::from));
            let a = cross(minus(ideal[1], ideal[0]), minus(ideal[2], ideal[0]));
            ideal_normals.push(a);
            let b = cross(
                minus(represented[1], represented[0]),
                minus(represented[2], represented[0]),
            );
            if dot(a, b) <= 1e-6 * (dot(a, a) * dot(b, b)).sqrt() {
                return Err(unsupported(
                    "surface lift reverses or collapses a represented triangle",
                ));
            }
        }
        if let [a, b] = ideal_normals.as_slice()
            && dot(*a, *b) <= 1e-6 * (dot(*a, *a) * dot(*b, *b)).sqrt()
        {
            return Err(unsupported("surface lift folds an authored quad"));
        }
    }
    audit_shoulders(
        &flat,
        &lifted,
        &triangles,
        &project,
        n,
        params.max_source_deviation,
    )?;
    // Merge only the selected replacement, keeping unselected exterior fields and IDs exact.
    let mut merged = source.clone();
    merged.faces.retain(|id, _| !selected.contains(id));
    merged
        .vertices
        .retain(|v, _| !patch_vertices.contains(v) || lifted.vertices.contains_key(v));
    merged
        .edges
        .retain(|_, e| !incidence.contains_key(&key(e.vertices)));
    merged
        .game_attributes
        .uv1
        .retain(|id, _| !selected.contains(id));
    merged
        .game_attributes
        .colors
        .retain(|id, _| !selected.contains(id));
    merged.vertices.extend(lifted.vertices);
    merged.faces.extend(lifted.faces);
    merged.edges.extend(lifted.edges);
    merged
        .game_attributes
        .uv1
        .extend(lifted.game_attributes.uv1);
    merged
        .game_attributes
        .colors
        .extend(lifted.game_attributes.colors);
    merged.next_id = flat.topology.next_id;
    rebuild_edges(&mut merged)?;
    if merged.faces.len() > 8192
        || merged.vertices.len() > 32768
        || triangulate(&merged)?.mesh.triangles.len() > 32768
    {
        return Err(unsupported(
            "surface network merged output topology budget exceeded",
        ));
    }
    spatial::reject_intersections_with_positions(&merged, &precise)?;
    let mut plan = detail_plan::finish(source, merged, flat.output_roles, flat.provenance)?;
    plan.vertex_roles = flat.vertex_roles;
    plan.edge_roles = flat.edge_roles;
    Ok(plan)
}

fn audit_shoulders(
    flat: &OperationPlan,
    lifted: &PolyMesh,
    triangles: &[Triangle],
    project: &impl Fn([f64; 3]) -> [f64; 2],
    n: [f64; 3],
    bound: f64,
) -> Result<(), ModelError> {
    for id in &flat.output_roles["shoulders"] {
        let f = &lifted.faces[id];
        // Shoulder fields can include nonzero collar transitions; audit the
        // actual zero-depth cells only, whose complete represented triangle
        // footprint must remain within the source triangle union.
        if f.vertices
            .iter()
            .any(|v| flat.topology.vertices[v][2] != 0.)
        {
            continue;
        }
        for corners in face_triangles(lifted, f)? {
            let ps = corners.map(|i| lifted.vertices[&f.vertices[i]].map(f64::from));
            let qs = ps.map(project);
            let output_area = area(qs[0], qs[1], qs[2]) * 0.5;
            if output_area <= 0. {
                return Err(unsupported("surface shoulder reverses chart orientation"));
            }
            let mut covered = 0.;
            for t in triangles {
                let overlay = clip(qs.to_vec(), t.q);
                covered += polygon_area(&overlay);
                for q in overlay {
                    let a = weights(q, qs);
                    let b = weights(q, t.q);
                    let gap = (0..3)
                        .map(|j| a[j] * dot(ps[j], n) - b[j] * dot(t.p[j], n))
                        .sum::<f64>()
                        .abs();
                    if gap > bound {
                        return Err(unsupported(
                            "represented shoulder exceeds max_source_deviation",
                        ));
                    }
                }
            }
            if (covered - output_area).abs() > output_area * 1e-7 {
                return Err(unsupported(
                    "surface shoulder footprint is not covered by source",
                ));
            }
        }
    }
    Ok(())
}
