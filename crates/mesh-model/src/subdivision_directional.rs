//! Directional constraints on frozen represented finite subdivision samples.
use super::*;
use crate::subdivision_surface as surface;
type Point = [f64; 3];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub handles: Vec<DirectionalHandle>,
    pub solver: surface::Params,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectionalHandle {
    pub sample: surface::Sample,
    pub motion: Motion,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Motion {
    Axis { direction: [f32; 3], distance: f32 },
    Plane { normal: [f32; 3], offset: [f32; 3] },
    Normal { distance: f32 },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub solver: surface::Report,
    pub authored_target_max_error: f64,
    pub authored_target_rms_error: f64,
    pub forbidden_motion_max_error: f64,
}
fn norm(v: Point) -> f64 {
    dot(v, v).sqrt()
}
fn unit(v: [f32; 3]) -> Result<Point, ModelError> {
    let v = v.map(f64::from);
    let n = norm(v);
    if !n.is_finite() || n <= 0. {
        return Err(invalid(
            "directional handle requires a finite nonzero direction",
        ));
    }
    Ok(v.map(|x| x / n))
}
pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_with_report(source, faces, pins, params).map(|(plan, _)| plan)
}
pub fn build_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &Params,
) -> Result<(OperationPlan, Report), ModelError> {
    let samples = params
        .handles
        .iter()
        .map(|h| h.sample.clone())
        .collect::<Vec<_>>();
    let frames = surface::evaluate_sample_frames(source, &samples)?;
    let mut targets = Vec::new();
    let mut directions = Vec::new();
    let mut plane = Vec::new();
    for (h, frame) in params.handles.iter().zip(&frames) {
        let (delta, direction, is_plane) = match h.motion {
            Motion::Axis {
                direction,
                distance,
            } => {
                let d = unit(direction)?;
                (d.map(|v| v * f64::from(distance)), d, false)
            }
            Motion::Normal { distance } => (
                frame.normal.map(|v| v * f64::from(distance)),
                frame.normal,
                false,
            ),
            Motion::Plane { normal, offset } => {
                let d = unit(normal)?;
                let offset = offset.map(f64::from);
                // Relative to authored displacement, with no max_error-dependent permission to project.
                if offset.iter().any(|x| !x.is_finite())
                    || dot(d, offset).abs() > norm(offset) * 1e-7
                {
                    return Err(invalid(
                        "plane handle offset must be tangential within relative 1e-7",
                    ));
                }
                (offset, d, true)
            }
        };
        let target: Point = std::array::from_fn(|k| frame.point[k] + delta[k]);
        if target
            .iter()
            .any(|v| !v.is_finite() || !(*v as f32).is_finite())
        {
            return Err(invalid("nonfinite directional target"));
        }
        targets.push(target);
        directions.push(direction);
        plane.push(is_plane);
    }
    let handles = samples
        .iter()
        .zip(&targets)
        .map(|(sample, t)| surface::Handle {
            sample: sample.clone(),
            target: t.map(|v| v as f32),
        })
        .collect::<Vec<_>>();
    let (plan, solver) =
        surface::build_handles_with_report(source, faces, pins, &handles, &params.solver)?;
    let mesh = evaluate_reference(&plan)?;
    let actual = surface::evaluate_samples(&mesh, &samples)?;
    let mut maximum = 0f64;
    let mut squared = 0.;
    let mut forbidden = 0f64;
    for i in 0..samples.len() {
        let error = norm(std::array::from_fn(|k| actual[i][k] - targets[i][k]));
        maximum = maximum.max(error);
        squared += error * error;
        let movement: Point = std::array::from_fn(|k| actual[i][k] - frames[i].point[k]);
        let along = dot(movement, directions[i]);
        let residual = if plane[i] {
            along.abs()
        } else {
            norm(std::array::from_fn(|k| {
                movement[k] - along * directions[i][k]
            }))
        };
        forbidden = forbidden.max(residual);
    }
    if maximum > f64::from(params.solver.max_error)
        || forbidden > f64::from(params.solver.max_error)
    {
        return Err(unsupported(
            "represented directional target or forbidden motion exceeds max_error",
        ));
    }
    Ok((
        plan,
        Report {
            solver,
            authored_target_max_error: maximum,
            authored_target_rms_error: (squared / samples.len() as f64).sqrt(),
            forbidden_motion_max_error: forbidden,
        },
    ))
}
