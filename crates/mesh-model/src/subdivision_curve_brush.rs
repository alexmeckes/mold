//! Finite sample brushes. Width is model-space Euclidean distance to frozen
//! straight segments between explicitly ordered samples, not graph/geodesic distance.
//! Only explicitly supplied influence samples are constrained; no continuous
//! surface coverage or collision guarantee is made. Influence is restricted to the
//! source faces of each segment endpoint; nearby remote folded sheets are excluded.
use super::*;
use crate::subdivision_surface as surface;
type Point = [f64; 3];
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurvePoint {
    pub sample: surface::Sample,
    /// Positive model-space radius, at most 1e6.
    pub width: f64,
    /// Signed model-space strength, bounded by half the local width.
    pub depth: f64,
    /// [0,1] profile multiplier, interpolated along the closest eligible segment.
    pub mask: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Move along each influenced sample's frozen geometric normal.
    Inflate,
    /// Move toward the nearest curve point's plane with the sample normal, plus depth.
    Flatten,
    /// Tangential movement toward the curve scaled by depth / width.
    Pinch,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub curve: Vec<CurvePoint>,
    pub samples: Vec<surface::Sample>,
    pub mode: Mode,
    pub solver: surface::Params,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub solver: surface::Report,
    pub authored_target_max_error: f64,
    pub affected_samples: usize,
}
fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn norm(a: Point) -> f64 {
    dot(a, a).sqrt()
}
pub(crate) fn validate_chain(
    source: &PolyMesh,
    samples: &[surface::Sample],
) -> Result<(), ModelError> {
    if !(2..=128).contains(&samples.len()) {
        return Err(invalid("sample chain requires 2..128 points"));
    }
    for i in 0..samples.len() {
        if samples[..i].contains(&samples[i]) {
            return Err(invalid("sample chain must not repeat an address"));
        }
    }
    for pair in samples.windows(2) {
        let a = source
            .faces
            .get(&pair[0].face)
            .ok_or_else(|| invalid("unknown chain face"))?;
        let b = source
            .faces
            .get(&pair[1].face)
            .ok_or_else(|| invalid("unknown chain face"))?;
        if pair[0].face != pair[1].face
            && !(0..a.vertices.len()).any(|i| {
                let x = a.vertices[i];
                let y = a.vertices[(i + 1) % a.vertices.len()];
                (0..b.vertices.len())
                    .any(|j| b.vertices[j] == y && b.vertices[(j + 1) % b.vertices.len()] == x)
            })
        {
            return Err(unsupported(
                "consecutive curve faces must be identical or share an oriented edge",
            ));
        }
    }
    let p = surface::evaluate_samples(source, samples)?;
    let scale = p
        .windows(2)
        .map(|q| norm(sub(q[1], q[0])))
        .fold(0f64, f64::max);
    if !scale.is_finite()
        || scale <= 0.
        || p.iter()
            .enumerate()
            .any(|(i, a)| p[..i].iter().any(|b| norm(sub(*a, *b)) <= scale * 1e-10))
    {
        return Err(invalid("collapsed curve segment"));
    }
    Ok(())
}
pub(crate) fn solve_targets(
    source: &PolyMesh,
    faces: &[FaceId],
    pins: &[VertexId],
    samples: &[surface::Sample],
    targets: &[Point],
    params: &surface::Params,
) -> Result<(OperationPlan, surface::Report, f64), ModelError> {
    if targets
        .iter()
        .flatten()
        .any(|x| !x.is_finite() || !(*x as f32).is_finite())
    {
        return Err(invalid("nonfinite authored target"));
    }
    let handles = samples
        .iter()
        .zip(targets)
        .map(|(s, p)| surface::Handle {
            sample: s.clone(),
            target: p.map(|x| x as f32),
        })
        .collect::<Vec<_>>();
    let (plan, report) = surface::build_handles_with_report(source, faces, pins, &handles, params)?;
    let actual = surface::evaluate_samples(&evaluate_reference(&plan)?, samples)?;
    let error = actual
        .iter()
        .zip(targets)
        .map(|(a, b)| norm(sub(*a, *b)))
        .fold(0f64, f64::max);
    if error > f64::from(params.max_error) {
        return Err(diagnostics::failure(
            diagnostics::DiagnosticCode::BoundExceeded,
            "solver.max_error",
            "authored f64 brush/spacing targets exceed max_error",
            Some(error),
            Some(f64::from(params.max_error)),
        ));
    }
    Ok((plan, report, error))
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
    let chain = params
        .curve
        .iter()
        .map(|p| p.sample.clone())
        .collect::<Vec<_>>();
    validate_chain(source, &chain)?;
    if params.curve.iter().any(|p| {
        !p.width.is_finite()
            || p.width <= 0.
            || p.width > 1e6
            || p.depth.abs() > p.width * 0.5
            || !p.depth.is_finite()
            || !p.mask.is_finite()
            || !(0. ..=1.).contains(&p.mask)
    }) {
        return Err(invalid(
            "brush requires positive widths, finite depths and masks in [0,1]",
        ));
    }
    if params.samples.is_empty() || params.samples.len() > 256 {
        return Err(invalid("brush requires 1..256 influence samples"));
    }
    if chain
        .iter()
        .chain(&params.samples)
        .any(|s| !faces.contains(&s.face))
    {
        return Err(invalid("brush samples must belong to selected patch"));
    }
    let curve = surface::evaluate_sample_frames(source, &chain)?;
    let frames = surface::evaluate_sample_frames(source, &params.samples)?;
    let mut targets = Vec::new();
    let mut affected = 0;
    for frame in &frames {
        let mut best = (f64::INFINITY, 0usize, 0f64, [0.; 3]);
        for (i, pair) in curve.windows(2).enumerate() {
            if params.samples[targets.len()].face != chain[i].face
                && params.samples[targets.len()].face != chain[i + 1].face
            {
                continue;
            }
            let d = sub(pair[1].point, pair[0].point);
            let t = (dot(sub(frame.point, pair[0].point), d) / dot(d, d)).clamp(0., 1.);
            let center = std::array::from_fn(|k| pair[0].point[k] + t * d[k]);
            let distance = norm(sub(frame.point, center));
            if distance < best.0 {
                best = (distance, i, t, center);
            }
        }
        if !best.0.is_finite() {
            targets.push(frame.point);
            continue;
        }
        let (distance, i, t, center) = best;
        let a = &params.curve[i];
        let b = &params.curve[i + 1];
        let blend = |x: f64, y: f64| x + (y - x) * t;
        let width = blend(a.width, b.width);
        let weight = (1. - distance / width).max(0.).powi(2) * blend(a.mask, b.mask);
        let depth = blend(a.depth, b.depth);
        let n = frame.normal;
        let toward = sub(center, frame.point);
        let normal_distance = dot(toward, n);
        let delta = match params.mode {
            Mode::Inflate => n.map(|v| v * depth),
            Mode::Flatten => n.map(|v| v * (normal_distance + depth)),
            Mode::Pinch => {
                std::array::from_fn(|k| (toward[k] - normal_distance * n[k]) * depth / width)
            }
        };
        if weight > 0. {
            affected += 1;
        }
        targets.push(std::array::from_fn(|k| frame.point[k] + weight * delta[k]));
    }
    if targets
        .iter()
        .zip(&frames)
        .all(|(target, frame)| *target == frame.point)
    {
        return Err(invalid("brush has no affected motion"));
    }
    let (plan, solver, error) = solve_targets(
        source,
        faces,
        pins,
        &params.samples,
        &targets,
        &params.solver,
    )?;
    Ok((
        plan,
        Report {
            solver,
            authored_target_max_error: error,
            affected_samples: affected,
        },
    ))
}
