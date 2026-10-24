//! Shared bounded station, width and progressive-ending controls for quad routes.
use super::*;
use controlled_quad_bevel::{Interpolation, StationAnchor, WidthControl};
use terminated_quad_bevel::Pole;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ending {
    pub length: f64,
    pub poles: Vec<Pole<VertexId, f64>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub width: WidthControl,
    pub profile: Vec<[f64; 2]>,
    /// Strictly increasing radial fractions of the corner patch radius.
    #[serde(default)]
    pub corner_support: Vec<f64>,
    /// Rotation of the corner quadrangulation around its boundary edges.
    #[serde(default)]
    pub pole_offset: usize,
    /// Fan-center displacement along the incoming-to-outgoing section midpoint axis.
    #[serde(default)]
    pub corner_bias: f64,
    pub start: Option<Ending>,
    pub end: Option<Ending>,
}

pub(super) struct Resolved {
    pub widths: Vec<f64>,
    pub active_samples: Vec<Vec<usize>>,
    /// Inward indices in deterministic source traversal (end indices count backwards).
    pub start_poles: Vec<usize>,
    pub end_poles: Vec<usize>,
    pub width_stations: Vec<VertexId>,
}

pub(super) fn resolve(
    source: &PolyMesh,
    row: &[VertexId],
    closed: bool,
    params: &Params,
) -> Result<Resolved, ModelError> {
    let samples = params.profile.len();
    validate_profile_controls(params, samples)?;
    let length = |a: VertexId, b: VertexId| {
        source.vertices[&a]
            .into_iter()
            .zip(source.vertices[&b])
            .map(|(a, b)| (f64::from(a) - f64::from(b)).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    let mut distances = vec![0.];
    for pair in row.windows(2) {
        distances.push(distances.last().unwrap() + length(pair[0], pair[1]));
    }
    let total = *distances.last().unwrap()
        + if closed {
            length(*row.last().unwrap(), row[0])
        } else {
            0.
        };
    if !total.is_finite() || total <= 0. {
        return Err(unsupported("quad route requires positive finite arclength"));
    }
    let (mut widths, pins) = resolve_widths(row, closed, params, &distances, total)?;
    if closed {
        if params.start.is_some() || params.end.is_some() {
            return Err(invalid("closed quad routes reject ending controls"));
        }
        return Ok(Resolved {
            widths,
            active_samples: vec![(0..samples).collect(); row.len()],
            start_poles: vec![],
            end_poles: vec![],
            width_stations: pins,
        });
    }
    let (Some(start_ending), Some(end_ending)) = (&params.start, &params.end) else {
        return Err(invalid("open quad routes require both progressive endings"));
    };
    if !start_ending.length.is_finite()
        || !end_ending.length.is_finite()
        || start_ending.length <= 0.
        || end_ending.length <= 0.
        || start_ending.length + end_ending.length > total
    {
        return Err(invalid(
            "quad route transition lengths must be positive finite and sum to at most route arclength",
        ));
    }
    let start = resolve_pole_indices(
        row,
        &distances,
        total,
        samples,
        &start_ending.poles,
        start_ending.length,
        false,
    )?;
    let end = resolve_pole_indices(
        row,
        &distances,
        total,
        samples,
        &end_ending.poles,
        end_ending.length,
        true,
    )?;
    let n = row.len();
    if let (Some(a), Some(b)) = (start.last(), end.last())
        && a + 1 >= n - 2 - b
    {
        return Err(unsupported(
            "quad route needs two full-profile stations between opposed pole pairs",
        ));
    }
    let center = samples / 2;
    let active = (0..n)
        .map(|i| {
            if i == 0 || i + 1 == n {
                return vec![center];
            }
            let a = 3 + 2 * start.iter().filter(|p| i > **p).count();
            let b = 3 + 2 * end.iter().filter(|p| n - 1 - i > **p).count();
            let count = a.min(b);
            let removed = (samples - count) / 2;
            (0..samples)
                .filter(|j| {
                    *j == 0 || *j + 1 == samples || *j == center || j.abs_diff(center) > removed
                })
                .collect()
        })
        .collect::<Vec<Vec<usize>>>();
    if active
        .windows(2)
        .any(|p| p[0].len().abs_diff(p[1].len()) > 2)
        || !active.iter().any(|a| a.len() == samples)
    {
        return Err(unsupported(
            "quad route end regions need a full-profile station between the pole sequences",
        ));
    }
    for (width, d) in widths.iter_mut().zip(&distances) {
        *width *= (d / start_ending.length)
            .min((total - d) / end_ending.length)
            .min(1.);
    }
    Ok(Resolved {
        widths,
        active_samples: active,
        start_poles: start,
        end_poles: end,
        width_stations: pins,
    })
}

// These checks run before arclength and width resolution so malformed-control
// diagnostics retain their established precedence.
fn validate_profile_controls(params: &Params, samples: usize) -> Result<(), ModelError> {
    if !params.corner_bias.is_finite() || params.corner_bias.abs() > 0.5 {
        return Err(invalid(
            "quad route corner bias must be finite and within [-0.5,0.5]",
        ));
    }
    if !(3..=17).contains(&samples) || samples % 2 != 1 {
        return Err(invalid("quad route requires an odd 3..17 profile samples"));
    }
    if params.corner_support.len() > 8
        || params
            .corner_support
            .iter()
            .any(|r| !r.is_finite() || *r <= 0. || *r >= 1.)
        || params.corner_support.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(invalid(
            "quad route corner support requires at most eight strictly increasing fractions inside (0,1)",
        ));
    }
    Ok(())
}

fn resolve_widths(
    row: &[VertexId],
    closed: bool,
    params: &Params,
    distances: &[f64],
    total: f64,
) -> Result<(Vec<f64>, Vec<VertexId>), ModelError> {
    let (widths, pins) = match &params.width {
        WidthControl::Constant { width } => (vec![*width; row.len()], vec![]),
        WidthControl::Stations {
            stations,
            interpolation,
        } => {
            if !(2..=64).contains(&stations.len()) {
                return Err(invalid(
                    "quad route quad bevel requires 2..64 width stations",
                ));
            }
            let mut resolved = vec![];
            for station in stations {
                let index = match station.anchor {
                    StationAnchor::Vertex { vertex } => {
                        row.iter().position(|v| *v == vertex).ok_or_else(|| {
                            invalid("quad route width station vertex is not on the selected chain")
                        })?
                    }
                    StationAnchor::Distance { distance } => {
                        if !distance.is_finite() || distance < 0. {
                            return Err(invalid(
                                "quad route width station distance must be finite and nonnegative",
                            ));
                        }
                        // Distances deliberately address existing source stations. Inserting
                        // an outer-rail vertex would change an outside face attachment.
                        let matches = distances
                            .iter()
                            .enumerate()
                            .filter_map(|(i, d)| {
                                ((*d - distance).abs() <= total * 1e-12).then_some(i)
                            })
                            .collect::<Vec<_>>();
                        if matches.len() != 1 {
                            return Err(unsupported(
                                "quad route distance station must uniquely coincide with an existing chain vertex",
                            ));
                        }
                        matches[0]
                    }
                };
                if !station.width.is_finite() || station.width <= 0. {
                    return Err(invalid(
                        "quad route width station must have positive finite width",
                    ));
                }
                resolved.push((index, station.width));
            }
            if resolved.windows(2).any(|w| w[0].0 >= w[1].0) {
                return Err(invalid(
                    "quad route width stations must be distinct and ordered along the deterministic chain",
                ));
            }
            if resolved[0].0 != 0 || (!closed && resolved.last().unwrap().0 + 1 != row.len()) {
                return Err(invalid(
                    "quad route width stations must pin the start and end of an open chain, or start of a loop",
                ));
            }
            let pins = resolved
                .iter()
                .map(|(index, _)| row[*index])
                .collect::<Vec<_>>();
            let mut knots = resolved
                .iter()
                .map(|(i, w)| (distances[*i], *w))
                .collect::<Vec<_>>();
            if closed {
                knots.push((total, knots[0].1));
            }
            let mut widths = vec![];
            for d in distances {
                if let Some((_, w)) = knots.iter().find(|(k, _)| k == d) {
                    widths.push(*w);
                    continue;
                }
                let span = knots
                    .windows(2)
                    .find(|w| w[0].0 < *d && *d < w[1].0)
                    .ok_or_else(|| invalid("quad route width stations do not cover the chain"))?;
                let t = (*d - span[0].0) / (span[1].0 - span[0].0);
                let t = match interpolation {
                    Interpolation::Linear => t,
                    Interpolation::SmoothStep => t * t * (3. - 2. * t),
                };
                widths.push(span[0].1 + t * (span[1].1 - span[0].1));
            }
            (widths, pins)
        }
    };
    if widths.iter().any(|w| !w.is_finite() || *w <= 0.) {
        return Err(invalid(
            "quad route quad bevel requires positive finite widths",
        ));
    }
    Ok((widths, pins))
}

// Both ends use inward indices; end indices are reflected only when publishing
// profile sections and semantic pole roles.
fn resolve_pole_indices(
    row: &[VertexId],
    distances: &[f64],
    total: f64,
    samples: usize,
    poles: &[Pole<VertexId, f64>],
    length: f64,
    end: bool,
) -> Result<Vec<usize>, ModelError> {
    if poles.len() != (samples - 3) / 2 {
        return Err(invalid(
            "quad route needs (profile_samples-3)/2 pole distances per end",
        ));
    }
    let inward = if end {
        distances
            .iter()
            .rev()
            .map(|d| total - d)
            .collect::<Vec<_>>()
    } else {
        distances.to_vec()
    };
    let mut indices = Vec::new();
    for pole in poles {
        let (i, distance) = match pole {
            Pole::Distance(distance) => {
                let matches = inward
                    .iter()
                    .enumerate()
                    .filter_map(|(i, d)| ((*d - *distance).abs() <= total * 1e-12).then_some(i))
                    .collect::<Vec<_>>();
                if matches.len() != 1 {
                    return Err(unsupported(
                        "quad route pole distances must uniquely match existing source stations",
                    ));
                }
                (matches[0], *distance)
            }
            Pole::Vertex { vertex } => {
                let index = row.iter().position(|v| v == vertex).ok_or_else(|| {
                    unsupported("quad route pole vertex must belong to the selected chain")
                })?;
                let i = if end { row.len() - 1 - index } else { index };
                (i, inward[i])
            }
        };
        if !distance.is_finite() || distance <= 0. || distance >= length {
            return Err(invalid(
                "quad route poles must lie strictly inside their transition length",
            ));
        }
        // Keep one regular quad row between pairs, and retain both tip and
        // full-width rows; pole pairs never coincide or cross either end.
        if i < 2
            || i + 2 >= row.len()
            || inward[i + 1] > length
            || indices.last().is_some_and(|previous| i < *previous + 2)
        {
            return Err(unsupported(
                "quad route pole pairs require a preceding row, an inward station within the transition, and two-station spacing",
            ));
        }
        indices.push(i);
    }
    Ok(indices)
}
