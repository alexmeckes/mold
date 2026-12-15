//! Bounded closed sampled loops, physical-distance layout and cyclic frame transport.
use super::{ModelError, authored_path, cross, curve_asset_pattern::Station, dot, invalid};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ClosingGapPolicy {
    KeepSpacing,
    RequireExact,
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClosedPathSeam {
    Distribute,
    RequireClosure { tolerance: f64 },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ClosedPathSeamReport {
    pub policy: ClosedPathSeam,
    pub raw_residual_roll: Option<f64>,
    pub corrected_closure_error: Option<f64>,
    pub tangent_seam_angle: f64,
}
#[derive(Debug, Clone, Copy)]
pub enum Distribution {
    Count(usize),
    Spacing {
        spacing: f64,
        closing_gap: ClosingGapPolicy,
    },
}
#[derive(Debug, Clone)]
pub struct Controls {
    pub distribution: Distribution,
    pub offset: f64,
    pub anchor: [f64; 3],
    pub source_forward: [f64; 3],
    pub source_up: [f64; 3],
    pub target_up: [f64; 3],
    pub orientation: super::curve_asset_pattern::PathOrientation,
    pub roll: f64,
    pub seam: ClosedPathSeam,
}
#[derive(Debug, Clone)]
pub struct Report {
    pub length: f64,
    pub authored_offset: f64,
    pub wrapped_offset: f64,
    pub spacing: Option<f64>,
    pub cyclic_gaps: Vec<f64>,
    pub seam: ClosedPathSeamReport,
    pub stations: Vec<Station>,
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn norm(v: [f64; 3]) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = norm(v);
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid(
            "closed path pattern requires finite noncollapsed segments and frame axes",
        ));
    }
    Ok(v.map(|x| x / n))
}
fn up(v: [f64; 3], forward: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let v = unit(v)?;
    let d = dot(v, forward);
    unit(std::array::from_fn(|i| v[i] - d * forward[i]))
}
fn transport(u: [f64; 3], a: [f64; 3], b: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let c = dot(a, b).clamp(-1., 1.);
    if c <= -1. + 1e-10 {
        return Err(invalid(
            "closed path pattern cannot transport across reversing tangents",
        ));
    }
    let axis = cross(a, b);
    let first = cross(axis, u);
    let second = cross(axis, first);
    up(
        std::array::from_fn(|i| u[i] + first[i] + second[i] / (1. + c)),
        b,
    )
}
fn rotate(v: [f64; 3], axis: [f64; 3], angle: f64) -> [f64; 3] {
    let (s, c) = angle.sin_cos();
    let side = cross(axis, v);
    std::array::from_fn(|i| c * v[i] + s * side[i])
}
fn angle(a: [f64; 3], b: [f64; 3], axis: [f64; 3]) -> f64 {
    dot(axis, cross(a, b)).atan2(dot(a, b))
}
/// Three to 256 distinct cyclic vertices, with every closing-edge intersection
/// and corner checked under the existing sampled-path collapse/contact bounds.
pub fn validate(points: &[[f64; 3]]) -> Result<f64, ModelError> {
    if !(3..=256).contains(&points.len()) || points.first() == points.last() {
        return Err(invalid(
            "closed path pattern requires 3..256 distinct cyclic samples without repeated endpoint",
        ));
    }
    authored_path::validate(&authored_path::Path {
        points: points.to_vec(),
    })?;
    let n = points.len();
    let mut length = 0.;
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let delta = sub(points[(i + 1) % n], points[i]);
        length += norm(delta);
        tangents.push(unit(delta)?);
    }
    if !length.is_finite() {
        return Err(invalid("closed sampled path length must be finite"));
    }
    for i in 0..n {
        if dot(tangents[i], tangents[(i + 1) % n]) <= -1. + 1e-10 {
            return Err(invalid("closed path pattern has reversing cyclic corner"));
        }
    }
    // Open-path validation already checked all other nonadjacent pairs.
    for i in 1..n - 2 {
        if authored_path::segment_distance(points[n - 1], points[0], points[i], points[i + 1])
            <= 1e-12
        {
            return Err(invalid(
                "closed sampled path self-intersects or touches across closing edge",
            ));
        }
    }
    Ok(length)
}
pub fn station_count(length: f64, distribution: Distribution) -> Result<usize, ModelError> {
    if !length.is_finite() || length <= 0. {
        return Err(invalid(
            "closed sampled path requires finite positive length",
        ));
    }
    match distribution {
        Distribution::Count(n) if n <= 1024 => Ok(n),
        Distribution::Count(_) => Err(invalid("closed path count exceeds 1024")),
        Distribution::Spacing {
            spacing,
            closing_gap,
        } => {
            if !spacing.is_finite() || spacing <= 0. {
                return Err(invalid("closed path spacing must be finite and positive"));
            }
            let ratio = length / spacing;
            let n = match closing_gap {
                ClosingGapPolicy::KeepSpacing => {
                    if spacing >= length {
                        1.
                    } else {
                        ratio.ceil()
                    }
                }
                ClosingGapPolicy::RequireExact => {
                    if !ratio.is_finite() || ratio.fract() != 0. || ratio < 1. {
                        return Err(invalid(
                            "closed path require_exact spacing must divide sampled length into an exact integer",
                        ));
                    }
                    ratio
                }
            };
            if !n.is_finite() || !(1. ..=1024.).contains(&n) {
                return Err(invalid("closed path spacing exceeds instance budget 1024"));
            }
            Ok(n as usize)
        }
    }
}
fn wrapped(distance: f64, length: f64) -> f64 {
    let d = distance.rem_euclid(length);
    if d == length { 0. } else { d }
}
/// Incoming chords determine knot tangents, including the seam at distance zero.
/// Distributed correction is evaluated at L for that incoming seam frame.
pub fn inspect(points: &[[f64; 3]], c: &Controls) -> Result<Report, ModelError> {
    use super::curve_asset_pattern::PathOrientation;
    let length = validate(points)?;
    let n = station_count(length, c.distribution)?;
    if !c.offset.is_finite() || !c.roll.is_finite() || c.anchor.iter().any(|v| !v.is_finite()) {
        return Err(invalid(
            "closed path offset, roll and anchor must be finite",
        ));
    }
    if let ClosedPathSeam::RequireClosure { tolerance } = c.seam {
        if !tolerance.is_finite() || tolerance < 0. {
            return Err(invalid(
                "closed path closure tolerance must be finite and nonnegative",
            ));
        }
    }
    let sf = unit(c.source_forward)?;
    let su = up(c.source_up, sf)?;
    let sr = cross(su, sf);
    let mut distances = vec![0.];
    let mut tangents = vec![];
    for i in 0..points.len() {
        let delta = sub(points[(i + 1) % points.len()], points[i]);
        tangents.push(unit(delta)?);
        distances.push(distances.last().unwrap() + norm(delta));
    }
    let mut ups = vec![up(c.target_up, tangents[0])?];
    for i in 1..tangents.len() {
        ups.push(match c.orientation {
            PathOrientation::FixedUp => up(c.target_up, tangents[i])?,
            PathOrientation::Transported => transport(ups[i - 1], tangents[i - 1], tangents[i])?,
        });
    }
    let mut raw = None;
    let mut error = None;
    let mut correction = 0.;
    if c.orientation == PathOrientation::Transported {
        let returned = transport(*ups.last().unwrap(), *tangents.last().unwrap(), tangents[0])?;
        let residual = angle(ups[0], returned, tangents[0]);
        raw = Some(residual);
        match c.seam {
            ClosedPathSeam::Distribute => correction = -residual,
            ClosedPathSeam::RequireClosure { tolerance } => {
                if residual.abs() > tolerance {
                    return Err(invalid(format!(
                        "closed path transported frame residual {residual} exceeds seam closure tolerance {tolerance}"
                    )));
                }
            }
        }
        let corrected = transport(
            rotate(*ups.last().unwrap(), *tangents.last().unwrap(), correction),
            *tangents.last().unwrap(),
            tangents[0],
        )?;
        error = Some(angle(ups[0], corrected, tangents[0]).abs());
    }
    let spacing = match c.distribution {
        Distribution::Count(_) if n > 0 => Some(length / n as f64),
        Distribution::Count(_) => None,
        Distribution::Spacing { spacing, .. } => Some(spacing),
    };
    let cyclic_gaps = if n == 0 {
        vec![]
    } else {
        let spacing = spacing.unwrap();
        (0..n)
            .map(|i| {
                if i + 1 == n {
                    length - (n - 1) as f64 * spacing
                } else {
                    spacing
                }
            })
            .collect()
    };
    if cyclic_gaps.iter().any(|g| !g.is_finite() || *g <= 0.) {
        return Err(invalid("closed path distribution has collapsed cyclic gap"));
    }
    let offset = wrapped(c.offset, length);
    let mut station_distances = Vec::with_capacity(n);
    for i in 0..n {
        let step = spacing.unwrap() * i as f64;
        if !step.is_finite() || step >= length {
            return Err(invalid(
                "closed path station must lie strictly before sampled endpoint",
            ));
        }
        let d = if step >= length - offset {
            step - (length - offset)
        } else {
            offset + step
        };
        if !d.is_finite() || d < 0. || d >= length || station_distances.contains(&d) {
            return Err(invalid(
                "closed path wrapped station must be finite, unique and strictly inside [0,length)",
            ));
        }
        station_distances.push(d);
    }
    let mut stations = Vec::with_capacity(n);
    for d in station_distances {
        let segment = if d == 0. {
            tangents.len() - 1
        } else {
            distances[1..]
                .partition_point(|x| *x < d)
                .min(tangents.len() - 1)
        };
        let frame_distance = if d == 0. { length } else { d };
        let tangent = tangents[segment];
        let position = if d == 0. {
            points[0]
        } else if d == distances[segment + 1] {
            points[(segment + 1) % points.len()]
        } else {
            std::array::from_fn(|k| points[segment][k] + (d - distances[segment]) * tangent[k])
        };
        let u = rotate(
            ups[segment],
            tangent,
            correction * (frame_distance / length),
        );
        let right = cross(u, tangent);
        let (sin, cos) = c.roll.sin_cos();
        let u = std::array::from_fn(|k| cos * u[k] + sin * right[k]);
        let right = cross(u, tangent);
        let rotation = std::array::from_fn(|k| {
            std::array::from_fn(|j| right[k] * sr[j] + u[k] * su[j] + tangent[k] * sf[j])
        });
        let translation = std::array::from_fn(|k| position[k] - dot(rotation[k], c.anchor));
        stations.push(Station {
            distance: d,
            position,
            tangent,
            translation,
            rotation,
        });
    }
    Ok(Report {
        length,
        authored_offset: c.offset,
        wrapped_offset: offset,
        spacing,
        cyclic_gaps,
        seam: ClosedPathSeamReport {
            policy: c.seam,
            raw_residual_roll: raw,
            corrected_closure_error: error,
            tangent_seam_angle: dot(*tangents.last().unwrap(), tangents[0])
                .clamp(-1., 1.)
                .acos(),
        },
        stations,
    })
}
