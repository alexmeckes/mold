//! Explicit sampled fitting on the represented one-pass subdivision surface.
use super::*;
use crate::subdivision_surface::{self as surface, Handle, Sample};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContourSample {
    pub sample: Sample,
    /// Normalized authored-polyline arclength. Closed paths exclude one.
    pub at: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ContourParams {
    pub points: Vec<[f32; 3]>,
    pub closed: bool,
    pub samples: Vec<ContourSample>,
    pub solver: surface::Params,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatchParams {
    pub reference: character_topology::ReferenceSurface,
    pub samples: Vec<Sample>,
    pub solver: surface::Params,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ContourReport {
    pub solver: surface::Report,
    pub authored_target_max_error: f64,
    pub authored_target_rms_error: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PatchReport {
    pub solver: surface::Report,
    pub initial_reference_max_error: f64,
    pub initial_reference_rms_error: f64,
    /// Distance to the original f64 nearest-reference points, before target rounding.
    pub frozen_target_max_error: f64,
    pub frozen_target_rms_error: f64,
    pub reference_max_error: f64,
    pub reference_rms_error: f64,
}
fn count(n: usize) -> Result<(), ModelError> {
    if !(1..=256).contains(&n) {
        return Err(invalid(
            "subdivision fitting requires 1..256 explicit samples",
        ));
    }
    Ok(())
}
pub fn build_contour(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &ContourParams,
) -> Result<OperationPlan, ModelError> {
    build_contour_with_report(source, faces, pins, params).map(|(p, _)| p)
}
pub fn build_contour_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &ContourParams,
) -> Result<(OperationPlan, ContourReport), ModelError> {
    count(params.samples.len())?;
    if params.points.len() < if params.closed { 3 } else { 2 }
        || params.points.len() > 1024
        || params.points.iter().flatten().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "contour requires finite bounded authored polyline points",
        ));
    }
    let segments = params.points.len() - usize::from(!params.closed);
    let mut lengths = Vec::with_capacity(segments);
    let mut total = 0.;
    for i in 0..segments {
        let a = params.points[i];
        let b = params.points[(i + 1) % params.points.len()];
        let length = (0..3)
            .map(|k| (f64::from(b[k]) - f64::from(a[k])).powi(2))
            .sum::<f64>()
            .sqrt();
        if length <= 0. || !length.is_finite() {
            return Err(invalid("contour has a degenerate segment"));
        }
        lengths.push(length);
        total += length;
    }
    let mut handles = Vec::with_capacity(params.samples.len());
    let mut authored_targets = Vec::<[f64; 3]>::with_capacity(params.samples.len());
    let mut previous = None;
    for entry in &params.samples {
        if !entry.at.is_finite()
            || entry.at < 0.
            || entry.at > 1.
            || (params.closed && entry.at == 1.)
            || previous.is_some_and(|p| entry.at <= p)
        {
            return Err(invalid(
                "contour sample arclengths must be strictly increasing in the authored domain",
            ));
        }
        if handles.iter().any(|h: &Handle| h.sample == entry.sample) {
            return Err(invalid("contour samples must be distinct"));
        }
        previous = Some(entry.at);
        let mut distance = f64::from(entry.at) * total;
        let mut segment = 0;
        while segment + 1 < segments && distance > lengths[segment] {
            distance -= lengths[segment];
            segment += 1;
        }
        let fraction = (distance / lengths[segment]).clamp(0., 1.);
        let a = params.points[segment];
        let b = params.points[(segment + 1) % params.points.len()];
        let authored = std::array::from_fn(|k| {
            f64::from(a[k]) + fraction * (f64::from(b[k]) - f64::from(a[k]))
        });
        authored_targets.push(authored);
        handles.push(Handle {
            sample: entry.sample.clone(),
            target: authored.map(|v| v as f32),
        });
    }
    let (plan, solver) =
        surface::build_handles_with_report(source, faces, pins, &handles, &params.solver)?;
    let candidate = evaluate_reference(&plan)?;
    let samples = params
        .samples
        .iter()
        .map(|s| s.sample.clone())
        .collect::<Vec<_>>();
    let final_points = surface::evaluate_samples(&candidate, &samples)?;
    let errors = final_points
        .iter()
        .zip(&authored_targets)
        .map(|(p, t)| (0..3).map(|k| (p[k] - t[k]).powi(2)).sum::<f64>().sqrt())
        .collect::<Vec<_>>();
    let authored_target_max_error = errors.iter().copied().fold(0., f64::max);
    let authored_target_rms_error =
        (errors.iter().map(|e| e * e).sum::<f64>() / errors.len() as f64).sqrt();
    if authored_target_max_error > f64::from(params.solver.max_error) {
        return Err(invalid(
            "final subdivision authored contour correspondence exceeds max_error",
        ));
    }
    Ok((
        plan,
        ContourReport {
            solver,
            authored_target_max_error,
            authored_target_rms_error,
        },
    ))
}
pub fn build_patch(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &PatchParams,
) -> Result<OperationPlan, ModelError> {
    build_patch_with_report(source, faces, pins, params).map(|(p, _)| p)
}
pub fn build_patch_with_report(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    params: &PatchParams,
) -> Result<(OperationPlan, PatchReport), ModelError> {
    count(params.samples.len())?;
    if !params.reference.max_distance.is_finite() || params.reference.max_distance <= 0. {
        return Err(invalid(
            "reference max_distance must be finite and positive",
        ));
    }
    for (i, sample) in params.samples.iter().enumerate() {
        if params.samples[..i].contains(sample) {
            return Err(invalid("patch samples must be distinct"));
        }
    }
    let target = character_topology::filtered_reference(&params.reference)?;
    let index = spatial::SpatialIndex::new(&target)?;
    let initial = surface::evaluate_samples(source, &params.samples)?;
    let query = |points: &[[f64; 3]]| -> Result<Vec<spatial::SurfaceHit>, ModelError> {
        points
            .iter()
            .map(|p| {
                let hit = index
                    .nearest(*p)?
                    .ok_or_else(|| invalid("selected reference is empty"))?;
                if hit.distance > f64::from(params.reference.max_distance) {
                    return Err(invalid(
                        "subdivision sample misses selected reference within max_distance",
                    ));
                }
                Ok(hit)
            })
            .collect()
    };
    let initial_hits = query(&initial)?;
    let handles = params
        .samples
        .iter()
        .zip(&initial_hits)
        .map(|(sample, hit)| Handle {
            sample: sample.clone(),
            target: hit.point.map(|x| x as f32),
        })
        .collect::<Vec<_>>();
    let (plan, solver) =
        surface::build_handles_with_report(source, faces, pins, &handles, &params.solver)?;
    let candidate = evaluate_reference(&plan)?;
    let final_points = surface::evaluate_samples(&candidate, &params.samples)?;
    let final_hits = query(&final_points)?;
    let frozen_errors = final_points
        .iter()
        .zip(&initial_hits)
        .map(|(p, h)| {
            (0..3)
                .map(|k| (p[k] - h.point[k]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .collect::<Vec<_>>();
    let frozen_target_max_error = frozen_errors.iter().copied().fold(0., f64::max);
    let frozen_target_rms_error =
        (frozen_errors.iter().map(|e| e * e).sum::<f64>() / frozen_errors.len() as f64).sqrt();
    if frozen_target_max_error > f64::from(params.solver.max_error) {
        return Err(invalid(
            "final subdivision frozen reference correspondence exceeds max_error",
        ));
    }
    let stats = |hits: &[spatial::SurfaceHit]| {
        (
            hits.iter().map(|h| h.distance).fold(0., f64::max),
            (hits.iter().map(|h| h.distance.powi(2)).sum::<f64>() / hits.len() as f64).sqrt(),
        )
    };
    let (initial_reference_max_error, initial_reference_rms_error) = stats(&initial_hits);
    let (reference_max_error, reference_rms_error) = stats(&final_hits);
    if reference_max_error > f64::from(params.solver.max_error) {
        return Err(invalid(
            "final subdivision reference sample error exceeds max_error",
        ));
    }
    Ok((
        plan,
        PatchReport {
            solver,
            initial_reference_max_error,
            initial_reference_rms_error,
            frozen_target_max_error,
            frozen_target_rms_error,
            reference_max_error,
            reference_rms_error,
        },
    ))
}
