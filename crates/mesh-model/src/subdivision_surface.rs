//! Position-only bounded inverse control of explicit one-pass Catmull–Clark samples.
//! The solve minimizes mean squared sample error plus regularization times mean
//! squared free-cage motion, normalized by the shortest selected cage edge.
//! Boundary vertices, explicit pins, topology and all non-position fields stay fixed.
use super::*;
type Point = [f64; 3];
type Mask = BTreeMap<usize, f64>;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Sample {
    pub face: FaceId,
    pub corner: u32,
    pub triangle: u32,
    /// Nonnegative weights summing to one within 1e-6; normalized in f64 before interpolation.
    pub barycentric: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Handle {
    pub sample: Sample,
    pub target: [f32; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub regularization: f32,
    pub iterations: u32,
    pub tolerance: f32,
    pub max_displacement: f32,
    pub max_error: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub subdivision_levels: u32,
    pub handles: usize,
    pub normalization_edge_length: f64,
    pub initial_objective: f64,
    pub objective: f64,
    pub max_displacement: f64,
    /// Maximum Euclidean f32 conversion/constraint-repair error from the continuous iterate.
    pub max_quantization_error: f64,
    /// max_quantization_error divided by normalization_edge_length; at most tolerance / 2.
    pub normalized_quantization_error: f64,
    pub iterations: u32,
    pub projected_residual: f64,
    pub converged: bool,
    pub target_rms_error: f64,
    pub target_max_error: f64,
}
/// A sample measured only along the supplied orthonormal world-space axes.
#[derive(Clone, Debug)]
pub struct ProjectedHandle {
    pub sample: Sample,
    pub target: [f32; 3],
    pub axes: Vec<[f64; 3]>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SampleFrame {
    pub point: [f64; 3],
    pub normal: [f64; 3],
    pub triangle: [[f64; 3]; 3],
    pub tangent: [f64; 3],
}
// Conditioning is independent of exact authored placement. The inverse solve is
// approximate: its f32 conversion error consumes the explicit convergence budget.
fn conditioned(p: Point, feature: f64) -> Result<(), ModelError> {
    if p.iter()
        .any(|v| !v.is_finite() || v.abs() > feature * 1e8 || !(*v as f32).is_finite())
    {
        return Err(unsupported(
            "subdivision surface exceeds local feature coordinate conditioning",
        ));
    }
    Ok(())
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
pub fn build_handles(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    handles: &[Handle],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_handles_with_report(source, faces, pins, handles, params).map(|(plan, _)| plan)
}
/// The report describes the final represented f32 candidate, not a limit surface.
pub fn build_handles_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    handles: &[Handle],
    params: &Params,
) -> Result<(OperationPlan, Report), ModelError> {
    solve_handles(
        source,
        faces,
        pins,
        handles,
        params,
        SolveOptions {
            measurement: None,
            bending_weight: 0.,
            allow_duplicates: false,
        },
    )
}
/// Plan a projected solve, retaining the same publication recipe boundary.
pub fn build_projected_handles(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    handles: &[ProjectedHandle],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_projected_handles_with_report(source, faces, pins, handles, params).map(|(plan, _)| plan)
}
/// Solve projected sample error plus the original full cage-motion regularization.
/// Report target errors are Euclidean lengths in the measured subspace.
pub fn build_projected_handles_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    handles: &[ProjectedHandle],
    params: &Params,
) -> Result<(OperationPlan, Report), ModelError> {
    for h in handles {
        if !(1..=3).contains(&h.axes.len())
            || h.axes.iter().any(|a| a.iter().any(|x| !x.is_finite()))
        {
            return Err(invalid(
                "projected handles require 1..3 finite orthonormal axes",
            ));
        }
        for (i, a) in h.axes.iter().enumerate() {
            for (j, b) in h.axes.iter().enumerate() {
                if (dot(*a, *b) - if i == j { 1. } else { 0. }).abs() > 1e-10 {
                    return Err(invalid(
                        "projected handle axes must be orthonormal within 1e-10",
                    ));
                }
            }
        }
    }
    let ordinary = handles
        .iter()
        .map(|h| Handle {
            sample: h.sample.clone(),
            target: h.target,
        })
        .collect::<Vec<_>>();
    let axes = handles.iter().map(|h| h.axes.clone()).collect::<Vec<_>>();
    solve_handles(
        source,
        faces,
        pins,
        &ordinary,
        params,
        SolveOptions {
            measurement: Some(&axes),
            bending_weight: 0.,
            allow_duplicates: false,
        },
    )
}
struct SolveOptions<'a> {
    measurement: Option<&'a [Vec<Point>]>,
    bending_weight: f64,
    allow_duplicates: bool,
}
fn solve_handles(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    handles: &[Handle],
    params: &Params,
    options: SolveOptions<'_>,
) -> Result<(OperationPlan, Report), ModelError> {
    let SolveOptions {
        measurement,
        bending_weight,
        allow_duplicates,
    } = options;
    let error_squared = |delta: Point, index: usize| -> f64 {
        match measurement {
            None => norm(delta).powi(2),
            Some(axes) => axes[index].iter().map(|a| dot(*a, delta).powi(2)).sum(),
        }
    };
    let error_length = |delta: Point, index: usize| -> f64 {
        match measurement {
            None => norm(delta),
            Some(_) => error_squared(delta, index).sqrt(),
        }
    };
    if !(4..=64).contains(&faces.len())
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
        || !(1..=256).contains(&params.iterations)
        || !params.regularization.is_finite()
        || params.regularization <= 0.
        || params.regularization > 1.
        || !params.tolerance.is_finite()
        || params.tolerance <= 0.
        || params.tolerance > 1.
        || !params.max_displacement.is_finite()
        || params.max_displacement <= 0.
        || params.max_displacement > 1e6
    {
        return Err(invalid(
            "subdivision surface requires 4..64 distinct quads, regularization/tolerance in (0,1], iterations 1..256 and max_displacement in (0,1e6]",
        ));
    }
    if handles.is_empty()
        || handles.len() > 256
        || !params.max_error.is_finite()
        || params.max_error <= 0.
        || handles
            .iter()
            .any(|h| h.target.iter().any(|v| !v.is_finite()) || !faces.contains(&h.sample.face))
    {
        return Err(invalid(
            "subdivision surface requires 1..256 finite handles on selected faces and positive max_error",
        ));
    }
    // This bounded-source check includes full structural and geometric validation.
    boundary_extrude::source_budget(source)?;
    for (i, h) in handles.iter().enumerate() {
        if !allow_duplicates && handles[..i].iter().any(|x| x.sample == h.sample) {
            return Err(invalid("duplicate subdivision sample address"));
        }
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let polygons = faces
        .iter()
        .map(|id| {
            let f = source
                .faces
                .get(id)
                .ok_or_else(|| invalid("missing subdivision surface face"))?;
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() || f.quad_diagonal.is_none() {
                return Err(diagnostics::failure(
                    diagnostics::DiagnosticCode::UnsupportedTopology,
                    "faces",
                    "subdivision surface requires explicit-diagonal quads without holes",
                    None,
                    None,
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (boundary, _internal_edges) = quad_junction::disk(&polygons, None)?;
    let boundary = boundary.into_iter().collect::<BTreeSet<_>>();
    let ids = polygons
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if ids.len() > 81 {
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::BoundExceeded,
            "faces",
            "subdivision surface supports at most 81 patch vertices",
            Some(ids.len() as f64),
            Some(81.),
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
            "subdivision surface requires complete interior vertex fans",
        ));
    }
    let pinned = pins.iter().copied().collect::<BTreeSet<_>>();
    if pinned.len() != pins.len() || pinned.iter().any(|v| !ids.contains(v)) {
        return Err(invalid(
            "subdivision surface pins must be distinct patch vertices",
        ));
    }
    let lookup = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect::<BTreeMap<_, _>>();
    let free = interior
        .difference(&pinned)
        .map(|v| lookup[v])
        .collect::<Vec<_>>();
    let support = diagnostics::patch_support(source, faces, pins)?;
    debug_assert_eq!(free.len(), support.free_vertices);
    if support.free_vertices == 0 {
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::NoFreeVertices,
            "pins",
            "subdivision surface needs an unpinned interior vertex",
            Some(0.),
            None,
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
        .any(|e| e.crease != 0. && e.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "subdivision surface sampled fans require zero crease weights",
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
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::BoundExceeded,
            "solver.max_displacement",
            "subdivision surface max_displacement exceeds ten minimum patch edges",
            Some(f64::from(params.max_displacement)),
            Some(10. * scale),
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
    let sample_rows = handles
        .iter()
        .map(|h| sample_masks(source, &h.sample))
        .collect::<Result<Vec<_>, _>>()?;
    let rows = sample_rows
        .iter()
        .map(|masks| {
            let mut row = Mask::new();
            for (mask, weight) in masks {
                for (&v, &w) in mask {
                    if let Some(&i) = lookup.get(&v) {
                        *row.entry(i).or_default() += w * weight;
                    }
                }
            }
            row
        })
        .collect::<Vec<_>>();
    if !rows.iter().any(|r| {
        free.iter()
            .any(|i| r.get(i).is_some_and(|w| w.abs() > 1e-15))
    }) {
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::NoFreeInfluence,
            "samples",
            "handles have no free cage influence",
            None,
            None,
        ));
    }
    let baseline = evaluate_samples(
        source,
        &handles.iter().map(|h| h.sample.clone()).collect::<Vec<_>>(),
    )?;
    let targets = handles
        .iter()
        .zip(&baseline)
        .zip(&rows)
        .map(|((h, b), r)| {
            let current = mask_value(r, &rest);
            std::array::from_fn(|k| current[k] + (f64::from(h.target[k]) - b[k]) / scale)
        })
        .collect::<Vec<Point>>();
    let data_error = |p: &[Point]| {
        rows.iter()
            .zip(&targets)
            .enumerate()
            .map(|(i, (r, t))| error_squared(difference(mask_value(r, p), *t), i))
            .sum::<f64>()
            / rows.len() as f64
    };
    let fidelity = |p: &[Point]| {
        free.iter()
            .map(|&i| norm(difference(p[i], rest[i])).powi(2))
            .sum::<f64>()
            / free.len() as f64
    };

    let bending_rows = if bending_weight > 0. {
        finite_bending_rows(&polygons, &lookup, &interior)?
    } else {
        Vec::new()
    };
    let bending = |p: &[Point]| {
        bending_rows
            .iter()
            .map(|r| norm(mask_value(r, p)).powi(2))
            .sum::<f64>()
            / bending_rows.len().max(1) as f64
    };
    let regularization = f64::from(params.regularization);
    let mut matrix = vec![vec![0.; ids.len()]; ids.len()];
    for row in &rows {
        for (&i, &a) in row {
            for (&j, &b) in row {
                matrix[i][j] += a * b / rows.len() as f64;
            }
        }
    }
    for &i in &free {
        matrix[i][i] += regularization / free.len() as f64;
    }
    let radius = f64::from(params.max_displacement) / scale;
    let target = |i: usize, p: &[Point]| -> Result<Point, ModelError> {
        if let Some(axes) = measurement {
            let reg = regularization / free.len() as f64;
            let mut a = [[0.; 3]; 3];
            let mut b = rest[i].map(|x| reg * x);
            for (k, row) in a.iter_mut().enumerate() {
                row[k] = reg;
            }
            for (h, row) in rows.iter().enumerate() {
                let w = row.get(&i).copied().unwrap_or(0.);
                let other = std::array::from_fn(|k| {
                    row.iter()
                        .filter(|(j, _)| **j != i)
                        .map(|(&j, &v)| v * p[j][k])
                        .sum::<f64>()
                });
                for axis in &axes[h] {
                    let rhs = dot(*axis, difference(targets[h], other));
                    for k in 0..3 {
                        b[k] += w * axis[k] * rhs / rows.len() as f64;
                        for l in 0..3 {
                            a[k][l] += w * w * axis[k] * axis[l] / rows.len() as f64;
                        }
                    }
                }
            }
            for row in &bending_rows {
                let w = row.get(&i).copied().unwrap_or(0.);
                let weight = bending_weight / bending_rows.len().max(1) as f64;
                for k in 0..3 {
                    a[k][k] += weight * w * w;
                    b[k] -= weight
                        * w
                        * row
                            .iter()
                            .filter(|(j, _)| **j != i)
                            .map(|(&j, &v)| v * p[j][k])
                            .sum::<f64>();
                }
            }
            return bounded_quadratic(a, b, rest[i], radius);
        }
        let diagonal = matrix[i][i];
        if diagonal <= 1e-15 || !diagonal.is_finite() {
            return Err(unsupported(
                "subdivision surface has an unconstrained sample direction",
            ));
        }
        let q = std::array::from_fn(|k| {
            (regularization * rest[i][k] / free.len() as f64
                + rows
                    .iter()
                    .zip(&targets)
                    .map(|(r, t)| r.get(&i).copied().unwrap_or(0.) * t[k] / rows.len() as f64)
                    .sum::<f64>()
                - (0..ids.len())
                    .filter(|&j| j != i)
                    .map(|j| matrix[i][j] * p[j][k])
                    .sum::<f64>())
                / diagonal
        });
        Ok(project(q, rest[i], radius))
    };
    let initial_objective = bending_weight * bending(&rest)
        + baseline
            .iter()
            .zip(handles)
            .enumerate()
            .map(|(i, (p, h))| error_squared(difference(*p, h.target.map(f64::from)), i))
            .sum::<f64>()
            / handles.len() as f64
            / scale.powi(2);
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
                    "subdivision surface reverses a source triangle",
                ));
            }
            let local = triangle_feature(before).min(triangle_feature(after));
            if !local.is_finite() || local <= scale * 1e-10 {
                return Err(unsupported(
                    "subdivision surface collapses a surface feature",
                ));
            }
            for i in indices {
                feature[i] = feature[i].min(local);
            }
        }
    }
    for (i, &v) in ids.iter().enumerate() {
        conditioned(source.vertices[&v].map(f64::from), feature[i])?;
        conditioned(desired[i], feature[i])?;
    }
    let mut max_quantization_error = 0f64;
    for &i in &free {
        let mut p = desired[i].map(|v| v as f32);
        let old = source.vertices[&ids[i]];
        // Nearest rounding at an active ball constraint can point outward.
        // Move at most twelve individual f32 ULPs toward the exact rest point;
        // the complete conversion/repair error and final residual/objective are audited.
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
                    unsupported("subdivision surface cannot represent displacement bound")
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
                "subdivision surface represented displacement exceeds bound",
            ));
        }
        let quantization_error = norm(difference(p.map(f64::from), desired[i]));
        if !quantization_error.is_finite()
            || quantization_error > 0.5 * f64::from(params.tolerance) * scale
        {
            return Err(diagnostics::failure(
                diagnostics::DiagnosticCode::NonConvergence,
                "solver.tolerance",
                "subdivision surface quantization exceeds requested convergence budget",
                Some(2. * quantization_error / scale),
                Some(f64::from(params.tolerance)),
            ));
        }
        max_quantization_error = max_quantization_error.max(quantization_error);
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
    let final_data_error = data_error(&points);
    let final_fidelity = fidelity(&points);
    let objective =
        final_data_error + regularization * final_fidelity + bending_weight * bending(&points);
    if !objective.is_finite()
        || !projected_residual.is_finite()
        || projected_residual > f64::from(params.tolerance)
    {
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::NonConvergence,
            "solver.tolerance",
            "subdivision surface represented projected residual did not converge",
            Some(projected_residual),
            Some(f64::from(params.tolerance)),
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
                    "subdivision surface represented triangle reverses",
                ));
            }
            let local = triangle_feature(represented);
            if !local.is_finite() || local <= scale * 1e-10 {
                return Err(unsupported(
                    "subdivision surface represented feature collapses",
                ));
            }
            for i in indices {
                let bound = feature[i].min(local);
                conditioned(source.vertices[&ids[i]].map(f64::from), bound)?;
                conditioned(mesh.vertices[&ids[i]].map(f64::from), bound)?;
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
    let actual = evaluate_samples(
        &mesh,
        &handles.iter().map(|h| h.sample.clone()).collect::<Vec<_>>(),
    )?;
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
        ("moved".into(), moved.clone()),
    ]);
    let errors = actual
        .iter()
        .zip(handles)
        .enumerate()
        .map(|(i, (p, h))| error_length(difference(*p, h.target.map(f64::from)), i))
        .collect::<Vec<_>>();
    let target_max_error = errors.iter().copied().fold(0., f64::max);
    let initial_squared_error = baseline
        .iter()
        .zip(handles)
        .enumerate()
        .map(|(i, (p, h))| error_squared(difference(*p, h.target.map(f64::from)), i))
        .sum::<f64>();
    let final_squared_error = errors.iter().map(|e| e * e).sum::<f64>();
    // A represented no-op is accepted only when every original target already meets its bound.
    if bending_weight == 0.
        && final_squared_error.partial_cmp(&initial_squared_error) != Some(std::cmp::Ordering::Less)
        && !(moved.is_empty() && errors.iter().all(|e| *e <= f64::from(params.max_error)))
    {
        return Err(unsupported(
            "represented subdivision target error did not improve",
        ));
    }
    let target_rms_error = (errors.iter().map(|e| e * e).sum::<f64>() / errors.len() as f64).sqrt();
    let represented_objective =
        target_rms_error.powi(2) / (scale * scale) + regularization * final_fidelity;
    let represented_objective = if bending_weight > 0. {
        represented_objective + bending_weight * bending(&points)
    } else {
        represented_objective
    };
    if !represented_objective.is_finite()
        || objective > initial_objective
        || represented_objective > initial_objective
    {
        return Err(unsupported("represented sampled objective did not improve"));
    }
    if target_max_error > f64::from(params.max_error) {
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::BoundExceeded,
            "solver.max_error",
            "subdivision surface target error exceeds max_error",
            Some(target_max_error),
            Some(f64::from(params.max_error)),
        ));
    }
    Ok((
        plan,
        Report {
            subdivision_levels: 1,
            handles: handles.len(),
            normalization_edge_length: scale,
            initial_objective,
            objective: represented_objective,
            max_displacement: maximum,
            max_quantization_error,
            normalized_quantization_error: max_quantization_error / scale,
            iterations,
            projected_residual,
            converged: true,
            target_rms_error,
            target_max_error,
        },
    ))
}
type Weights = BTreeMap<VertexId, f64>;
fn add_weights(out: &mut Weights, input: &Weights, w: f64) {
    for (&v, &a) in input {
        *out.entry(v).or_default() += a * w;
    }
}
fn face_weights(source: &PolyMesh, f: FaceId) -> Result<Weights, ModelError> {
    let q = &source.faces[&f];
    if !q.hole_starts.is_empty() {
        return Err(unsupported("sample neighborhood cannot contain holes"));
    }
    Ok(q.vertices
        .iter()
        .map(|&v| (v, 1. / q.vertices.len() as f64))
        .collect())
}
fn edge_weights(source: &PolyMesh, pair: [VertexId; 2]) -> Result<Weights, ModelError> {
    let pair = key(pair);
    let edge = source
        .edges
        .values()
        .find(|e| key(e.vertices) == pair)
        .ok_or_else(|| invalid("missing sample edge"))?;
    if edge.crease != 0. {
        return Err(unsupported("sample fans require zero crease weights"));
    }
    let adjacent = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.boundary_corner_pairs().is_ok_and(|p| {
                p.iter()
                    .any(|&(a, b)| key([f.vertices[a], f.vertices[b]]) == pair)
            })
        })
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    if adjacent.len() == 1 {
        return Ok(pair.into_iter().map(|v| (v, 0.5)).collect());
    }
    if adjacent.len() != 2 {
        return Err(unsupported("sample edges must be manifold"));
    }
    let mut w = pair.into_iter().map(|v| (v, 0.25)).collect();
    for f in adjacent {
        add_weights(&mut w, &face_weights(source, f)?, 0.25);
    }
    Ok(w)
}
fn vertex_weights(source: &PolyMesh, v: VertexId) -> Result<Weights, ModelError> {
    let edges = source
        .edges
        .values()
        .filter(|e| e.vertices.contains(&v))
        .collect::<Vec<_>>();
    let incident = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.contains(&v))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    let mut boundary = vec![];
    for e in &edges {
        edge_weights(source, e.vertices)?;
        let n = incident
            .iter()
            .filter(|&&id| {
                source.faces[&id].boundary_corner_pairs().is_ok_and(|p| {
                    p.iter().any(|&(a, b)| {
                        key([source.faces[&id].vertices[a], source.faces[&id].vertices[b]])
                            == key(e.vertices)
                    })
                })
            })
            .count();
        if n == 1 {
            boundary.push(if e.vertices[0] == v {
                e.vertices[1]
            } else {
                e.vertices[0]
            });
        }
    }
    if boundary.len() == 2 {
        return Ok(Weights::from([
            (v, 0.75),
            (boundary[0], 0.125),
            (boundary[1], 0.125),
        ]));
    }
    if !boundary.is_empty() || edges.len() != incident.len() || !(3..=16).contains(&edges.len()) {
        return Err(unsupported(
            "sample requires complete manifold valence 3..16 fan",
        ));
    }
    let n = edges.len() as f64;
    let mut w = Weights::from([(v, (n - 3.) / n)]);
    for f in incident {
        add_weights(&mut w, &face_weights(source, f)?, 1. / (n * n));
    }
    for e in edges {
        for &u in &e.vertices {
            *w.entry(u).or_default() += 1. / (n * n);
        }
    }
    Ok(w)
}
fn sample_masks(source: &PolyMesh, s: &Sample) -> Result<Vec<(Weights, f64)>, ModelError> {
    let f = source
        .faces
        .get(&s.face)
        .ok_or_else(|| invalid("missing sample face"))?;
    if f.vertices.len() != 4
        || !f.hole_starts.is_empty()
        || f.quad_diagonal.is_none()
        || s.corner >= 4
        || s.triangle >= 2
        || s.barycentric
            .iter()
            .any(|&x| !x.is_finite() || !(0. ..=1.).contains(&x))
        || (s.barycentric.iter().map(|&x| f64::from(x)).sum::<f64>() - 1.).abs() > 1e-6
    {
        return Err(invalid(
            "invalid subdivision sample quad address or barycentric weights",
        ));
    }
    let c = s.corner as usize;
    let v = f.vertices[c];
    let masks = [
        vertex_weights(source, v)?,
        edge_weights(source, [v, f.vertices[(c + 1) % 4]])?,
        face_weights(source, s.face)?,
        edge_weights(source, [f.vertices[(c + 3) % 4], v])?,
    ];
    let tri = if s.triangle == 0 {
        [0, 1, 2]
    } else {
        [0, 2, 3]
    };
    Ok(tri
        .into_iter()
        .zip(s.barycentric)
        .map(|(i, w)| {
            (
                masks[i].clone(),
                f64::from(w) / s.barycentric.iter().map(|&x| f64::from(x)).sum::<f64>(),
            )
        })
        .collect())
}
/// Evaluate explicit one-pass child triangles, rounding each refined point once to f32.
pub fn evaluate_samples(
    source: &PolyMesh,
    samples: &[Sample],
) -> Result<Vec<[f64; 3]>, ModelError> {
    // This bounded-source check includes full structural and geometric validation.
    boundary_extrude::source_budget(source)?;
    if samples.is_empty() || samples.len() > 256 {
        return Err(invalid("requires 1..256 subdivision samples"));
    }
    let tolerance = source
        .edges
        .values()
        .map(|e| {
            norm(difference(
                source.vertices[&e.vertices[0]].map(f64::from),
                source.vertices[&e.vertices[1]].map(f64::from),
            ))
        })
        .fold(f64::INFINITY, f64::min)
        * 1e-5;
    samples
        .iter()
        .map(|s| {
            let masks = sample_masks(source, s)?;
            let mut p = [0.; 3];
            for (m, w) in masks {
                if m.len() > 64 {
                    return Err(unsupported("sample stencil exceeds 64 vertices"));
                }
                let base = source.vertices[m.keys().next().unwrap()];
                for k in 0..3 {
                    let v = f64::from(base[k])
                        + m.iter()
                            .map(|(id, a)| {
                                a * (f64::from(source.vertices[id][k]) - f64::from(base[k]))
                            })
                            .sum::<f64>();
                    if !v.is_finite()
                        || (v - f64::from(v as f32)).abs() > tolerance
                        || m.keys()
                            .any(|id| f64::from(source.vertices[id][k]).abs() > tolerance * 1e13)
                    {
                        return Err(unsupported(
                            "subdivision sample exceeds ordinary subdivision precision audit",
                        ));
                    }
                    p[k] += w * f64::from(v as f32);
                }
            }
            if p.iter().any(|v| !v.is_finite()) {
                return Err(unsupported("nonfinite sample"));
            }
            Ok(p)
        })
        .collect()
}

// Exact strictly convex three-dimensional block minimizer on a displacement ball.
fn bounded_quadratic(
    a: [[f64; 3]; 3],
    b: Point,
    rest: Point,
    radius: f64,
) -> Result<Point, ModelError> {
    let rhs: Point = std::array::from_fn(|k| b[k] - (0..3).map(|j| a[k][j] * rest[j]).sum::<f64>());
    let solve = |lambda: f64| -> Result<Point, ModelError> {
        let mut m = [[0.; 4]; 3];
        for k in 0..3 {
            for j in 0..3 {
                m[k][j] = a[k][j] + if k == j { lambda } else { 0. };
            }
            m[k][3] = rhs[k];
        }
        let diagonal_scale = (0..3).map(|k| m[k][k]).fold(0., f64::max);
        for k in 0..3 {
            let d = m[k][k];
            // Below this relative pivot floor the regularized free-depth
            // direction cannot be resolved reliably by f64 elimination.
            if !d.is_finite() || d <= diagonal_scale * 1e-14 {
                return Err(unsupported("ill-conditioned projected handle solve"));
            }
            for value in m[k].iter_mut().skip(k) {
                *value /= d;
            }
            let pivot = m[k];
            for (i, row) in m.iter_mut().enumerate() {
                if i != k {
                    let w = row[k];
                    for (j, value) in row.iter_mut().enumerate().skip(k) {
                        *value -= w * pivot[j];
                    }
                }
            }
        }
        Ok(std::array::from_fn(|k| m[k][3]))
    };
    let mut delta = solve(0.)?;
    if norm(delta) > radius {
        let mut lo = 0.;
        let mut hi = 1.;
        while norm(solve(hi)?) > radius {
            hi *= 2.;
            if !hi.is_finite() {
                return Err(unsupported("projected displacement solve overflow"));
            }
        }
        for _ in 0..80 {
            let mid = (lo + hi) * 0.5;
            if norm(solve(mid)?) > radius {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        delta = solve(hi)?;
    }
    Ok(std::array::from_fn(|k| rest[k] + delta[k]))
}
/// Frozen geometric frame of the addressed represented refined triangle.
pub fn evaluate_sample_frames(
    source: &PolyMesh,
    samples: &[Sample],
) -> Result<Vec<SampleFrame>, ModelError> {
    let points = evaluate_samples(source, samples)?;
    samples
        .iter()
        .zip(points)
        .map(|(sample, point)| {
            let mut corners = Vec::new();
            for k in 0..3 {
                let mut s = sample.clone();
                s.barycentric = [0.; 3];
                s.barycentric[k] = 1.;
                corners.push(s);
            }
            let tri = evaluate_samples(source, &corners)?;
            let feature = triangle_feature([tri[0], tri[1], tri[2]]);
            let longest = (0..3)
                .map(|i| norm(difference(tri[i], tri[(i + 1) % 3])))
                .fold(0., f64::max);
            if !feature.is_finite() || feature <= 0. || longest > feature * 1e8 {
                return Err(unsupported("degenerate refined sample triangle feature"));
            }
            for &p in &tri {
                conditioned(p, feature)?;
            }
            let n = normal([tri[0], tri[1], tri[2]]);
            let length = norm(n);
            if !length.is_finite() || length <= 0. {
                return Err(unsupported("degenerate refined sample triangle"));
            }
            let edge = difference(tri[1], tri[0]);
            let edge_length = norm(edge);
            Ok(SampleFrame {
                point,
                triangle: [tri[0], tri[1], tri[2]],
                normal: n.map(|v| v / length),
                tangent: edge.map(|v| v / edge_length),
            })
        })
        .collect()
}

/// Internal coupled projected solve; bending is the mean squared finite
/// Catmull–Clark vertex/edge umbrella residual, normalized by shortest edge squared.
pub(crate) fn solve_coupled(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    handles: &[ProjectedHandle],
    params: &Params,
    bending_weight: f64,
) -> Result<(OperationPlan, Report), ModelError> {
    let ordinary = handles
        .iter()
        .map(|h| Handle {
            sample: h.sample.clone(),
            target: h.target,
        })
        .collect::<Vec<_>>();
    let axes = handles.iter().map(|h| h.axes.clone()).collect::<Vec<_>>();
    solve_handles(
        source,
        faces,
        pins,
        &ordinary,
        params,
        SolveOptions {
            measurement: Some(&axes),
            bending_weight,
            allow_duplicates: true,
        },
    )
}

fn accumulate(out: &mut Mask, mask: &Mask, weight: f64) {
    for (&i, &v) in mask {
        *out.entry(i).or_default() += weight * v;
    }
}
pub(crate) fn finite_bending_rows(
    polygons: &[Vec<VertexId>],
    lookup: &BTreeMap<VertexId, usize>,
    interior: &BTreeSet<VertexId>,
) -> Result<Vec<Mask>, ModelError> {
    let (_, internal_edges) = quad_junction::disk(polygons, None)?;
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
        edge_masks.insert(*pair, mask);
    }
    let mut vertex_masks = BTreeMap::new();
    for &v in interior {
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
        vertex_masks.insert(v, mask);
    }
    let mut rows = vec![];
    for &v in interior {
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

    for pair in internal_edges
        .iter()
        .filter(|e| e.iter().all(|v| interior.contains(v)))
    {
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
    Ok(rows)
}

/// Read-only finite Catmull–Clark umbrella bending, using the constrained-fair
/// objective's exact rows. Supply the same original minimum edge length for both
/// sides of a comparison. This is not curvature of an analytic limit surface.
pub fn measure_finite_bending(
    source: &PolyMesh,
    faces: &[FaceId],
    normalization_edge_length: f64,
) -> Result<f64, ModelError> {
    if !normalization_edge_length.is_finite() || normalization_edge_length <= 0. {
        return Err(invalid(
            "bending normalization edge length must be positive finite",
        ));
    }
    boundary_extrude::source_budget(source)?;
    validate(source)?;
    if !(4..=64).contains(&faces.len())
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
    {
        return Err(invalid("finite bending requires 4..64 distinct quads"));
    }
    let polygons = faces
        .iter()
        .map(|id| {
            let f = source
                .faces
                .get(id)
                .ok_or_else(|| invalid("missing finite bending face"))?;
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() || f.quad_diagonal.is_none() {
                return Err(unsupported(
                    "finite bending requires explicit-diagonal quads without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let (boundary, _) = quad_junction::disk(&polygons, None)?;
    let ids = polygons
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    if ids.len() > 81 {
        return Err(unsupported(
            "finite bending supports at most 81 patch vertices",
        ));
    }
    let lookup = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect::<BTreeMap<_, _>>();
    let interior = ids
        .iter()
        .copied()
        .filter(|v| !boundary.contains(v))
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !faces.contains(id) && f.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "finite bending requires complete interior vertex fans",
        ));
    }
    if source
        .edges
        .values()
        .any(|e| e.crease != 0. && e.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "finite bending sampled fans require zero crease weights",
        ));
    }
    let rows = finite_bending_rows(&polygons, &lookup, &interior)?;
    if rows.is_empty() {
        return Err(unsupported("finite bending needs interior samples"));
    }
    let value = rows
        .iter()
        .map(|r| {
            let p: Point = std::array::from_fn(|k| {
                r.iter()
                    .map(|(&i, &w)| w * f64::from(source.vertices[&ids[i]][k]))
                    .sum()
            });
            dot(p, p)
        })
        .sum::<f64>()
        / rows.len() as f64
        / normalization_edge_length.powi(2);
    if !value.is_finite() {
        return Err(unsupported("nonfinite normalized finite bending"));
    }
    Ok(value)
}
