//! Authored physical width stations and bounded quad endings for a quad collar.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub profile: Vec<[f64; 2]>,
    pub width: WidthControl,
    pub ends: EndControl,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WidthControl {
    Constant {
        width: f64,
    },
    Stations {
        stations: Vec<WidthStation>,
        interpolation: Interpolation,
    },
}

/// Every authored station pins the baseline width at an existing cage vertex.
/// End taper controls multiply this baseline by their physical-length envelope.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WidthStation {
    pub anchor: StationAnchor,
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StationAnchor {
    Distance { distance: f64 },
    Vertex { vertex: VertexId },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Interpolation {
    Linear,
    SmoothStep,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EndControl {
    /// Physical distances along the source chain; sampled on its existing stations.
    Taper { start_length: f64, end_length: f64 },
    /// Full-width sections with one transverse quad cap at each boundary endpoint.
    Capped,
    /// Three-sample sections merge each endpoint fan into one actual quad.
    QuadTransition { start_length: f64, end_length: f64 },
}

pub(super) struct Resolved {
    pub widths: Vec<f64>,
    pub capped: bool,
    pub quad_ends: bool,
    pub active_samples: Option<Vec<Vec<usize>>>,
}

fn length(a: [f32; 3], b: [f32; 3]) -> f64 {
    a.into_iter()
        .zip(b)
        .map(|(a, b)| (f64::from(a) - f64::from(b)).powi(2))
        .sum::<f64>()
        .sqrt()
}

pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if source.edges.len() > 32768 {
        return Err(unsupported(
            "controlled quad bevel exceeds 32768 source edges",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let (row, closed) = quad_chain_bevel::ordered(source, edges)?;
    let mut distances = vec![0.];
    for pair in row.windows(2) {
        distances.push(
            distances.last().unwrap()
                + length(source.vertices[&pair[0]], source.vertices[&pair[1]]),
        );
    }
    let total = *distances.last().unwrap()
        + if closed {
            length(
                source.vertices[row.last().unwrap()],
                source.vertices[&row[0]],
            )
        } else {
            0.
        };
    if !total.is_finite() || total <= 0. {
        return Err(unsupported(
            "controlled quad bevel requires positive finite chain arclength",
        ));
    }
    let (mut widths, pins) = match &params.width {
        WidthControl::Constant { width } => (vec![*width; row.len()], vec![]),
        WidthControl::Stations {
            stations,
            interpolation,
        } => {
            if !(2..=64).contains(&stations.len()) {
                return Err(invalid(
                    "controlled quad bevel requires 2..64 width stations",
                ));
            }
            let mut resolved = vec![];
            for station in stations {
                let index = match station.anchor {
                    StationAnchor::Vertex { vertex } => {
                        row.iter().position(|v| *v == vertex).ok_or_else(|| {
                            invalid("controlled width station vertex is not on the selected chain")
                        })?
                    }
                    StationAnchor::Distance { distance } => {
                        if !distance.is_finite() || distance < 0. {
                            return Err(invalid(
                                "controlled width station distance must be finite and nonnegative",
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
                                "controlled distance station must uniquely coincide with an existing chain vertex",
                            ));
                        }
                        matches[0]
                    }
                };
                if !station.width.is_finite() || station.width <= 0. {
                    return Err(invalid(
                        "controlled width station must have positive finite width",
                    ));
                }
                resolved.push((index, station.width));
            }
            if resolved.windows(2).any(|w| w[0].0 >= w[1].0) {
                return Err(invalid(
                    "controlled width stations must be distinct and ordered along the deterministic chain",
                ));
            }
            if resolved[0].0 != 0 || (!closed && resolved.last().unwrap().0 + 1 != row.len()) {
                return Err(invalid(
                    "controlled width stations must pin the start and end of an open chain, or start of a loop",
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
            for d in &distances {
                if let Some((_, w)) = knots.iter().find(|(k, _)| k == d) {
                    widths.push(*w);
                    continue;
                }
                let span = knots
                    .windows(2)
                    .find(|w| w[0].0 < *d && *d < w[1].0)
                    .ok_or_else(|| invalid("controlled width stations do not cover the chain"))?;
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
            "controlled quad bevel requires positive finite widths",
        ));
    }
    let capped = matches!(params.ends, EndControl::Capped);
    let quad_ends = matches!(params.ends, EndControl::QuadTransition { .. });
    if (capped || quad_ends) && params.profile.len() != 3 {
        return Err(invalid(
            "controlled capped and quad-transition templates require exactly three profile samples",
        ));
    }
    if closed
        && !matches!(
            params.ends,
            EndControl::Taper {
                start_length: 0.,
                end_length: 0.
            }
        )
    {
        return Err(invalid(
            "controlled closed loops require taper controls with both lengths zero",
        ));
    }
    if let EndControl::Taper {
        start_length,
        end_length,
    }
    | EndControl::QuadTransition {
        start_length,
        end_length,
    } = params.ends
        && !closed
    {
        if !start_length.is_finite()
            || !end_length.is_finite()
            || start_length <= 0.
            || end_length <= 0.
            || start_length + end_length > total
        {
            return Err(invalid(
                "controlled taper lengths must be positive finite and their sum cannot exceed chain arclength",
            ));
        }
        for (i, w) in widths.iter_mut().enumerate() {
            *w *= (distances[i] / start_length)
                .min((total - distances[i]) / end_length)
                .min(1.);
        }
    }
    let max_width = widths.iter().copied().fold(0., f64::max);
    let mut result = quad_chain_bevel::build_with_controls(
        source,
        edges,
        &quad_chain_bevel::Params {
            width: max_width,
            profile: params.profile.clone(),
        },
        Some(&Resolved {
            widths,
            capped,
            quad_ends,
            active_samples: None,
        }),
    )?;
    // Pins address generated profile rows rather than retired source centers.
    let indices = pins
        .iter()
        .map(|v| row.iter().position(|r| r == v).unwrap())
        .collect::<Vec<_>>();
    let vertices = result
        .vertex_roles
        .iter()
        .filter(|(name, _)| name.starts_with("profile_"))
        .flat_map(|(_, vertices)| indices.iter().map(|i| vertices[*i]))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    result
        .vertex_roles
        .insert("width_stations".into(), vertices);
    for (name, index) in [("start", 0), ("end", row.len() - 1)] {
        let vertices = if closed {
            vec![]
        } else {
            (0..params.profile.len())
                .map(|j| result.vertex_roles[&format!("profile_{j}")][index])
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect()
        };
        result.vertex_roles.insert(name.into(), vertices);
    }
    Ok(result)
}
