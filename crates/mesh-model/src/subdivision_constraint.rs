//! Coupled finite-subdivision fitting and tolerance-constrained finite bending fairing.
//! All authored targets participate in one solve. Acceptance independently audits
//! the final represented candidate against original f64 targets and explicit bounds.
use super::*;
use crate::{subdivision_form as form, subdivision_surface as surface};
use form::{angle, length, sub};
type Point = [f64; 3];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub sample: surface::Sample,
    pub target: Point,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewConstraint {
    pub view: form::OrthographicView,
    pub points: Vec<[f64; 2]>,
    pub closed: bool,
    pub samples: Vec<form::ViewCorrespondence>,
    pub max_depth_displacement: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct JointFitParams {
    pub positions: Vec<Position>,
    pub frames: Vec<form::Frame>,
    pub views: Vec<ViewConstraint>,
    pub max_angle_radians: f64,
    pub solver: surface::Params,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct JointFitReport {
    pub solver: surface::Report,
    pub position_max_error: f64,
    pub normal_max_angle_radians: f64,
    pub tangent_max_angle_radians: f64,
    pub center_max_error: f64,
    pub corner_target_max_error: f64,
    /// Each view carries independently measured errors; its solver field is the shared
    /// aggregate coupled solve report, not a separately solved per-view objective.
    pub views: Vec<form::ViewContourFitReport>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FairParams {
    pub constraints: JointFitParams,
    pub bending_weight: f64,
    pub min_bending_reduction: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FairReport {
    pub fit: JointFitReport,
    pub initial_bending: f64,
    pub bending: f64,
}
pub fn build_joint_fit(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &JointFitParams,
) -> Result<OperationPlan, ModelError> {
    build_joint_fit_with_report(source, faces, pins, params).map(|x| x.0)
}
pub fn build_joint_fit_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &JointFitParams,
) -> Result<(OperationPlan, JointFitReport), ModelError> {
    solve(source, faces, pins, params, 0.)
}
pub fn build_constrained_fair(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &FairParams,
) -> Result<OperationPlan, ModelError> {
    build_constrained_fair_with_report(source, faces, pins, params).map(|x| x.0)
}
/// Bending is the mean squared finite Catmull–Clark vertex/edge umbrella
/// residual used by subdivision_patch_fair, divided by the original minimum edge squared.
pub fn build_constrained_fair_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &FairParams,
) -> Result<(OperationPlan, FairReport), ModelError> {
    if !params.bending_weight.is_finite()
        || params.bending_weight <= 0.
        || params.bending_weight > 1e6
        || !params.min_bending_reduction.is_finite()
        || params.min_bending_reduction < 0.
    {
        return Err(invalid(
            "fairing requires bending_weight in (0,1e6] and finite nonnegative min_bending_reduction",
        ));
    }
    let (plan, fit) = solve(
        source,
        faces,
        pins,
        &params.constraints,
        params.bending_weight,
    )?;
    let candidate = evaluate_reference(&plan)?;
    let polygons = faces
        .iter()
        .map(|f| source.faces[f].vertices.clone())
        .collect::<Vec<_>>();
    let (boundary, _) = quad_junction::disk(&polygons, None)?;
    let ids = polygons
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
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
    let rows = surface::finite_bending_rows(&polygons, &lookup, &interior)?;
    let measure = |mesh: &PolyMesh| {
        rows.iter()
            .map(|r| {
                let p: Point = std::array::from_fn(|k| {
                    r.iter()
                        .map(|(&i, &w)| w * f64::from(mesh.vertices[&ids[i]][k]))
                        .sum()
                });
                dot(p, p)
            })
            .sum::<f64>()
            / rows.len() as f64
            / fit.solver.normalization_edge_length.powi(2)
    };
    let initial_bending = measure(source);
    let bending = measure(&candidate);
    if !bending.is_finite()
        || bending >= initial_bending
        || initial_bending - bending < params.min_bending_reduction
    {
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::ObjectiveNotImproved,
            "min_bending_reduction",
            "constrained fairing did not achieve requested finite bending reduction",
            Some(initial_bending - bending),
            None,
        ));
    }
    Ok((
        plan,
        FairReport {
            fit,
            initial_bending,
            bending,
        },
    ))
}
fn solve(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &JointFitParams,
    bending: f64,
) -> Result<(OperationPlan, JointFitReport), ModelError> {
    if params.positions.len() > 256
        || params.frames.len() > 64
        || params.views.len() > 8
        || !params.max_angle_radians.is_finite()
        || params.max_angle_radians <= 0.
        || params.max_angle_radians > std::f64::consts::PI
    {
        return Err(invalid(
            "joint fit requires bounded controls and max_angle_radians in (0,pi]",
        ));
    }
    let axes = vec![[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
    let mut handles = Vec::new();
    for p in &params.positions {
        if p.target
            .iter()
            .any(|v| !v.is_finite() || !(*v as f32).is_finite())
        {
            return Err(invalid(
                "joint position target must be finite and representable",
            ));
        }
        handles.push(surface::ProjectedHandle {
            sample: p.sample.clone(),
            target: p.target.map(|v| v as f32),
            axes: axes.clone(),
        });
    }
    let fp = form::FrameFitParams {
        frames: params.frames.clone(),
        max_angle_radians: params.max_angle_radians,
        solver: params.solver.clone(),
    };
    let ft = if params.frames.is_empty() {
        Vec::new()
    } else {
        let (h, t) = form::prepare_frames(source, faces, &fp)?;
        handles.extend(h.into_iter().map(|h| surface::ProjectedHandle {
            sample: h.sample,
            target: h.target,
            axes: axes.clone(),
        }));
        t
    };
    let mut views = Vec::new();
    for v in &params.views {
        let vp = form::ViewContourFitParams {
            view: v.view.clone(),
            points: v.points.clone(),
            closed: v.closed,
            samples: v.samples.clone(),
            max_depth_displacement: v.max_depth_displacement,
            solver: params.solver.clone(),
        };
        let form::PreparedView {
            handles: h,
            targets: t,
            initial: i,
            depth: d,
            samples: s,
        } = form::prepare_view(source, &vp)?;
        handles.extend(h);
        views.push((vp, t, i, d, s));
    }
    if handles.len() > 256 {
        return Err(invalid(
            "joint fit supports at most 256 total generated target rows",
        ));
    }
    let (plan, solver) =
        surface::solve_coupled(source, faces, pins, &handles, &params.solver, bending)?;
    let candidate = evaluate_reference(&plan)?;
    let mut report = JointFitReport {
        solver,
        position_max_error: 0.,
        normal_max_angle_radians: 0.,
        tangent_max_angle_radians: 0.,
        center_max_error: 0.,
        corner_target_max_error: 0.,
        views: Vec::new(),
    };
    for p in &params.positions {
        let a = surface::evaluate_samples(&candidate, std::slice::from_ref(&p.sample))?[0];
        report.position_max_error = report.position_max_error.max(length(sub(a, p.target)));
    }
    for (f, (n, t, c, targets)) in params.frames.iter().zip(ft) {
        let tri = form::triangle(&candidate, &f.sample)?;
        let (an, at) = form::tri_frame(tri)?;
        report.normal_max_angle_radians = report.normal_max_angle_radians.max(angle(an, n));
        if f.tangent.is_some() {
            report.tangent_max_angle_radians = report.tangent_max_angle_radians.max(angle(at, t));
        }
        let a = surface::evaluate_samples(&candidate, std::slice::from_ref(&f.sample))?[0];
        report.center_max_error = report.center_max_error.max(length(sub(a, c)));
        for (a, t) in tri.into_iter().zip(targets) {
            report.corner_target_max_error = report.corner_target_max_error.max(length(sub(a, t)));
        }
    }
    for (v, targets, initial, depth, samples) in views {
        let actual = surface::evaluate_samples(&candidate, &samples)?;
        let errors = actual
            .iter()
            .zip(targets)
            .map(|(p, t)| {
                let d = sub(*p, v.view.origin);
                (dot(d, v.view.right) - t[0]).hypot(dot(d, v.view.up) - t[1])
            })
            .collect::<Vec<_>>();
        let depths = actual
            .iter()
            .zip(initial)
            .map(|(a, b)| dot(sub(*a, b), depth).abs())
            .collect::<Vec<_>>();
        let cage = source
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
        let max_depth_displacement = depths.iter().copied().fold(cage, f64::max);
        let projected_target_max_error = errors.iter().copied().fold(0., f64::max);
        if max_depth_displacement > v.max_depth_displacement
            || projected_target_max_error > f64::from(params.solver.max_error)
        {
            let depth_failed = max_depth_displacement > v.max_depth_displacement;
            return Err(diagnostics::failure(
                diagnostics::DiagnosticCode::BoundExceeded,
                if depth_failed {
                    "views.max_depth_displacement"
                } else {
                    "solver.max_error"
                },
                "joint fit authored view/depth tolerance exceeded",
                Some(if depth_failed {
                    max_depth_displacement
                } else {
                    projected_target_max_error
                }),
                Some(if depth_failed {
                    v.max_depth_displacement
                } else {
                    f64::from(params.solver.max_error)
                }),
            ));
        }
        report.views.push(form::ViewContourFitReport {
            solver: report.solver.clone(),
            projected_target_max_error,
            projected_target_rms_error: (errors.iter().map(|e| e * e).sum::<f64>()
                / errors.len() as f64)
                .sqrt(),
            max_depth_displacement,
            rms_depth_displacement: (depths.iter().map(|e| e * e).sum::<f64>()
                / depths.len() as f64)
                .sqrt(),
        });
    }
    if [
        report.position_max_error,
        report.center_max_error,
        report.corner_target_max_error,
    ]
    .into_iter()
    .any(|e| e > f64::from(params.solver.max_error))
        || report.normal_max_angle_radians > params.max_angle_radians
        || report.tangent_max_angle_radians > params.max_angle_radians
    {
        let angular = report
            .normal_max_angle_radians
            .max(report.tangent_max_angle_radians);
        let position = report
            .position_max_error
            .max(report.center_max_error)
            .max(report.corner_target_max_error);
        let angular_failed = angular > params.max_angle_radians;
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::BoundExceeded,
            if angular_failed {
                "max_angle_radians"
            } else {
                "solver.max_error"
            },
            "joint fit authored landmark/frame tolerance exceeded",
            Some(if angular_failed { angular } else { position }),
            Some(if angular_failed {
                params.max_angle_radians
            } else {
                f64::from(params.solver.max_error)
            }),
        ));
    }
    Ok((plan, report))
}
