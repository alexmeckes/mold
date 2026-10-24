//! Position-only fairing measured on explicit finite Catmull–Clark samples.
use super::*;
type Point = [f64; 3];
type Mask = BTreeMap<usize, f64>;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub strength: f32,
    pub iterations: u32,
    /// Normalized projected coordinate-minimizer residual on represented positions.
    pub tolerance: f32,
    /// World-space radius about each free vertex's original position.
    pub max_displacement: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub subdivision_levels: u32,
    pub vertex_samples: usize,
    pub edge_samples: usize,
    pub normalization_edge_length: f64,
    pub initial_bending: f64,
    pub bending: f64,
    pub fidelity: f64,
    pub initial_objective: f64,
    pub objective: f64,
    pub max_displacement: f64,
    pub iterations: u32,
    pub projected_residual: f64,
    pub converged: bool,
}
fn accumulate(out: &mut Mask, mask: &Mask, weight: f64) {
    for (&i, &v) in mask {
        *out.entry(i).or_default() += weight * v;
    }
}
fn norm(p: Point) -> f64 {
    p.iter().map(|x| x * x).sum::<f64>().sqrt()
}
fn difference(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn normal(p: [Point; 3]) -> Point {
    let a = difference(p[1], p[0]);
    let b = difference(p[2], p[0]);
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn triangle_feature(p: [Point; 3]) -> f64 {
    let a = difference(p[1], p[0]);
    let b = difference(p[2], p[0]);
    let area = norm([
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]);
    (0..3)
        .map(|i| {
            let length = norm(difference(p[i], p[(i + 1) % 3]));
            length.min(area / length)
        })
        .fold(f64::INFINITY, f64::min)
}
fn mask_value(mask: &Mask, points: &[Point]) -> Point {
    std::array::from_fn(|k| mask.iter().map(|(&i, &w)| w * points[i][k]).sum())
}
fn project(target: Point, rest: Point, radius: f64) -> Point {
    let delta = difference(target, rest);
    let length = norm(delta);
    if length > radius {
        std::array::from_fn(|k| rest[k] + delta[k] * radius / length)
    } else {
        target
    }
}
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_with_report(source, faces, pins, params).map(|(plan, _)| plan)
}
/// The report describes the final represented f32 candidate, not a limit surface.
pub fn build_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<(OperationPlan, Report), ModelError> {
    build_mode(source, faces, pins, params, false)
}
pub(crate) fn build_mode(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
    crease_aware: bool,
) -> Result<(OperationPlan, Report), ModelError> {
    if !(4..=64).contains(&faces.len())
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
        || !(1..=256).contains(&params.iterations)
        || !params.strength.is_finite()
        || params.strength <= 0.
        || params.strength > 1.
        || !params.tolerance.is_finite()
        || params.tolerance <= 0.
        || params.tolerance > 1.
        || !params.max_displacement.is_finite()
        || params.max_displacement <= 0.
        || params.max_displacement > 1e6
    {
        return Err(invalid(
            "subdivision fairing requires 4..64 distinct quads, strength/tolerance in (0,1], iterations 1..256 and max_displacement in (0,1e6]",
        ));
    }
    boundary_extrude::source_budget(source)?;
    if crease_aware
        && source
            .edges
            .values()
            .any(|e| !e.crease.is_finite() || !(0. ..=1.).contains(&e.crease))
    {
        return Err(invalid("crease fairing requires crease weights in [0,1]"));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let polygons = faces
        .iter()
        .map(|id| {
            let f = source
                .faces
                .get(id)
                .ok_or_else(|| invalid("missing subdivision fairing face"))?;
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() || f.quad_diagonal.is_none() {
                return Err(unsupported(
                    "subdivision fairing requires explicit-diagonal quads without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (boundary, internal_edges) = quad_junction::disk(&polygons, None)?;
    let boundary = boundary.into_iter().collect::<BTreeSet<_>>();
    let ids = polygons
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if ids.len() > 81 {
        return Err(unsupported(
            "subdivision fairing supports at most 81 patch vertices",
        ));
    }
    let interior = ids
        .iter()
        .copied()
        .filter(|v| !boundary.contains(v))
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "subdivision fairing requires complete interior vertex fans",
        ));
    }
    let pinned = pins.iter().copied().collect::<BTreeSet<_>>();
    if pinned.len() != pins.len() || pinned.iter().any(|v| !ids.contains(v)) {
        return Err(invalid(
            "subdivision fairing pins must be distinct patch vertices",
        ));
    }
    let lookup = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect::<BTreeMap<_, _>>();
    let crease_vertices = source
        .edges
        .values()
        .filter(|e| crease_aware && e.crease > 0.)
        .flat_map(|e| e.vertices)
        .filter(|v| lookup.contains_key(v))
        .collect::<BTreeSet<_>>();
    let mut fractional = source
        .edges
        .values()
        .filter(|e| crease_aware && e.crease > 0. && e.crease < 1.)
        .flat_map(|e| e.vertices)
        .collect::<BTreeSet<_>>();
    // Dart endpoints use a smooth vertex mask even with a binary sharp edge.
    // Freeze their full face support as well as fractional crease supports.
    for &v in &crease_vertices {
        let count = source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v) && e.crease == 1.)
            .count();
        if count < 2 {
            fractional.insert(v);
        }
    }
    let mut protected = crease_vertices.clone();
    for q in &polygons {
        if q.iter().any(|v| fractional.contains(v)) {
            protected.extend(q);
        }
    }
    let fixed = pinned.union(&protected).copied().collect::<BTreeSet<_>>();
    let free = interior
        .difference(&fixed)
        .map(|v| lookup[v])
        .collect::<Vec<_>>();
    if free.is_empty() {
        return Err(invalid(
            "subdivision fairing needs an unpinned interior vertex",
        ));
    }
    let patch_edges = source
        .edges
        .values()
        .filter(|e| {
            e.vertices.iter().all(|v| lookup.contains_key(v))
                && polygons
                    .iter()
                    .any(|q| (0..4).any(|i| key([q[i], q[(i + 1) % 4]]) == key(e.vertices)))
        })
        .collect::<Vec<_>>();
    if patch_edges
        .iter()
        .any(|e| !crease_aware && e.crease != 0. && e.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "subdivision fairing sampled fans require zero crease weights",
        ));
    }
    let scale = patch_edges
        .iter()
        .map(|e| {
            norm(difference(
                source.vertices[&e.vertices[0]].map(f64::from),
                source.vertices[&e.vertices[1]].map(f64::from),
            ))
        })
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. || f64::from(params.max_displacement) > 10. * scale {
        return Err(invalid(
            "subdivision fairing max_displacement exceeds ten minimum patch edges",
        ));
    }
    let origin = source.vertices[&ids[0]].map(f64::from);
    let rest = ids
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .map(|p| std::array::from_fn(|k| (p[k] - origin[k]) / scale))
        .collect::<Vec<Point>>();
    for &v in &ids {
        boundary_extrude::represented(source.vertices[&v].map(f64::from), scale)?;
    }
    let face_masks = polygons
        .iter()
        .map(|q| q.iter().map(|v| (lookup[v], 0.25)).collect::<Mask>())
        .collect::<Vec<_>>();
    let mut edge_masks = BTreeMap::new();
    for pair in &internal_edges {
        let adjacent = polygons
            .iter()
            .enumerate()
            .filter(|(_, q)| (0..4).any(|i| key([q[i], q[(i + 1) % 4]]) == *pair))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let mut mask = Mask::from([(lookup[&pair[0]], 0.25), (lookup[&pair[1]], 0.25)]);
        for f in adjacent {
            accumulate(&mut mask, &face_masks[f], 0.25);
        }
        if crease_aware {
            let sharpness = f64::from(
                patch_edges
                    .iter()
                    .find(|e| key(e.vertices) == *pair)
                    .unwrap()
                    .crease,
            );
            for value in mask.values_mut() {
                *value *= 1. - sharpness;
            }
            for v in pair {
                *mask.entry(lookup[v]).or_default() += sharpness * 0.5;
            }
        }
        edge_masks.insert(*pair, mask);
    }
    let mut vertex_masks = BTreeMap::new();
    for &v in &interior {
        let edges = internal_edges
            .iter()
            .filter(|e| e.contains(&v))
            .collect::<Vec<_>>();
        let n = edges.len();
        let incident = polygons
            .iter()
            .enumerate()
            .filter(|(_, q)| q.contains(&v))
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if !(3..=16).contains(&n) || incident.len() != n {
            return Err(unsupported(
                "subdivision fairing supports complete interior valence 3..16",
            ));
        }
        let mut mask = Mask::from([(lookup[&v], (n as f64 - 3.) / n as f64)]);
        for f in incident {
            accumulate(&mut mask, &face_masks[f], 1. / (n * n) as f64);
        }
        for e in edges {
            for vertex in e {
                *mask.entry(lookup[vertex]).or_default() += 1. / (n * n) as f64;
            }
        }
        if crease_aware {
            let mut neighbors = patch_edges
                .iter()
                .filter(|e| e.vertices.contains(&v))
                .map(|e| {
                    (
                        if e.vertices[0] == v {
                            e.vertices[1]
                        } else {
                            e.vertices[0]
                        },
                        f64::from(e.crease),
                    )
                })
                .collect::<Vec<_>>();
            neighbors.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            let second = neighbors.get(1).map_or(0., |p| p.1);
            let third = neighbors.get(2).map_or(0., |p| p.1);
            for value in mask.values_mut() {
                *value *= 1. - second;
            }
            *mask.entry(lookup[&v]).or_default() += 0.75 * (second - third) + third;
            for &(n, _) in neighbors.iter().take(2) {
                *mask.entry(lookup[&n]).or_default() += 0.125 * (second - third);
            }
        }
        vertex_masks.insert(v, mask);
    }
    let mut rows = vec![];
    for &v in interior.difference(&crease_vertices) {
        let edges = internal_edges
            .iter()
            .filter(|e| e.contains(&v))
            .collect::<Vec<_>>();
        let mut row = vertex_masks[&v].clone();
        for e in &edges {
            accumulate(&mut row, &edge_masks[*e], -1. / edges.len() as f64);
        }
        rows.push(row);
    }
    let vertex_samples = rows.len();
    for pair in internal_edges.iter().filter(|e| {
        e.iter().all(|v| interior.contains(v))
            && (!crease_aware
                || patch_edges
                    .iter()
                    .find(|p| key(p.vertices) == **e)
                    .unwrap()
                    .crease
                    == 0.)
    }) {
        let mut row = edge_masks[pair].clone();
        for v in pair {
            accumulate(&mut row, &vertex_masks[v], -0.25);
        }
        for (f, _) in polygons
            .iter()
            .enumerate()
            .filter(|(_, q)| (0..4).any(|i| key([q[i], q[(i + 1) % 4]]) == *pair))
        {
            accumulate(&mut row, &face_masks[f], -0.25);
        }
        rows.push(row);
    }
    if rows.is_empty() {
        return Err(unsupported("crease fairing requires smooth-region samples"));
    }
    let bending = |p: &[Point]| {
        rows.iter()
            .map(|r| norm(mask_value(r, p)).powi(2))
            .sum::<f64>()
            / rows.len() as f64
    };
    let fidelity = |p: &[Point]| {
        free.iter()
            .map(|&i| norm(difference(p[i], rest[i])).powi(2))
            .sum::<f64>()
            / free.len() as f64
    };
    let strength = f64::from(params.strength);
    let mut matrix = vec![vec![0.; ids.len()]; ids.len()];
    for row in &rows {
        for (&i, &a) in row {
            for (&j, &b) in row {
                matrix[i][j] += strength * a * b / rows.len() as f64;
            }
        }
    }
    for &i in &free {
        matrix[i][i] += (1. - strength) / free.len() as f64;
    }
    let radius = f64::from(params.max_displacement) / scale;
    let target = |i: usize, p: &[Point]| -> Result<Point, ModelError> {
        let diagonal = matrix[i][i];
        if diagonal <= 1e-15 || !diagonal.is_finite() {
            return Err(unsupported(
                "subdivision fairing has an unconstrained sample direction",
            ));
        }
        let q = std::array::from_fn(|k| {
            ((1. - strength) * rest[i][k] / free.len() as f64
                - (0..ids.len())
                    .filter(|&j| j != i)
                    .map(|j| matrix[i][j] * p[j][k])
                    .sum::<f64>())
                / diagonal
        });
        Ok(project(q, rest[i], radius))
    };
    let initial_bending = bending(&rest);
    let initial_objective = strength * initial_bending;
    let mut points = rest.clone();
    let mut iterations = 0;
    for iteration in 1..=params.iterations {
        for &i in &free {
            points[i] = target(i, &points)?;
        }
        iterations = iteration;
        let residual = free
            .iter()
            .map(|&i| target(i, &points).map(|p| norm(difference(p, points[i]))))
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .fold(0., f64::max);
        if residual <= f64::from(params.tolerance) * 0.5 {
            break;
        }
    }
    let mut mesh = source.clone();
    let mut moved = vec![];
    let desired = points
        .iter()
        .map(|p| std::array::from_fn(|k| origin[k] + scale * p[k]))
        .collect::<Vec<Point>>();
    let mut feature = vec![scale; ids.len()];
    for &id in faces {
        let face = &source.faces[&id];
        for t in face_triangles(source, face)? {
            let indices = t.map(|k| lookup[&face.vertices[k]]);
            let before = indices.map(|i| source.vertices[&ids[i]].map(f64::from));
            let after = indices.map(|i| desired[i]);
            let old_normal = normal(before);
            let a = difference(after[1], after[0]);
            let b = difference(after[2], after[0]);
            let normal = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            if dot(old_normal, normal) <= 0. {
                return Err(unsupported(
                    "subdivision fairing reverses a source triangle",
                ));
            }
            let local = triangle_feature(before).min(triangle_feature(after));
            if !local.is_finite() || local <= scale * 1e-10 {
                return Err(unsupported(
                    "subdivision fairing collapses a surface feature",
                ));
            }
            for i in indices {
                feature[i] = feature[i].min(local);
            }
        }
    }
    for &i in &free {
        let mut p = boundary_extrude::represented(desired[i], feature[i])?;
        let old = source.vertices[&ids[i]];
        // Nearest rounding at an active ball constraint can point outward.
        // Move at most twelve individual f32 ULPs toward the exact rest point;
        // all original feature precision and final residual/objective audits apply.
        for _ in 0..12 {
            if norm(difference(p.map(f64::from), old.map(f64::from)))
                <= f64::from(params.max_displacement)
            {
                break;
            }
            let k = (0..3)
                .filter(|&k| p[k] != old[k])
                .max_by(|&a, &b| {
                    let reduction = |k: usize| {
                        let next = if p[k] > old[k] {
                            p[k].next_down()
                        } else {
                            p[k].next_up()
                        };
                        let d = f64::from(p[k]) - f64::from(old[k]);
                        let e = f64::from(next) - f64::from(old[k]);
                        d * d - e * e
                    };
                    reduction(a).total_cmp(&reduction(b))
                })
                .ok_or_else(|| {
                    unsupported("subdivision fairing cannot represent displacement bound")
                })?;
            p[k] = if p[k] > old[k] {
                p[k].next_down()
            } else {
                p[k].next_up()
            };
        }
        if norm(difference(p.map(f64::from), old.map(f64::from)))
            > f64::from(params.max_displacement)
        {
            return Err(unsupported(
                "subdivision fairing represented displacement exceeds bound",
            ));
        }
        if p != source.vertices[&ids[i]] {
            mesh.vertices.insert(ids[i], p);
            moved.push(ids[i]);
        }
    }
    for (i, v) in ids.iter().enumerate() {
        points[i] = std::array::from_fn(|k| (f64::from(mesh.vertices[v][k]) - origin[k]) / scale);
    }
    let projected_residual = free
        .iter()
        .map(|&i| target(i, &points).map(|p| norm(difference(p, points[i]))))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .fold(0., f64::max);
    let final_bending = bending(&points);
    let final_fidelity = fidelity(&points);
    let objective = strength * final_bending + (1. - strength) * final_fidelity;
    if !objective.is_finite()
        || !projected_residual.is_finite()
        || projected_residual > f64::from(params.tolerance)
    {
        return Err(unsupported(
            "subdivision fairing represented projected residual did not converge",
        ));
    }
    if moved.is_empty() || final_bending >= initial_bending || objective >= initial_objective {
        return Err(unsupported(
            "subdivision fairing must improve represented sampled bending and objective",
        ));
    }
    // Recheck represented feature conditioning as well as ordinary polygon/contact audits.
    for &id in faces {
        let face = &mesh.faces[&id];
        for t in face_triangles(&mesh, face)? {
            let indices = t.map(|k| lookup[&face.vertices[k]]);
            let represented = indices.map(|i| mesh.vertices[&ids[i]].map(f64::from));
            let before = indices.map(|i| source.vertices[&ids[i]].map(f64::from));
            if dot(normal(before), normal(represented)) <= 0. {
                return Err(unsupported(
                    "subdivision fairing represented triangle reverses",
                ));
            }
            let local = triangle_feature(represented);
            if !local.is_finite() || local <= scale * 1e-10 {
                return Err(unsupported(
                    "subdivision fairing represented feature collapses",
                ));
            }
            for i in indices {
                if free.contains(&i) {
                    let bound = feature[i].min(local);
                    boundary_extrude::represented(desired[i], bound)?;
                    if (0..3).any(|k| {
                        (desired[i][k] - f64::from(mesh.vertices[&ids[i]][k])).abs() > bound * 2e-6
                    }) {
                        return Err(unsupported(
                            "subdivision fairing exceeds represented feature precision",
                        ));
                    }
                }
            }
        }
    }
    let maximum = free
        .iter()
        .map(|&i| {
            norm(difference(
                mesh.vertices[&ids[i]].map(f64::from),
                source.vertices[&ids[i]].map(f64::from),
            ))
        })
        .fold(0., f64::max);
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), faces.to_vec()),
            ("patch".into(), faces.to_vec()),
        ]),
        faces.iter().map(|&id| (id, vec![id])).collect(),
    )?;
    plan.vertex_roles = BTreeMap::from([
        ("boundary".into(), boundary.into_iter().collect()),
        ("pinned".into(), pinned.into_iter().collect()),
        ("interior".into(), interior.into_iter().collect()),
        ("moved".into(), moved),
    ]);
    if crease_aware {
        plan.vertex_roles
            .insert("crease".into(), crease_vertices.into_iter().collect());
        plan.vertex_roles
            .insert("protected".into(), protected.into_iter().collect());
    }
    Ok((
        plan,
        Report {
            subdivision_levels: 1,
            vertex_samples,
            edge_samples: rows.len() - vertex_samples,
            normalization_edge_length: scale,
            initial_bending,
            bending: final_bending,
            fidelity: final_fidelity,
            initial_objective,
            objective,
            max_displacement: maximum,
            iterations,
            projected_residual,
            converged: true,
        },
    ))
}
