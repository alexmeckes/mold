//! Explicit paired finite contour samples with frozen midpoint and gap direction.
//! Positive gaps are static sample separations, not continuous collision clearance.
use super::*;
use crate::{subdivision_curve_brush as brush, subdivision_surface as surface};
type Point = [f64; 3];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContourPair {
    pub first: surface::Sample,
    pub second: surface::Sample,
    pub gap: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub pairs: Vec<ContourPair>,
    pub solver: surface::Params,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub solver: surface::Report,
    pub authored_target_max_error: f64,
    pub final_separations: Vec<f64>,
    pub gap_max_error: f64,
    pub transverse_max_error: f64,
    pub midpoint_max_error: f64,
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_with_report(source, faces, pins, params).map(|x| x.0)
}
pub fn build_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<(OperationPlan, Report), ModelError> {
    let first = params
        .pairs
        .iter()
        .map(|p| p.first.clone())
        .collect::<Vec<_>>();
    let second = params
        .pairs
        .iter()
        .map(|p| p.second.clone())
        .collect::<Vec<_>>();
    brush::validate_chain(source, &first)?;
    brush::validate_chain(source, &second)?;
    if params
        .pairs
        .iter()
        .any(|p| !p.gap.is_finite() || p.gap <= 0.)
    {
        return Err(invalid(
            "contour spacing requires finite strictly positive gaps",
        ));
    }
    let samples = params
        .pairs
        .iter()
        .flat_map(|p| [p.first.clone(), p.second.clone()])
        .collect::<Vec<_>>();
    for i in 0..samples.len() {
        if samples[..i].contains(&samples[i]) {
            return Err(invalid("paired contour samples must be distinct"));
        }
    }
    let original = surface::evaluate_samples(source, &samples)?;
    let scale = original
        .windows(2)
        .map(|p| norm(sub(p[1], p[0])))
        .fold(0f64, f64::max);
    if original.iter().enumerate().any(|(i, a)| {
        original[..i]
            .iter()
            .any(|b| norm(sub(*a, *b)) <= scale * 1e-10)
    }) {
        return Err(invalid(
            "paired contour samples must have distinct represented points",
        ));
    }
    let mut directions = Vec::new();
    let mut midpoints = Vec::new();
    let mut targets = Vec::new();
    for (i, pair) in params.pairs.iter().enumerate() {
        let a = original[2 * i];
        let b = original[2 * i + 1];
        let delta = sub(b, a);
        let length = norm(delta);
        if !length.is_finite() || length <= 0. {
            return Err(invalid("collapsed original gap has no oriented direction"));
        }
        let direction = delta.map(|v| v / length);
        let midpoint = std::array::from_fn(|k| (a[k] + b[k]) * 0.5);
        targets.push(std::array::from_fn(|k| {
            midpoint[k] - direction[k] * pair.gap * 0.5
        }));
        targets.push(std::array::from_fn(|k| {
            midpoint[k] + direction[k] * pair.gap * 0.5
        }));
        if directions
            .last()
            .is_some_and(|previous| dot(*previous, direction) <= 0.)
        {
            return Err(unsupported(
                "consecutive gap directions must remain consistently oriented",
            ));
        }
        directions.push(direction);
        midpoints.push(midpoint);
    }
    let (plan, solver, error) =
        brush::solve_targets(source, faces, pins, &samples, &targets, &params.solver)?;
    let actual = surface::evaluate_samples(&evaluate_reference(&plan)?, &samples)?;
    let mut report = Report {
        solver,
        authored_target_max_error: error,
        final_separations: Vec::new(),
        gap_max_error: 0.,
        transverse_max_error: 0.,
        midpoint_max_error: 0.,
    };
    for (i, pair) in params.pairs.iter().enumerate() {
        let a = actual[2 * i];
        let b = actual[2 * i + 1];
        let delta = sub(b, a);
        let along = dot(delta, directions[i]);
        let separation = norm(delta);
        let midpoint = std::array::from_fn(|k| (a[k] + b[k]) * 0.5);
        report.final_separations.push(separation);
        report.gap_max_error = report
            .gap_max_error
            .max((separation - pair.gap).abs())
            .max((along - pair.gap).abs());
        report.transverse_max_error =
            report
                .transverse_max_error
                .max(norm(std::array::from_fn(|k| {
                    delta[k] - along * directions[i][k]
                })));
        report.midpoint_max_error = report
            .midpoint_max_error
            .max(norm(sub(midpoint, midpoints[i])));
        if along <= 0. {
            return Err(unsupported(
                "represented contour spacing collapsed or reversed",
            ));
        }
    }
    let bound = f64::from(params.solver.max_error);
    if report.gap_max_error > bound
        || report.transverse_max_error > bound
        || report.midpoint_max_error > bound
    {
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::BoundExceeded,
            "solver.max_error",
            "represented spacing gap, transverse or midpoint error exceeds max_error",
            Some(
                report
                    .gap_max_error
                    .max(report.transverse_max_error)
                    .max(report.midpoint_max_error),
            ),
            Some(bound),
        ));
    }
    Ok((plan, report))
}
