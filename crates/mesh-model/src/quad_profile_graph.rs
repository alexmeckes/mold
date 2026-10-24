//! Exact piecewise-planar profiles on a bounded local planar star patch.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "QuadProfileGraphParams")]
pub struct Params<S = f64> {
    /// Outer physical half-width perpendicular to each straight arm.
    pub width: S,
    /// Half-width of the exact flat shared floor; strictly below `width`.
    pub floor_width: S,
    /// Signed floor displacement along the consistently oriented source normal.
    pub depth: S,
    /// Increasing fractions along the linear floor-to-shoulder wall section.
    pub support: Vec<S>,
    /// Bound on authored and represented normal displacement from the plane.
    pub max_displacement: S,
}

fn diff(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn at_angle(a: [f64; 2]) -> f64 {
    a[1].atan2(a[0])
}
fn area(a: [f64; 2], b: [f64; 2], c: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
#[derive(Clone)]
struct Arm {
    u: [f64; 2],
    length: f64,
    tip: VertexId,
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &Params,
) -> Result<OperationPlan, ModelError> {
    let Prepared {
        mut boundary,
        retiring,
        arms,
        mouth,
        origin,
        x,
        y,
        normal,
        scale,
        parent,
        samples,
    } = prepare(source, faces, edges, p)?;
    let project = |v: VertexId| {
        let d = diff(source.vertices[&v].map(f64::from), origin);
        [dot(d, x), dot(d, y)]
    };
    let contour = |w| profile_contour(&arms, mouth, w);
    // Coherent source charts are sampled in their owning source triangles.
    let mut fields = Fields::source(source, faces, &parent)?;
    let n = boundary.len();
    let generated_faces = n * (p.support.len() + 3) + n / 2;
    let source_triangles = source
        .faces
        .values()
        .map(|f| f.vertices.len() + 2 * f.hole_starts.len() - 2)
        .sum::<usize>();
    if source_triangles
        .saturating_sub(2 * faces.len())
        .saturating_add(2 * generated_faces)
        > 32768
    {
        return Err(unsupported(
            "quad profile graph generated triangle budget exceeded",
        ));
    }
    if source
        .faces
        .len()
        .saturating_sub(faces.len())
        .saturating_add(n * (p.support.len() + 3) + n / 2)
        > 8192
        || source
            .vertices
            .len()
            .saturating_add(n * (p.support.len() + 2) + 1)
            > 32768
    {
        return Err(unsupported(
            "quad profile graph generated topology budget exceeded",
        ));
    }
    let mut mesh = source.clone();
    for id in faces {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    for v in &retiring {
        mesh.vertices.remove(v);
    }
    let mut precise = BTreeMap::new();
    let mut generated = vec![];
    let mut fractions = vec![0.];
    fractions.extend(&p.support);
    fractions.push(1.);
    let mut rings = vec![];
    for t in &fractions {
        let w = p.floor_width + (p.width - p.floor_width) * t;
        let shape = contour(w);
        let mut ring = vec![];
        for s in &samples {
            let q = contour_sample(&shape, *s);
            let target = std::array::from_fn(|k| {
                origin[k] + x[k] * q[0] + y[k] * q[1] + normal[k] * p.depth * (1. - t)
            });
            let v = add_vertex(
                &mut mesh,
                boundary_extrude::represented(target, scale).map_err(|e| {
                    unsupported(format!("profile point {target:?} scale {scale}: {e}"))
                })?,
            )?;
            if dot(diff(mesh.vertices[&v].map(f64::from), origin), normal).abs()
                > p.max_displacement
            {
                return Err(unsupported(
                    "quad profile graph represented displacement exceeds bound",
                ));
            }
            precise.insert(v, target);
            generated.push((v, q));
            ring.push(v);
        }
        rings.push(ring);
    }
    let center_target = std::array::from_fn(|k| origin[k] + normal[k] * p.depth);
    let c = add_vertex(
        &mut mesh,
        boundary_extrude::represented(center_target, scale)?,
    )?;
    if dot(diff(mesh.vertices[&c].map(f64::from), origin), normal).abs() > p.max_displacement {
        return Err(unsupported(
            "quad profile graph represented center displacement exceeds bound",
        ));
    }
    precise.insert(c, center_target);
    generated.push((c, [0., 0.]));
    fields.sample(source, faces, &project, generated)?;
    let mut roles: BTreeMap<String, Vec<FaceId>> = [
        "faces",
        "floor",
        "walls",
        "shoulders",
        "junctions",
        "caps",
        "mouths",
    ]
    .into_iter()
    .map(|s| (s.into(), vec![]))
    .collect();
    let mut emit =
        |q: [VertexId; 4], role: &str, extra: Option<String>| -> Result<(), ModelError> {
            let id = append_face(&mut mesh, q, &parent, &fields, &precise, normal)?;
            roles.get_mut("faces").unwrap().push(id);
            roles.get_mut(role).unwrap().push(id);
            if let Some(extra) = extra {
                roles.entry(extra).or_default().push(id);
            }
            Ok(())
        };
    let n = boundary.len();
    for i in (0..n).step_by(2) {
        emit(
            [c, rings[0][i], rings[0][(i + 1) % n], rings[0][(i + 2) % n]],
            "floor",
            Some("junctions".into()),
        )?;
    }
    for k in 0..rings.len() - 1 {
        for i in 0..n {
            if mouth.is_some() && samples[i].0 == 0 {
                continue;
            }
            emit(
                [
                    rings[k][(i + 1) % n],
                    rings[k][i],
                    rings[k + 1][i],
                    rings[k + 1][(i + 1) % n],
                ],
                "walls",
                Some(format!("profile_{k}")),
            )?;
        }
    }
    let last = rings.last().unwrap();
    for i in 0..n {
        if mouth.is_some() && samples[i].0 == 0 {
            continue;
        }
        emit(
            [
                last[(i + 1) % n],
                last[i],
                boundary[i],
                boundary[(i + 1) % n],
            ],
            "shoulders",
            None,
        )?;
    }
    if let Some(tip) = mouth {
        mesh.vertices.remove(&tip);
        boundary.retain(|v| *v != tip);
    }
    // The cap-facing strips are exact ancestry subsets of profile bands.
    let cap_vertices = rings
        .iter()
        .flat_map(|r| {
            samples
                .iter()
                .enumerate()
                .filter(|(_, s)| s.0 % 3 == 0 || (s.1 == 0. && s.0 % 3 == 1))
                .map(|(i, _)| r[i])
        })
        .collect::<BTreeSet<_>>();
    roles.insert(
        "caps".into(),
        roles["walls"]
            .iter()
            .copied()
            .filter(|id| {
                mesh.faces[id]
                    .vertices
                    .iter()
                    .all(|v| cap_vertices.contains(v))
            })
            .collect(),
    );
    if mouth.is_some() {
        let mouth_vertices = rings
            .iter()
            .flat_map(|r| {
                samples
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.0 == 0 || (s.0 == 1 && s.1 == 0.))
                    .map(|(i, _)| r[i])
            })
            .collect::<BTreeSet<_>>();
        roles.insert(
            "mouths".into(),
            roles["faces"]
                .iter()
                .copied()
                .filter(|id| {
                    mesh.faces[id]
                        .vertices
                        .iter()
                        .any(|v| mouth_vertices.contains(v))
                })
                .collect(),
        );
    }
    let used = mesh
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    for v in precise.keys() {
        if !used.contains(v) {
            mesh.vertices.remove(v);
        }
    }
    let ids = roles["faces"].clone();
    boundary_resample::audit(&mesh, &precise, &ids)?;
    rebuild_edges(&mut mesh)?;
    let parents = faces.to_vec();
    let provenance = ids.iter().map(|id| (*id, parents.clone())).collect();
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    let mut uses = BTreeMap::new();
    for id in &plan.output_roles["faces"] {
        let f = &plan.topology.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            *uses
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_insert(0usize) += 1;
        }
    }
    let boundary_pairs = uses
        .into_iter()
        .filter(|(_, n)| *n == 1)
        .map(|(p, _)| p)
        .collect::<BTreeSet<_>>();
    plan.vertex_roles.insert(
        "boundary".into(),
        boundary_pairs
            .iter()
            .flatten()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    );
    boundary_extrude::install_edge_role(&mut plan, "boundary", &boundary_pairs);
    if mouth.is_some() {
        let original_pairs = source
            .edges
            .values()
            .map(|e| key(e.vertices))
            .collect::<BTreeSet<_>>();
        let mouth_pairs = boundary_pairs
            .difference(&original_pairs)
            .copied()
            .collect::<BTreeSet<_>>();
        plan.vertex_roles.insert(
            "mouths".into(),
            mouth_pairs
                .iter()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        );
        boundary_extrude::install_edge_role(&mut plan, "mouths", &mouth_pairs);
    } else {
        plan.vertex_roles.insert("mouths".into(), vec![]);
        plan.edge_roles.insert("mouths".into(), vec![]);
    }
    plan.vertex_roles.insert("junctions".into(), vec![c]);
    for (i, ring) in rings.iter().enumerate() {
        plan.vertex_roles.insert(
            format!("profile_{i}"),
            ring.iter()
                .copied()
                .filter(|v| plan.topology.vertices.contains_key(v))
                .collect(),
        );
        let pairs = (0..n).map(|j| key([ring[j], ring[(j + 1) % n]])).collect();
        boundary_extrude::install_edge_role(&mut plan, &format!("profile_{i}"), &pairs);
        if i > 0 && i + 1 < rings.len() {
            plan.vertex_roles.insert(
                format!("support_{}", i - 1),
                plan.vertex_roles[&format!("profile_{i}")].clone(),
            );
            boundary_extrude::install_edge_role(&mut plan, &format!("support_{}", i - 1), &pairs);
        }
    }
    Ok(plan)
}

fn contour_sample(shape: &[[f64; 2]], s: (usize, f64)) -> [f64; 2] {
    std::array::from_fn(|k| {
        shape[s.0][k] + s.1 * (shape[(s.0 + 1) % shape.len()][k] - shape[s.0][k])
    })
}
fn correspondence(
    outer: &[[f64; 2]],
    inner: &[[f64; 2]],
    boundary: &[[f64; 2]],
    mouth: Option<usize>,
) -> Result<(Vec<(usize, f64)>, usize), ModelError> {
    let n = boundary.len();
    // Search a bounded family of straight-segment subdivisions; every candidate
    // retains every exact offset intersection and is audited before selection.
    let mut fallback = None;
    for attempt in 0..256usize {
        let mut samples = (0..outer.len()).map(|i| (i, 0.)).collect::<Vec<_>>();
        if mouth.is_some() {
            samples.insert(1, (0, 0.5));
        }
        while samples.len() < n {
            let mut best = (-1., 0);
            for i in 0..samples.len() {
                let (s, t) = samples[i];
                if mouth.is_some() && s == 0 {
                    continue;
                }
                let next = samples[(i + 1) % samples.len()];
                let end = if next.0 == s { next.1 } else { 1. };
                let a = contour_sample(outer, (s, t));
                let b = contour_sample(outer, (s, end));
                let angle = (at_angle(b) - at_angle(a)).rem_euclid(std::f64::consts::TAU);
                let hash = (s
                    .wrapping_mul(173)
                    .wrapping_add(attempt.wrapping_mul(919))
                    .wrapping_mul(7919)
                    .wrapping_add(attempt * s * 37))
                    % 997;
                let jitter = if attempt == 0 {
                    1.
                } else {
                    0.2 + 2. * hash as f64 / 997.
                };
                let score = angle * jitter;
                if score > best.0 {
                    best = (score, i);
                }
            }
            let i = best.1;
            let (s, t) = samples[i];
            let next = samples[(i + 1) % samples.len()];
            let end = if next.0 == s { next.1 } else { 1. };
            samples.insert(i + 1, (s, (t + end) * 0.5));
        }
        let shifts = if let Some(shift) = mouth {
            vec![shift]
        } else {
            (0..n).collect()
        };
        for shift in shifts {
            if samples.iter().enumerate().all(|(i, s)| {
                if mouth.is_some() && s.0 == 0 {
                    return true;
                }
                let a = contour_sample(outer, samples[(i + 1) % n]);
                let b = contour_sample(outer, *s);
                let c = boundary[(i + shift) % n];
                let d = boundary[(i + shift + 1) % n];
                let eps = 1e-12
                    * ((a[0] - c[0]).powi(2)
                        + (a[1] - c[1]).powi(2)
                        + (b[0] - d[0]).powi(2)
                        + (b[1] - d[1]).powi(2));
                (area(a, b, c) > eps && area(a, c, d) > eps)
                    || (area(a, b, d) > eps && area(b, c, d) > eps)
            }) {
                if convex_floor_fan(inner, &samples) {
                    return Ok((samples, shift));
                }
                if fallback.is_none() {
                    fallback = Some((samples.clone(), shift));
                }
                break;
            }
        }
    }
    fallback.ok_or_else(||unsupported(
        "profile shoulder correspondence has no positive-area quad template within bounded search",
    ))
}

/// A coherent source chart sampled at exact planar guide locations. Shared
/// generated vertices own one color/UV sample; discontinuous charts reject.
pub(super) struct Fields {
    uv: BTreeMap<VertexId, [f32; 2]>,
    uv1: BTreeMap<VertexId, [f32; 2]>,
    color: BTreeMap<VertexId, [f32; 4]>,
    has_uv1: bool,
    has_color: bool,
}
impl Fields {
    pub(super) fn source(
        source: &PolyMesh,
        faces: &[FaceId],
        parent: &PolyFace,
    ) -> Result<Self, ModelError> {
        let mut uv = BTreeMap::new();
        let mut uv1 = BTreeMap::new();
        let mut color = BTreeMap::new();
        let has_uv1 = source.game_attributes.uv1.contains_key(&faces[0]);
        let has_color = source.game_attributes.colors.contains_key(&faces[0]);
        for id in faces {
            let f = &source.faces[id];
            if f.material != parent.material
                || f.shading != parent.shading
                || source.game_attributes.uv1.contains_key(id) != has_uv1
                || source.game_attributes.colors.contains_key(id) != has_color
            {
                return Err(unsupported(
                    "profile graph patch needs uniform material/shading and coherent optional fields",
                ));
            }
            for (i, v) in f.vertices.iter().enumerate() {
                if uv
                    .insert(*v, f.corner_uvs[i])
                    .is_some_and(|old| old != f.corner_uvs[i])
                    || (has_uv1
                        && uv1
                            .insert(*v, source.game_attributes.uv1[id][i])
                            .is_some_and(|old| old != source.game_attributes.uv1[id][i]))
                    || (has_color
                        && color
                            .insert(*v, source.game_attributes.colors[id][i])
                            .is_some_and(|old| old != source.game_attributes.colors[id][i]))
                {
                    return Err(unsupported(
                        "profile graph cannot cross source chart/color discontinuities",
                    ));
                }
            }
        }
        Ok(Self {
            uv,
            uv1,
            color,
            has_uv1,
            has_color,
        })
    }
    pub(super) fn sample(
        &mut self,
        source: &PolyMesh,
        faces: &[FaceId],
        project: &impl Fn(VertexId) -> [f64; 2],
        generated: Vec<(VertexId, [f64; 2])>,
    ) -> Result<(), ModelError> {
        let Self {
            uv,
            uv1,
            color,
            has_uv1,
            has_color,
        } = self;
        for (v, q) in generated {
            let mut hit = None;
            for id in faces {
                let f = &source.faces[id];
                for tri in face_triangles(source, f)? {
                    let points = tri.map(|j| project(f.vertices[j]));
                    let denominator = area(points[0], points[1], points[2]);
                    let weights = [
                        area(q, points[1], points[2]) / denominator,
                        area(points[0], q, points[2]) / denominator,
                        area(points[0], points[1], q) / denominator,
                    ];
                    if weights.iter().all(|w| *w >= -1e-7) {
                        hit = Some((tri.map(|i| f.vertices[i]), weights));
                        break;
                    }
                }
                if hit.is_some() {
                    break;
                }
            }
            let (vs, ws) = hit.ok_or_else(|| {
                unsupported("profile contour is not contained in selected source patch")
            })?;
            let weights = ws.into_iter().enumerate().collect::<Vec<_>>();
            uv.insert(
                v,
                boundary_resample::interpolate(&vs.map(|v| uv[&v]), &weights)?,
            );
            if *has_uv1 {
                uv1.insert(
                    v,
                    boundary_resample::interpolate(&vs.map(|v| uv1[&v]), &weights)?,
                );
            }
            if *has_color {
                color.insert(
                    v,
                    boundary_resample::interpolate(&vs.map(|v| color[&v]), &weights)?,
                );
            }
        }
        Ok(())
    }
}
pub(super) fn append_face(
    mesh: &mut PolyMesh,
    q: [VertexId; 4],
    parent: &PolyFace,
    fields: &Fields,
    precise: &BTreeMap<VertexId, [f64; 3]>,
    normal: [f64; 3],
) -> Result<FaceId, ModelError> {
    let Fields {
        uv,
        uv1,
        color,
        has_uv1,
        has_color,
    } = fields;
    let id = add_face(
        mesh,
        q.to_vec(),
        q.iter().map(|v| uv[v]).collect(),
        parent.material,
    )?;
    let f = mesh.faces.get_mut(&id).unwrap();
    f.shading = parent.shading;
    f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    if quad_chain_bevel::audit_face(mesh, id, precise, normal).is_err() {
        mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    }
    quad_chain_bevel::audit_face(mesh, id, precise, normal).map_err(|e| {
        unsupported(format!(
            "profile face {:?}: {e}",
            q.map(|v| mesh.vertices[&v])
        ))
    })?;
    if *has_uv1 {
        mesh.game_attributes
            .uv1
            .insert(id, q.iter().map(|v| uv1[v]).collect());
    }
    if *has_color {
        mesh.game_attributes
            .colors
            .insert(id, q.iter().map(|v| color[v]).collect());
    }
    Ok(id)
}

fn profile_contour(arms: &[Arm], mouth: Option<VertexId>, w: f64) -> Vec<[f64; 2]> {
    let mut out = vec![];
    for i in 0..arms.len() {
        let a = &arms[i];
        let b = &arms[(i + 1) % arms.len()];
        let n = [-a.u[1], a.u[0]];
        let axial = a.length + if mouth == Some(a.tip) { 0. } else { w };
        out.push(std::array::from_fn(|k| axial * a.u[k] - w * n[k]));
        out.push(std::array::from_fn(|k| axial * a.u[k] + w * n[k]));
        let det = a.u[0] * b.u[1] - a.u[1] * b.u[0];
        out.push(if det.abs() < 1e-7 {
            n.map(|v| v * w)
        } else {
            std::array::from_fn(|k| w * (a.u[k] + b.u[k]) / det)
        });
    }
    out
}

struct Prepared {
    boundary: Vec<VertexId>,
    retiring: BTreeSet<VertexId>,
    arms: Vec<Arm>,
    mouth: Option<VertexId>,
    origin: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
    normal: [f64; 3],
    scale: f64,
    parent: PolyFace,
    samples: Vec<(usize, f64)>,
}
/// Validate one local star and choose its exact planar contour connectivity.
fn prepare(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &Params,
) -> Result<Prepared, ModelError> {
    if !(1..=256).contains(&faces.len())
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
        || !(3..=4).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || !p.width.is_finite()
        || !p.floor_width.is_finite()
        || p.floor_width <= 0.
        || p.width <= p.floor_width
        || !p.depth.is_finite()
        || p.depth == 0.
        || !p.max_displacement.is_finite()
        || p.max_displacement <= 0.
        || p.depth.abs() > p.max_displacement
        || p.support.len() > 8
        || p.support
            .iter()
            .any(|s| !s.is_finite() || *s <= 0. || *s >= 1.)
        || p.support.windows(2).any(|s| s[0] >= s[1])
    {
        return Err(invalid(
            "quad profile graph requires 1..256 distinct patch faces, 3..4 distinct star edges, 0<floor_width<width, nonzero bounded finite depth and at most eight increasing support fractions in (0,1)",
        ));
    }
    boundary_extrude::source_budget(source)?;
    if source.edges.len() > 32768 {
        return Err(unsupported(
            "quad profile graph source edge budget exceeded",
        ));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let mut counts = BTreeMap::new();
    for e in edges {
        let e = source
            .edges
            .get(e)
            .ok_or_else(|| invalid("missing profile graph edge"))?;
        for v in e.vertices {
            *counts.entry(v).or_insert(0usize) += 1;
        }
    }
    let centers = counts
        .iter()
        .filter(|(_, d)| **d == edges.len())
        .map(|(v, _)| *v)
        .collect::<Vec<_>>();
    if centers.len() != 1 || counts.len() != edges.len() + 1 {
        return Err(unsupported(
            "quad profile graph requires a single degree-three/four star",
        ));
    }
    let center = centers[0];
    let parent = source
        .faces
        .get(&faces[0])
        .ok_or_else(|| invalid("missing profile patch face"))?
        .clone();
    let normal = quad_chain_bevel::source_normal(source, faces[0])?;
    let origin = source.vertices[&center].map(f64::from);
    let first = source.edges[&edges[0]]
        .vertices
        .iter()
        .copied()
        .find(|v| *v != center)
        .unwrap();
    let axis = diff(source.vertices[&first].map(f64::from), origin);
    let scale = norm(axis);
    if !scale.is_finite() || scale <= 0. {
        return Err(unsupported("collapsed profile graph arm"));
    }
    let x = axis.map(|a| a / scale);
    let y = cross(normal, x);
    let project = |v: VertexId| {
        let d = diff(source.vertices[&v].map(f64::from), origin);
        [dot(d, x), dot(d, y)]
    };
    let mut quads = vec![];
    for id in faces {
        let f = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing profile patch face"))?;
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() || f.quad_diagonal.is_some() {
            return Err(unsupported(
                "profile graph patch requires ordinary planar quads",
            ));
        }
        if dot(quad_chain_bevel::source_normal(source, *id)?, normal) < 1. - 1e-8 {
            return Err(unsupported(
                "profile graph patch needs consistent orientation",
            ));
        }
        for v in &f.vertices {
            if dot(diff(source.vertices[v].map(f64::from), origin), normal).abs() > scale * 2e-6 {
                return Err(unsupported("profile graph patch must lie in one plane"));
            }
        }
        for i in 0..4 {
            let a = project(f.vertices[i]);
            let b = project(f.vertices[(i + 1) % 4]);
            let c = project(f.vertices[(i + 2) % 4]);
            if area(a, b, c) <= 0. {
                return Err(unsupported("profile patch quads must be strictly convex"));
            }
        }
        quads.push(f.vertices.clone());
    }
    let (mut boundary, internal) = quad_junction::disk(&quads, None)?;
    if boundary.len() > 64 || boundary.len() < 3 * edges.len() || !boundary.len().is_multiple_of(2)
    {
        return Err(unsupported(
            "profile graph needs an even patch boundary count between three times arm count and 64",
        ));
    }
    let boundary_set = boundary.iter().copied().collect::<BTreeSet<_>>();
    let old = quads.iter().flatten().copied().collect::<BTreeSet<_>>();
    let retiring = old
        .difference(&boundary_set)
        .copied()
        .collect::<BTreeSet<_>>();
    if !retiring.contains(&center) || counts.keys().any(|v| !old.contains(v)) {
        return Err(unsupported(
            "profile graph must lie inside its selected patch",
        ));
    }
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| retiring.contains(v)))
    {
        return Err(unsupported(
            "profile graph patch interior has outside attachments",
        ));
    }
    if source
        .edges
        .values()
        .any(|e| internal.contains(&key(e.vertices)) && (e.seam || e.crease != 0.))
    {
        return Err(unsupported(
            "profile graph cannot retire marked interior edges",
        ));
    }
    let mut arms = counts
        .keys()
        .filter(|v| **v != center)
        .map(|v| {
            let q = project(*v);
            let length = (q[0] * q[0] + q[1] * q[1]).sqrt();
            Arm {
                u: q.map(|a| a / length),
                length,
                tip: *v,
            }
        })
        .collect::<Vec<_>>();
    arms.sort_by(|a, b| a.u[1].atan2(a.u[0]).total_cmp(&b.u[1].atan2(b.u[0])));
    let mouth_tips = arms
        .iter()
        .filter(|a| boundary_set.contains(&a.tip))
        .map(|a| a.tip)
        .collect::<Vec<_>>();
    if mouth_tips.len() > 1 {
        return Err(unsupported(
            "profile graph supports at most one boundary mouth per local star",
        ));
    }
    let mouth = mouth_tips.first().copied();
    let mouth_shift = if let Some(tip) = mouth {
        let ai = arms.iter().position(|a| a.tip == tip).unwrap();
        arms.rotate_left(ai);
        let i = boundary.iter().position(|v| *v == tip).unwrap();
        let before = boundary[(i + boundary.len() - 1) % boundary.len()];
        let after = boundary[(i + 1) % boundary.len()];
        for pair in [key([before, tip]), key([tip, after])] {
            if source
                .edges
                .values()
                .any(|e| key(e.vertices) == pair && (e.seam || e.crease != 0.))
            {
                return Err(unsupported(
                    "profile mouth cannot retire seam or crease boundary policies",
                ));
            }
        }
        let a = &arms[0];
        let t = project(tip);
        let previous = project(before);
        let next = project(after);
        let normal = [-a.u[1], a.u[0]];
        let along = |q: [f64; 2]| (q[0] - t[0]) * a.u[0] + (q[1] - t[1]) * a.u[1];
        let across = |q: [f64; 2]| (q[0] - t[0]) * normal[0] + (q[1] - t[1]) * normal[1];
        if along(previous).abs() > scale * 1e-7
            || along(next).abs() > scale * 1e-7
            || across(previous) >= -p.width
            || across(next) <= p.width
            || source
                .faces
                .iter()
                .any(|(id, f)| !selected.contains(id) && f.vertices.contains(&tip))
            || boundary.len() < 3 * arms.len() + 1
        {
            return Err(unsupported(
                "profile mouth requires a true straight transverse boundary with both neighboring vertices beyond shoulder width and enough boundary samples",
            ));
        }
        Some((i + boundary.len() - 1) % boundary.len())
    } else {
        None
    };
    for i in 0..arms.len() {
        let a = &arms[i];
        let b = &arms[(i + 1) % arms.len()];
        let mut angle = b.u[1].atan2(b.u[0]) - a.u[1].atan2(a.u[0]);
        if angle <= 0. {
            angle += std::f64::consts::TAU;
        }
        if angle < 0.35 || angle > std::f64::consts::PI + 1e-7 || a.length < 3. * p.width {
            return Err(unsupported(
                "profile star sectors require angles in [0.35,pi] and arm lengths at least three widths",
            ));
        }
    }
    // Every contour has the same exact feature corners; subdivisions only split
    // straight contour segments and never approximate the physical profile.
    let contour = |w| profile_contour(&arms, mouth, w);
    let outer = contour(p.width);
    let projected_boundary = boundary.iter().map(|v| project(*v)).collect::<Vec<_>>();
    let inner = contour(p.floor_width);
    let (samples, shift) = correspondence(&outer, &inner, &projected_boundary, mouth_shift)?;
    boundary.rotate_left(shift);
    Ok(Prepared {
        boundary,
        retiring,
        arms,
        mouth,
        origin,
        x,
        y,
        normal,
        scale,
        parent,
        samples,
    })
}

/// Prefer convex floor quads so their arithmetic face points remain inside the
/// represented floor during finite subdivision. Straight contour stations are
/// intentional and may produce a zero corner cross. Final geometry still uses
/// the existing strict triangle/fold/contact audits; this is a template quality
/// preference, not a new geometric tolerance or a subdivision guarantee.
fn convex_floor_fan(inner: &[[f64; 2]], samples: &[(usize, f64)]) -> bool {
    let n = samples.len();
    (0..n).step_by(2).all(|i| {
        let q = [
            [0., 0.],
            contour_sample(inner, samples[i]),
            contour_sample(inner, samples[(i + 1) % n]),
            contour_sample(inner, samples[(i + 2) % n]),
        ];
        let scale = q
            .iter()
            .map(|p| p[0] * p[0] + p[1] * p[1])
            .fold(0., f64::max);
        (0..4).all(|j| area(q[j], q[(j + 1) % 4], q[(j + 2) % 4]) >= -64. * f64::EPSILON * scale)
    })
}
