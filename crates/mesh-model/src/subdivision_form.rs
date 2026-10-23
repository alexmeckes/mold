//! Explicit finite-triangle frames and orthographic contour correspondences.
use super::*;
use crate::subdivision_surface::{self as surface, Sample};
type Point = [f64; 3];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub sample: Sample,
    pub normal: Point,
    pub tangent: Option<Point>,
    pub center: Option<Point>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FrameFitParams {
    pub frames: Vec<Frame>,
    pub max_angle_radians: f64,
    pub solver: surface::Params,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FrameFitReport {
    pub solver: surface::Report,
    pub normal_max_angle_radians: f64,
    pub tangent_max_angle_radians: f64,
    pub center_max_error: f64,
    pub corner_target_max_error: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OrthographicView {
    pub origin: Point,
    pub right: Point,
    pub up: Point,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewCorrespondence {
    pub sample: Sample,
    pub at: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewContourFitParams {
    pub view: OrthographicView,
    pub points: Vec<[f64; 2]>,
    pub closed: bool,
    pub samples: Vec<ViewCorrespondence>,
    pub max_depth_displacement: f64,
    pub solver: surface::Params,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ViewContourFitReport {
    /// Target errors and objective in this report measure only the two view axes.
    pub solver: surface::Report,
    pub projected_target_max_error: f64,
    pub projected_target_rms_error: f64,
    /// Maximum over all cage vertices and the addressed represented samples.
    pub max_depth_displacement: f64,
    /// RMS over the addressed represented samples.
    pub rms_depth_displacement: f64,
}
pub(crate) fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] + b[k])
}
fn mul(a: Point, b: f64) -> Point {
    a.map(|x| x * b)
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub(crate) fn length(a: Point) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: Point) -> Result<Point, ModelError> {
    let scale = a.iter().map(|v| v.abs()).fold(0., f64::max);
    if a.iter().any(|v| !v.is_finite()) || scale == 0. {
        return Err(invalid(
            "form control requires a finite nonzero frame direction",
        ));
    }
    let scaled = a.map(|v| v / scale);
    Ok(mul(scaled, 1. / length(scaled)))
}
pub(crate) fn angle(a: Point, b: Point) -> f64 {
    length(cross(a, b)).atan2(dot(a, b))
}
fn corners(sample: &Sample) -> [Sample; 3] {
    std::array::from_fn(|k| {
        let mut s = sample.clone();
        s.barycentric = [0.; 3];
        s.barycentric[k] = 1.;
        s
    })
}
pub(crate) fn triangle(source: &PolyMesh, sample: &Sample) -> Result<[Point; 3], ModelError> {
    // Validate the original center address as well as its corner addresses.
    surface::evaluate_samples(source, std::slice::from_ref(sample))?;
    let p = surface::evaluate_samples(source, &corners(sample))?;
    Ok([p[0], p[1], p[2]])
}
pub(crate) fn tri_frame(p: [Point; 3]) -> Result<(Point, Point), ModelError> {
    let a = sub(p[1], p[0]);
    let b = sub(p[2], p[0]);
    let n = cross(a, b);
    let longest = length(a).max(length(b)).max(length(sub(p[2], p[1])));
    if !longest.is_finite() || longest <= 0. || length(n) <= longest * longest * 1e-10 {
        return Err(unsupported(
            "form control rejects near-degenerate refined triangles",
        ));
    }
    Ok((unit(n)?, unit(a)?))
}
// Canonical refined-point identity: source vertex, source edge or source face.
fn corner_key(mesh: &PolyMesh, s: &Sample, k: usize) -> (u8, u64, u64) {
    let q = &mesh.faces[&s.face];
    let c = s.corner as usize;
    let i = if s.triangle == 0 {
        [0, 1, 2][k]
    } else {
        [0, 2, 3][k]
    };
    match i {
        0 => (0, q.vertices[c].0, 0),
        2 => (2, s.face.0, 0),
        _ => {
            let v = if i == 1 {
                q.vertices[(c + 1) % 4]
            } else {
                q.vertices[(c + 3) % 4]
            };
            let a = q.vertices[c].0;
            let b = v.0;
            (1, a.min(b), a.max(b))
        }
    }
}
pub fn build_frame_fit(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &FrameFitParams,
) -> Result<OperationPlan, ModelError> {
    build_frame_fit_with_report(source, faces, pins, params).map(|(p, _)| p)
}
pub fn build_frame_fit_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &FrameFitParams,
) -> Result<(OperationPlan, FrameFitReport), ModelError> {
    let (handles, targets) = prepare_frames(source, faces, params)?;
    let (plan, solver) =
        surface::build_handles_with_report(source, faces, pins, &handles, &params.solver)?;
    let candidate = evaluate_reference(&plan)?;
    let mut normal_max_angle_radians = 0f64;
    let mut tangent_max_angle_radians = 0f64;
    let mut center_max_error = 0f64;
    let mut corner_target_max_error = 0f64;
    for (frame, (n, t, c, corner_targets)) in params.frames.iter().zip(targets) {
        let actual_triangle = triangle(&candidate, &frame.sample)?;
        let (actual_n, actual_t) = tri_frame(actual_triangle)?;
        for (actual, target) in actual_triangle.into_iter().zip(corner_targets) {
            corner_target_max_error = corner_target_max_error.max(length(sub(actual, target)));
        }
        normal_max_angle_radians = normal_max_angle_radians.max(angle(actual_n, n));
        if frame.tangent.is_some() {
            tangent_max_angle_radians = tangent_max_angle_radians.max(angle(actual_t, t));
        }
        let actual = surface::evaluate_samples(&candidate, std::slice::from_ref(&frame.sample))?[0];
        center_max_error = center_max_error.max(length(sub(actual, c)));
    }
    if normal_max_angle_radians > params.max_angle_radians
        || tangent_max_angle_radians > params.max_angle_radians
    {
        return Err(unsupported(
            "represented subdivision frame angular error exceeds max_angle_radians",
        ));
    }
    if center_max_error > f64::from(params.solver.max_error)
        || corner_target_max_error > f64::from(params.solver.max_error)
    {
        return Err(unsupported(
            "represented subdivision frame position error exceeds max_error",
        ));
    }
    Ok((
        plan,
        FrameFitReport {
            solver,
            normal_max_angle_radians,
            tangent_max_angle_radians,
            center_max_error,
            corner_target_max_error,
        },
    ))
}
pub fn build_view_contour_fit(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &ViewContourFitParams,
) -> Result<OperationPlan, ModelError> {
    build_view_contour_fit_with_report(source, faces, pins, params).map(|(p, _)| p)
}
pub fn build_view_contour_fit_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &ViewContourFitParams,
) -> Result<(OperationPlan, ViewContourFitReport), ModelError> {
    let PreparedView {
        handles,
        targets,
        initial,
        depth,
        samples,
    } = prepare_view(source, params)?;
    let view = &params.view;
    let (plan, solver) = surface::build_projected_handles_with_report(
        source,
        faces,
        pins,
        &handles,
        &params.solver,
    )?;
    let candidate = evaluate_reference(&plan)?;
    let actual = surface::evaluate_samples(&candidate, &samples)?;
    let errors = actual
        .iter()
        .zip(&targets)
        .map(|(p, t)| {
            let d = sub(*p, view.origin);
            (dot(d, view.right) - t[0]).hypot(dot(d, view.up) - t[1])
        })
        .collect::<Vec<_>>();
    let projected_target_max_error = errors.iter().copied().fold(0., f64::max);
    let projected_target_rms_error =
        (errors.iter().map(|e| e * e).sum::<f64>() / errors.len() as f64).sqrt();
    let depths = actual
        .iter()
        .zip(&initial)
        .map(|(a, b)| dot(sub(*a, *b), depth).abs())
        .collect::<Vec<_>>();
    let cage_max = source
        .vertices
        .iter()
        .map(|(id, p)| {
            dot(
                sub(candidate.vertices[id].map(f64::from), p.map(f64::from)),
                depth,
            )
            .abs()
        })
        .fold(0., f64::max);
    let max_depth_displacement = depths.iter().copied().fold(cage_max, f64::max);
    let rms_depth_displacement =
        (depths.iter().map(|d| d * d).sum::<f64>() / depths.len() as f64).sqrt();
    if projected_target_max_error > f64::from(params.solver.max_error) {
        return Err(unsupported(
            "represented authored view correspondence exceeds max_error",
        ));
    }
    if max_depth_displacement > params.max_depth_displacement {
        return Err(unsupported(
            "represented view depth displacement exceeds max_depth_displacement",
        ));
    }
    Ok((
        plan,
        ViewContourFitReport {
            solver,
            projected_target_max_error,
            projected_target_rms_error,
            max_depth_displacement,
            rms_depth_displacement,
        },
    ))
}

pub(crate) type FrameTargets = Vec<(Point, Point, Point, [Point; 3])>;
pub(crate) fn prepare_frames(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &FrameFitParams,
) -> Result<(Vec<surface::Handle>, FrameTargets), ModelError> {
    if params.frames.is_empty()
        || params.frames.len() > 64
        || !params.max_angle_radians.is_finite()
        || params.max_angle_radians <= 0.
        || params.max_angle_radians > std::f64::consts::PI
    {
        return Err(invalid(
            "frame fit requires 1..64 frames and max_angle_radians in (0,pi]",
        ));
    }
    let mut constraints = BTreeMap::<(u8, u64, u64), (Sample, Point)>::new();
    let mut targets = Vec::new();
    for frame in &params.frames {
        if !faces.contains(&frame.sample.face) {
            return Err(invalid("frame sample must address a selected face"));
        }
        let p = triangle(source, &frame.sample)?;
        let (n, t) = tri_frame(p)?;
        let center = surface::evaluate_samples(source, std::slice::from_ref(&frame.sample))?[0];
        let desired_center = frame.center.unwrap_or(center);
        if desired_center.iter().any(|x| !x.is_finite()) {
            return Err(invalid("frame center must be finite"));
        }
        let desired_normal = unit(frame.normal)?;
        let desired_tangent = if let Some(tangent) = frame.tangent {
            let input = unit(tangent)?;
            if dot(input, desired_normal).abs() > 1e-10 {
                return Err(invalid(
                    "frame tangent must be orthogonal to the desired normal within 1e-10",
                ));
            }
            let projected = sub(input, mul(desired_normal, dot(input, desired_normal)));
            if length(projected) <= 1e-10 {
                return Err(invalid("frame tangent is parallel to the desired normal"));
            }
            unit(projected)?
        } else {
            let cosine = dot(n, desired_normal).clamp(-1., 1.);
            if cosine <= -1. + 1e-10 {
                return Err(invalid(
                    "opposite normals require an explicit oriented tangent",
                ));
            }
            let axis = cross(n, desired_normal);
            // Shortest-arc rotation, stable also for coincident normals.
            add(
                add(t, cross(axis, t)),
                mul(cross(axis, cross(axis, t)), 1. / (1. + cosine)),
            )
        };
        let old_b = cross(n, t);
        let new_b = cross(desired_normal, desired_tangent);
        let target = p.map(|v| {
            let d = sub(v, center);
            add(
                desired_center,
                add(
                    add(mul(desired_tangent, dot(d, t)), mul(new_b, dot(d, old_b))),
                    mul(desired_normal, dot(d, n)),
                ),
            )
        });
        for (k, s) in corners(&frame.sample).into_iter().enumerate() {
            let key = corner_key(source, &frame.sample, k);
            if let Some((_, previous)) = constraints.get(&key) {
                let scale = length(sub(p[1], p[0])).max(length(sub(p[2], p[0])));
                if length(sub(*previous, target[k])) > scale * 1e-10 {
                    return Err(invalid("frame targets disagree on a shared refined corner"));
                }
            } else {
                constraints.insert(key, (s, target[k]));
            }
        }
        let audit_tangent = frame
            .tangent
            .map(unit)
            .transpose()?
            .unwrap_or(desired_tangent);
        targets.push((desired_normal, audit_tangent, desired_center, target));
    }
    let handles = constraints
        .values()
        .map(|(sample, target)| surface::Handle {
            sample: sample.clone(),
            target: target.map(|v| v as f32),
        })
        .collect::<Vec<_>>();
    Ok((handles, targets))
}

pub(crate) struct PreparedView {
    pub handles: Vec<surface::ProjectedHandle>,
    pub targets: Vec<[f64; 2]>,
    pub initial: Vec<Point>,
    pub depth: Point,
    pub samples: Vec<Sample>,
}
pub(crate) fn prepare_view(
    source: &PolyMesh,
    params: &ViewContourFitParams,
) -> Result<PreparedView, ModelError> {
    let view = &params.view;
    if view
        .origin
        .iter()
        .chain(&view.right)
        .chain(&view.up)
        .any(|x| !x.is_finite())
        || (length(view.right) - 1.).abs() > 1e-10
        || (length(view.up) - 1.).abs() > 1e-10
        || dot(view.right, view.up).abs() > 1e-10
    {
        return Err(invalid(
            "orthographic view requires finite origin and orthonormal right/up axes within 1e-10",
        ));
    }
    if params.samples.is_empty()
        || params.samples.len() > 256
        || params.points.len() < if params.closed { 3 } else { 2 }
        || params.points.len() > 1024
        || params.points.iter().flatten().any(|x| !x.is_finite())
        || !params.max_depth_displacement.is_finite()
        || params.max_depth_displacement < 0.
        || params.max_depth_displacement > 1e6
    {
        return Err(invalid(
            "view contour requires bounded finite polyline, 1..256 correspondences and max_depth_displacement in [0,1e6]",
        ));
    }
    let segments = params.points.len() - usize::from(!params.closed);
    let mut lengths = Vec::new();
    let mut total = 0.;
    for i in 0..segments {
        let a = params.points[i];
        let b = params.points[(i + 1) % params.points.len()];
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        if !d.is_finite() || d <= 0. {
            return Err(invalid("view contour contains a degenerate segment"));
        }
        lengths.push(d);
        total += d;
    }
    if !total.is_finite() {
        return Err(invalid("view contour arclength is nonfinite"));
    }
    let samples = params
        .samples
        .iter()
        .map(|s| s.sample.clone())
        .collect::<Vec<_>>();
    let initial = surface::evaluate_samples(source, &samples)?;
    // Bound operands before subtracting a distant view origin or lifting targets.
    // A final subtraction audit alone cannot recover cancellation already incurred.
    let feature = source
        .edges
        .values()
        .map(|edge| {
            length(sub(
                source.vertices[&edge.vertices[0]].map(f64::from),
                source.vertices[&edge.vertices[1]].map(f64::from),
            ))
        })
        .fold(f64::INFINITY, f64::min);
    if !feature.is_finite()
        || feature <= 0.
        || view.origin.iter().any(|v| v.abs() > feature * 1e8)
        || params
            .points
            .iter()
            .flatten()
            .any(|v| v.abs() > feature * 1e8)
    {
        return Err(unsupported(
            "orthographic authored coordinates exceed source feature conditioning",
        ));
    }
    let depth = unit(cross(view.right, view.up))?;
    let mut targets = Vec::<[f64; 2]>::new();
    let mut handles = Vec::new();
    for (i, entry) in params.samples.iter().enumerate() {
        if !entry.at.is_finite()
            || entry.at < 0.
            || entry.at > 1.
            || (params.closed && entry.at == 1.)
            || (i > 0 && entry.at <= params.samples[i - 1].at)
            || samples[..i].contains(&entry.sample)
        {
            return Err(invalid(
                "view correspondences require distinct samples and strictly increasing arclengths in domain",
            ));
        }
        let mut distance = entry.at * total;
        let mut segment = 0;
        while segment + 1 < segments && distance > lengths[segment] {
            distance -= lengths[segment];
            segment += 1;
        }
        let f = (distance / lengths[segment]).clamp(0., 1.);
        let a = params.points[segment];
        let b = params.points[(segment + 1) % params.points.len()];
        let target = std::array::from_fn(|k| a[k] + f * (b[k] - a[k]));
        targets.push(target);
        let world = add(
            view.origin,
            add(
                add(mul(view.right, target[0]), mul(view.up, target[1])),
                mul(depth, dot(sub(initial[i], view.origin), depth)),
            ),
        );
        handles.push(surface::ProjectedHandle {
            sample: entry.sample.clone(),
            target: world.map(|x| x as f32),
            axes: vec![view.right, view.up],
        });
    }
    Ok(PreparedView {
        handles,
        targets,
        initial,
        depth,
        samples,
    })
}
