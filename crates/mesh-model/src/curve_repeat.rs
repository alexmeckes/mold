//! Disjoint copies along an explicitly sampled polyline. Distances are measured
//! on that polyline, not on an implied continuous spline. Supply more samples
//! when a smoother curve approximation is required. At interior corners the
//! outgoing segment determines the tangent; the final endpoint uses the incoming.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum CurveDistribution {
    /// New instances, evenly distributed across the trimmed path (one uses its start).
    Count { count: u32 },
    /// New instances starting at the trimmed start, separated by this distance.
    Spacing { spacing: f32 },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub enum CurveOrientation {
    Fixed,
    /// Parallel-transport the initial projected up vector, then apply constant roll.
    Transported {
        up: [f32; 3],
        twist_degrees: f32,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurveRepeatParams {
    pub path: Vec<[f32; 3]>,
    pub distribution: CurveDistribution,
    pub start_margin: f32,
    pub end_margin: f32,
    pub anchor: [f32; 3],
    pub source_forward: [f32; 3],
    pub source_up: [f32; 3],
    pub orientation: CurveOrientation,
    pub keep_original: bool,
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = dot(v, v).sqrt();
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid(
            "curve repeat requires finite nonzero frame axes and segments",
        ));
    }
    Ok(v.map(|x| x / n))
}
fn projected_up(up: [f64; 3], forward: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let d = dot(up, forward);
    unit(std::array::from_fn(|i| up[i] - d * forward[i]))
}
fn transport(up: [f64; 3], a: [f64; 3], b: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let c = dot(a, b).clamp(-1., 1.);
    if c < -1. + 1e-10 {
        return Err(invalid(
            "curve repeat cannot transport across a reversing path",
        ));
    }
    let v = cross(a, b);
    let first = cross(v, up);
    let second = cross(v, first);
    projected_up(
        std::array::from_fn(|i| up[i] + first[i] + second[i] / (1. + c)),
        b,
    )
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    source: &PolyMesh,
    out: &mut PolyMesh,
    faces: &[FaceId],
    params: &CurveRepeatParams,
    recipes: &mut BTreeMap<VertexId, PositionRecipe>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<repetition::RepeatOutput, ModelError> {
    if !(2..=257).contains(&params.path.len())
        || params
            .path
            .iter()
            .flatten()
            .chain(params.anchor.iter())
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "curve repeat path requires 2..257 finite samples and a finite anchor",
        ));
    }
    if !params.start_margin.is_finite()
        || !params.end_margin.is_finite()
        || params.start_margin < 0.
        || params.end_margin < 0.
    {
        return Err(invalid(
            "curve repeat margins must be finite and nonnegative",
        ));
    }
    let forward = unit(params.source_forward.map(f64::from))?;
    let up = projected_up(params.source_up.map(f64::from), forward)?;
    let right = cross(up, forward);
    let mut distances = vec![0.];
    let mut tangents = vec![];
    for pair in params.path.windows(2) {
        let delta = sub(pair[1], pair[0]);
        tangents.push(unit(delta)?);
        distances.push(distances.last().unwrap() + dot(delta, delta).sqrt());
    }
    let start = f64::from(params.start_margin);
    let end = distances.last().unwrap() - f64::from(params.end_margin);
    if end < start {
        return Err(invalid("curve repeat margins exceed sampled path length"));
    }
    let positions = match params.distribution {
        CurveDistribution::Count { count } => {
            if !(1..=16).contains(&count) {
                return Err(unsupported("curve repeat requires 1..16 new instances"));
            }
            (0..count)
                .map(|i| {
                    start
                        + if count == 1 {
                            0.
                        } else {
                            (end - start) * f64::from(i) / f64::from(count - 1)
                        }
                })
                .collect::<Vec<_>>()
        }
        CurveDistribution::Spacing { spacing } => {
            if !spacing.is_finite() || spacing <= 0. {
                return Err(invalid("curve repeat spacing must be finite and positive"));
            }
            let n = ((end - start) / f64::from(spacing)).floor() + 1.;
            if n > 16. {
                return Err(unsupported(
                    "curve repeat spacing produces more than 16 instances",
                ));
            }
            (0..n as usize)
                .map(|i| start + i as f64 * f64::from(spacing))
                .collect()
        }
    };
    let mut ups = vec![];
    let twist = match params.orientation {
        CurveOrientation::Fixed => 0.,
        CurveOrientation::Transported { up, twist_degrees } => {
            if !twist_degrees.is_finite() || twist_degrees.abs() > 3600. {
                return Err(invalid(
                    "curve repeat twist must be finite within 3600 degrees",
                ));
            }
            ups.push(projected_up(up.map(f64::from), tangents[0])?);
            for i in 1..tangents.len() {
                ups.push(transport(ups[i - 1], tangents[i - 1], tangents[i])?);
            }
            f64::from(twist_degrees).to_radians()
        }
    };
    let mut transforms = vec![];
    for d in positions {
        let segment = distances
            .partition_point(|x| *x <= d)
            .saturating_sub(1)
            .min(tangents.len() - 1);
        let local = d - distances[segment];
        let position = std::array::from_fn::<_, 3, _>(|i| {
            f64::from(params.path[segment][i]) + local * tangents[segment][i]
        });
        let matrix = if matches!(params.orientation, CurveOrientation::Fixed) {
            IDENTITY.map(|r| r.map(f64::from))
        } else {
            let f = tangents[segment];
            let u = ups[segment];
            let r = cross(u, f);
            let (s, c) = twist.sin_cos();
            let u = std::array::from_fn(|i| c * u[i] + s * r[i]);
            let r = cross(u, f);
            std::array::from_fn(|i| {
                std::array::from_fn(|j| r[i] * right[j] + u[i] * up[j] + f[i] * forward[j])
            })
        };
        let anchor = params.anchor.map(f64::from);
        let offset = std::array::from_fn(|i| position[i] - dot(matrix[i], anchor));
        transforms.push((matrix, offset, false));
    }
    repetition::copies(
        source,
        out,
        faces,
        transforms,
        params.keep_original,
        recipes,
        provenance,
    )
}
