//! Bounded rigid placements over authored f64 open sampled paths.
use super::{ModelError, assembly, authored_path, cross, dot, invalid};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PathOrientation {
    FixedUp,
    Transported,
}
#[derive(Debug, Clone, Copy)]
pub enum Distribution {
    Count(usize),
    Spacing(f64),
}
#[derive(Debug, Clone)]
pub struct Controls {
    pub distribution: Distribution,
    pub start_margin: f64,
    pub end_margin: f64,
    pub anchor: [f64; 3],
    pub source_forward: [f64; 3],
    pub source_up: [f64; 3],
    pub target_up: [f64; 3],
    pub orientation: PathOrientation,
    pub roll: f64,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Station {
    pub distance: f64,
    pub position: [f64; 3],
    pub tangent: [f64; 3],
    pub translation: [f64; 3],
    pub rotation: [[f64; 3]; 3],
}
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let n = v[0].hypot(v[1]).hypot(v[2]);
    if !n.is_finite() || n <= 1e-12 {
        return Err(invalid(
            "path pattern requires finite noncollapsed frame axes",
        ));
    }
    Ok(v.map(|x| x / n))
}
fn projected_up(v: [f64; 3], f: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let d = dot(v, f);
    unit(std::array::from_fn(|i| v[i] - d * f[i]))
}
fn up(v: [f64; 3], f: [f64; 3]) -> Result<[f64; 3], ModelError> {
    projected_up(unit(v)?, f)
}
pub fn station_count(length: f64, c: &Controls) -> Result<usize, ModelError> {
    if !length.is_finite()
        || length <= 0.
        || !c.start_margin.is_finite()
        || !c.end_margin.is_finite()
        || c.start_margin < 0.
        || c.end_margin < 0.
        || c.start_margin > length - c.end_margin
    {
        return Err(invalid(
            "path pattern margins must be finite, nonnegative and fit sampled length",
        ));
    }
    match c.distribution {
        Distribution::Count(n) if n <= 1024 => Ok(n),
        Distribution::Count(_) => Err(invalid("path pattern count exceeds 1024")),
        Distribution::Spacing(s) => {
            if !s.is_finite() || s <= 0. {
                return Err(invalid("path pattern spacing must be finite and positive"));
            }
            let n = ((length - c.end_margin - c.start_margin) / s).floor() + 1.;
            if !n.is_finite() || n > 1024. {
                return Err(invalid("path pattern spacing exceeds 1024 instances"));
            }
            Ok(n as usize)
        }
    }
}
/// Validates before allocating station frames; knots use the incoming segment,
/// matching authored_path inspection. All directions and rotations remain f64.
pub fn stations(path: &authored_path::Path, c: &Controls) -> Result<Vec<Station>, ModelError> {
    if !(2..=257).contains(&path.points.len()) || path.points.first() == path.points.last() {
        return Err(invalid(
            "path pattern requires an open path with 2..257 stations",
        ));
    }
    let length = authored_path::validate(path)?;
    let n = station_count(length, c)?;
    let alignment = Alignment::new(c)?;
    let mut distances = vec![0.];
    let mut tangents = vec![];
    for pair in path.points.windows(2) {
        let delta = sub(pair[1], pair[0]);
        tangents.push(unit(delta)?);
        distances.push(distances.last().unwrap() + delta[0].hypot(delta[1]).hypot(delta[2]));
    }
    let mut ups = vec![up(c.target_up, tangents[0])?];
    for i in 1..tangents.len() {
        let f = tangents[i];
        let u = match c.orientation {
            PathOrientation::FixedUp => up(c.target_up, f)?,
            PathOrientation::Transported => {
                let a = tangents[i - 1];
                let cosine = dot(a, f).clamp(-1., 1.);
                if cosine <= -1. + 1e-10 {
                    return Err(invalid(
                        "path pattern cannot transport across reversing tangents",
                    ));
                }
                let axis = cross(a, f);
                let first = cross(axis, ups[i - 1]);
                let second = cross(axis, first);
                up(
                    std::array::from_fn(|k| ups[i - 1][k] + first[k] + second[k] / (1. + cosine)),
                    f,
                )?
            }
        };
        ups.push(u);
    }
    let end = length - c.end_margin;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let d = match c.distribution {
            Distribution::Count(_) if i + 1 == n && n > 1 => end,
            Distribution::Count(_) => {
                c.start_margin
                    + if n <= 1 {
                        0.
                    } else {
                        (end - c.start_margin) * i as f64 / (n - 1) as f64
                    }
            }
            Distribution::Spacing(s) => c.start_margin + i as f64 * s,
        };
        if d > end {
            return Err(invalid("path pattern station exceeds bounded domain"));
        }
        let segment = distances[1..]
            .partition_point(|x| *x < d)
            .min(tangents.len() - 1);
        let f = tangents[segment];
        let position = if d == distances[segment] {
            path.points[segment]
        } else if d == distances[segment + 1] {
            path.points[segment + 1]
        } else {
            std::array::from_fn(|k| path.points[segment][k] + (d - distances[segment]) * f[k])
        };
        out.push(alignment.station(d, position, f, ups[segment]));
    }
    Ok(out)
}
// Shared f64 alignment. Source basis and roll are prepared once per batch;
// per-station arithmetic retains the legacy cross/sum/dot order exactly.
struct Alignment {
    sf: [f64; 3],
    su: [f64; 3],
    sr: [f64; 3],
    anchor: [f64; 3],
    sin: f64,
    cos: f64,
}
impl Alignment {
    fn new(c: &Controls) -> Result<Self, ModelError> {
        if c.anchor.iter().any(|x| !x.is_finite()) || !c.roll.is_finite() {
            return Err(invalid("path pattern anchor and roll must be finite"));
        }
        let sf = unit(c.source_forward)?;
        let su = up(c.source_up, sf)?;
        let sr = cross(su, sf);
        let (sin, cos) = c.roll.sin_cos();
        Ok(Self {
            sf,
            su,
            sr,
            anchor: c.anchor,
            sin,
            cos,
        })
    }
    fn station(
        &self,
        distance: f64,
        position: [f64; 3],
        f: [f64; 3],
        original_up: [f64; 3],
    ) -> Station {
        let r = cross(original_up, f);
        let u = std::array::from_fn(|k| self.cos * original_up[k] + self.sin * r[k]);
        let r = cross(u, f);
        let rotation = std::array::from_fn(|k| {
            std::array::from_fn(|j| r[k] * self.sr[j] + u[k] * self.su[j] + f[k] * self.sf[j])
        });
        let translation = std::array::from_fn(|k| position[k] - dot(rotation[k], self.anchor));
        Station {
            distance,
            position,
            tangent: f,
            translation,
            rotation,
        }
    }
}
/// Align independently evaluated analytic stations without validating a sampled path per member.
pub fn fixed_up_stations_at(
    samples: &[authored_path::Station],
    c: &Controls,
) -> Result<Vec<Station>, ModelError> {
    if c.orientation != PathOrientation::FixedUp {
        return Err(invalid(
            "analytic station patterns currently require fixed_up",
        ));
    }
    let alignment = Alignment::new(c)?;
    let target_up = unit(c.target_up)?;
    samples
        .iter()
        .map(|s| {
            if !s.distance.is_finite() || s.position.iter().any(|x| !x.is_finite()) {
                return Err(invalid("analytic pattern station must be finite"));
            }
            let f = unit(s.tangent)?;
            let original_up = projected_up(target_up, f)?;
            Ok(alignment.station(s.distance, s.position, f, original_up))
        })
        .collect()
}
/// Compose without an intermediate f32 conversion.
pub fn compose(station: &Station, base: assembly::FrameComponents) -> assembly::FrameComponents {
    let (t, r) = base;
    (
        std::array::from_fn(|i| station.translation[i] + dot(station.rotation[i], t)),
        std::array::from_fn(|i| {
            std::array::from_fn(|j| (0..3).map(|k| station.rotation[i][k] * r[k][j]).sum())
        }),
    )
}

#[cfg(test)]
mod shared_alignment_tests {
    use super::*;
    fn legacy_stations(
        path: &authored_path::Path,
        c: &Controls,
    ) -> Result<Vec<Station>, ModelError> {
        if !(2..=257).contains(&path.points.len()) || path.points.first() == path.points.last() {
            return Err(invalid(
                "path pattern requires an open path with 2..257 stations",
            ));
        }
        let length = authored_path::validate(path)?;
        let n = station_count(length, c)?;
        if c.anchor.iter().any(|x| !x.is_finite()) || !c.roll.is_finite() {
            return Err(invalid("path pattern anchor and roll must be finite"));
        }
        let sf = unit(c.source_forward)?;
        let su = up(c.source_up, sf)?;
        let sr = cross(su, sf);
        let mut distances = vec![0.];
        let mut tangents = vec![];
        for pair in path.points.windows(2) {
            let delta = sub(pair[1], pair[0]);
            tangents.push(unit(delta)?);
            distances.push(distances.last().unwrap() + delta[0].hypot(delta[1]).hypot(delta[2]));
        }
        let mut ups = vec![up(c.target_up, tangents[0])?];
        for i in 1..tangents.len() {
            let f = tangents[i];
            let u = match c.orientation {
                PathOrientation::FixedUp => up(c.target_up, f)?,
                PathOrientation::Transported => {
                    let a = tangents[i - 1];
                    let cosine = dot(a, f).clamp(-1., 1.);
                    if cosine <= -1. + 1e-10 {
                        return Err(invalid(
                            "path pattern cannot transport across reversing tangents",
                        ));
                    }
                    let axis = cross(a, f);
                    let first = cross(axis, ups[i - 1]);
                    let second = cross(axis, first);
                    up(
                        std::array::from_fn(|k| {
                            ups[i - 1][k] + first[k] + second[k] / (1. + cosine)
                        }),
                        f,
                    )?
                }
            };
            ups.push(u);
        }
        let end = length - c.end_margin;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let d = match c.distribution {
                Distribution::Count(_) if i + 1 == n && n > 1 => end,
                Distribution::Count(_) => {
                    c.start_margin
                        + if n <= 1 {
                            0.
                        } else {
                            (end - c.start_margin) * i as f64 / (n - 1) as f64
                        }
                }
                Distribution::Spacing(s) => c.start_margin + i as f64 * s,
            };
            if d > end {
                return Err(invalid("path pattern station exceeds bounded domain"));
            }
            let segment = distances[1..]
                .partition_point(|x| *x < d)
                .min(tangents.len() - 1);
            let f = tangents[segment];
            let position = if d == distances[segment] {
                path.points[segment]
            } else if d == distances[segment + 1] {
                path.points[segment + 1]
            } else {
                std::array::from_fn(|k| path.points[segment][k] + (d - distances[segment]) * f[k])
            };
            let r = cross(ups[segment], f);
            let (sin, cos) = c.roll.sin_cos();
            let u = std::array::from_fn(|k| cos * ups[segment][k] + sin * r[k]);
            let r = cross(u, f);
            let rotation = std::array::from_fn(|k| {
                std::array::from_fn(|j| r[k] * sr[j] + u[k] * su[j] + f[k] * sf[j])
            });
            let translation = std::array::from_fn(|k| position[k] - dot(rotation[k], c.anchor));
            out.push(Station {
                distance: d,
                position,
                tangent: f,
                translation,
                rotation,
            });
        }
        Ok(out)
    }
    fn bits(stations: &[Station]) -> Vec<u64> {
        stations
            .iter()
            .flat_map(|s| {
                std::iter::once(s.distance)
                    .chain(s.position)
                    .chain(s.tangent)
                    .chain(s.translation)
                    .chain(s.rotation.into_iter().flatten())
            })
            .map(f64::to_bits)
            .collect()
    }
    #[test]
    fn shared_pattern_alignment_preserves_legacy_bits_and_zero_controls() {
        let path = authored_path::Path {
            points: vec![[0., 0., 0.], [2., 0., 0.], [2., 1., 1.], [3., 2., 1.]],
        };
        for orientation in [PathOrientation::FixedUp, PathOrientation::Transported] {
            for distribution in [
                Distribution::Count(0),
                Distribution::Count(1),
                Distribution::Count(9),
                Distribution::Spacing(0.37),
            ] {
                let controls = Controls {
                    distribution,
                    start_margin: 0.1,
                    end_margin: 0.2,
                    anchor: [0.1, 0.2, -0.3],
                    source_forward: [0.5, 0.5, 0.],
                    source_up: [0., 0., 1.],
                    target_up: [0.1, 0., 1.],
                    orientation,
                    roll: -0.7,
                };
                assert_eq!(
                    bits(&stations(&path, &controls).unwrap()),
                    bits(&legacy_stations(&path, &controls).unwrap())
                );
            }
        }
    }
}
