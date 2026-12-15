//! Immutable named sampled paths; authoring arithmetic stays f64.
use crate::{
    Result, model,
    program::{Action, Program, Scalar, failure},
};
use mesh_model::authored_path::{self as geometry, Path};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PathJoin {
    Miter { limit: Scalar },
    Bevel,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PathEnd {
    Butt,
    Extend { start: Scalar, end: Scalar },
}

/// Source-authored endpoint directions; never inferred from sampled chords.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EndpointFrames {
    AnalyticArc,
}
/// All ring directions from an explicitly bound authored source; never inferred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StationFrames {
    AnalyticClothoid,
    AnalyticArc,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PathEdit {
    Simplify {
        max_deviation: Scalar,
        max_stations: u32,
        #[serde(default)]
        preserve_endpoint_chords: bool,
    },
    Trim {
        start: Scalar,
        end: Scalar,
    },
    Split {
        distance: Scalar,
        side: crate::program_resources::CurveSplitSide,
    },
    Offset {
        normal: [Scalar; 3],
        distance: Scalar,
        join: PathJoin,
        end: PathEnd,
    },
    Fillet {
        normal: [Scalar; 3],
        radius: Scalar,
        intervals: u32,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PathDeformResource {
    pub anchor: [Scalar; 3],
    pub source_forward: [Scalar; 3],
    pub source_up: [Scalar; 3],
    pub target_up: [Scalar; 3],
    pub source_domain: [Scalar; 2],
    pub length_policy: mesh_model::path_deform::PathLengthPolicy,
}
/// Explicit source distance law; omitted requests retain legacy sampled chords.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum PathParameterization {
    IdealClothoidArclength,
    IdealArcArclength,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PathReport {
    pub points: Vec<[f64; 3]>,
    pub length: f64,
    pub samples: Vec<geometry::Station>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameterization: Option<PathParameterization>,
}
fn values<const N: usize>(v: &[Scalar; N], p: &Program) -> Result<[f64; N]> {
    let mut out = [0.; N];
    for (a, b) in out.iter_mut().zip(v) {
        *a = b.evaluate_f64(p)?;
    }
    Ok(out)
}
/// One Scalar extraction path shared by ordinary and embedded asset inspection.
pub(crate) fn direct_clothoid_sampler(
    p: &Program,
    name: &str,
) -> Result<mesh_model::clothoid::Sampler> {
    let action = &p
        .steps
        .iter()
        .find(|s| s.name == name)
        .ok_or_else(|| failure(Some(name), "unknown path resource"))?
        .action;
    clothoid_sampler_for_action(p, action)
}
pub(crate) fn clothoid_sampler_for_action(
    p: &Program,
    action: &Action,
) -> Result<mesh_model::clothoid::Sampler> {
    let Action::DefineClothoid {
        start,
        start_direction,
        normal,
        length,
        start_curvature,
        end_curvature,
        segments,
    } = action
    else {
        return Err(failure(
            None,
            "ideal_clothoid_arclength requires direct same-scope define_clothoid; derived, joined, sampled and other sources are unsupported",
        ));
    };
    model(mesh_model::clothoid::Sampler::new(
        values(start, p)?,
        values(start_direction, p)?,
        values(normal, p)?,
        length.evaluate_f64(p)?,
        start_curvature.evaluate_f64(p)?,
        end_curvature.evaluate_f64(p)?,
        *segments,
    ))
}
pub(crate) fn resolve(p: &Program, consumer: &str, name: &str) -> Result<Path> {
    crate::program_resources::resolve(p, consumer, name)?;
    authored(p, name, 0, &mut 4096)
}
fn authored(p: &Program, name: &str, depth: usize, work: &mut usize) -> Result<Path> {
    if *work == 0 {
        return Err(failure(
            Some(name),
            "path resolution exceeds 4096 definition visits",
        ));
    }
    *work -= 1;
    if depth > 128 {
        return Err(failure(Some(name), "path derivation exceeds depth bound"));
    }
    let action = &p
        .steps
        .iter()
        .find(|s| s.name == name)
        .ok_or_else(|| failure(Some(name), "unknown path resource"))?
        .action;
    let mut dependency = |source: &str| -> Result<Path> {
        crate::program_resources::resolve(p, name, source)?;
        authored(p, source, depth + 1, work)
    };
    let out = match action {
        Action::DefineClothoid {
            start,
            start_direction,
            normal,
            length,
            start_curvature,
            end_curvature,
            segments,
        } => model(mesh_model::clothoid::path(
            values(start, p)?,
            values(start_direction, p)?,
            values(normal, p)?,
            length.evaluate_f64(p)?,
            start_curvature.evaluate_f64(p)?,
            end_curvature.evaluate_f64(p)?,
            *segments,
        ))?,
        Action::DefineCatenary {
            start,
            end,
            gravity_direction,
            length,
            segments,
            max_chord_deficit,
        } => model(mesh_model::catenary::path(
            values(start, p)?,
            values(end, p)?,
            values(gravity_direction, p)?,
            length.evaluate_f64(p)?,
            *segments,
            max_chord_deficit.evaluate_f64(p)?,
        ))?,
        Action::DefineArc {
            center,
            normal,
            start_direction,
            radius,
            sweep_degrees,
            segments_per_quarter,
        } => model(geometry::circular_arc(
            values(center, p)?,
            values(normal, p)?,
            values(start_direction, p)?,
            radius.evaluate_f64(p)?,
            sweep_degrees.evaluate_f64(p)?,
            *segments_per_quarter,
        ))?,
        Action::DefineHelix {
            radius,
            pitch,
            turns,
            segments_per_turn,
            left_handed,
            origin,
        } => model(geometry::helix_at_origin(
            radius.evaluate_f64(p)?,
            pitch.evaluate_f64(p)?,
            turns.evaluate_f64(p)?,
            *segments_per_turn,
            *left_handed,
            values(origin, p)?,
        ))?,
        Action::DefinePath { points } => {
            if !(2..=513).contains(&points.len()) {
                return Err(failure(Some(name), "path requires 2..513 stations"));
            }
            Path {
                points: points.iter().map(|v| values(v, p)).collect::<Result<_>>()?,
            }
        }
        Action::SampleCurvePath { curve } => {
            crate::program_resources::resolve(p, name, curve)?;
            let (spans, closed) = crate::program_resources::authored(p, curve, 0)?;
            if closed {
                return Err(failure(
                    Some(name),
                    "sampled open path requires an open cubic curve",
                ));
            }
            Path {
                points: crate::program_resources::sample_authored(&spans, false)?
                    .samples
                    .into_iter()
                    .map(|s| s.position)
                    .collect(),
            }
        }
        Action::JoinPaths { first, second } => {
            model(geometry::join(&dependency(first)?, &dependency(second)?))?
        }
        Action::DerivePath { path, edit } => {
            let source = dependency(path)?;
            match edit {
                PathEdit::Simplify {
                    max_deviation,
                    max_stations,
                    preserve_endpoint_chords,
                } => {
                    let tolerance = max_deviation.evaluate_f64(p)?;
                    let simplified = model(geometry::simplify(
                        &source,
                        tolerance,
                        *max_stations,
                        *preserve_endpoint_chords,
                    ))?;
                    let represented = Path {
                        points: simplified
                            .points
                            .iter()
                            .map(|v| {
                                crate::program::values(&v.map(Scalar::Literal), p)
                                    .map(|v| v.map(f64::from))
                            })
                            .collect::<Result<_>>()?,
                    };
                    // Check the original f64 source directly against publication,
                    // while both paths are available; never re-resolve the source.
                    model(geometry::validate_simplified_representation(
                        &source,
                        &simplified,
                        &represented,
                        tolerance,
                    ))?;
                    simplified
                }
                PathEdit::Trim { start, end } => model(geometry::trim(
                    &source,
                    start.evaluate_f64(p)?,
                    end.evaluate_f64(p)?,
                ))?,
                PathEdit::Split { distance, side } => {
                    let (a, b) = model(geometry::split(&source, distance.evaluate_f64(p)?))?;
                    match side {
                        crate::program_resources::CurveSplitSide::Before => a,
                        crate::program_resources::CurveSplitSide::After => b,
                    }
                }
                PathEdit::Offset {
                    normal,
                    distance,
                    join,
                    end,
                } => {
                    let join = match join {
                        PathJoin::Miter { limit } => geometry::Join::Miter {
                            limit: limit.evaluate_f64(p)?,
                        },
                        PathJoin::Bevel => geometry::Join::Bevel,
                    };
                    let end = match end {
                        PathEnd::Butt => geometry::End::Butt,
                        PathEnd::Extend { start, end } => geometry::End::Extend {
                            start: start.evaluate_f64(p)?,
                            end: end.evaluate_f64(p)?,
                        },
                    };
                    model(geometry::offset(
                        &source,
                        values(normal, p)?,
                        distance.evaluate_f64(p)?,
                        join,
                        end,
                    ))?
                }
                PathEdit::Fillet {
                    normal,
                    radius,
                    intervals,
                } => model(geometry::fillet(
                    &source,
                    values(normal, p)?,
                    radius.evaluate_f64(p)?,
                    *intervals,
                ))?,
            }
        }
        _ => return Err(failure(Some(name), "expected sampled path definition")),
    };
    model(geometry::validate(&out))?;
    Ok(out)
}
pub(crate) fn validate_definition(p: &Program, name: &str) -> Result<()> {
    let path = authored(p, name, 0, &mut 4096)?;
    let lowered = Path {
        points: path
            .points
            .iter()
            .map(|v| crate::program::values(&v.map(Scalar::Literal), p).map(|v| v.map(f64::from)))
            .collect::<Result<_>>()?,
    };
    if let Some(Action::DefineHelix { radius, pitch, .. }) = p
        .steps
        .iter()
        .find(|step| step.name == name)
        .map(|step| &step.action)
    {
        // Generic chord validity alone can admit a coil with flattened Z
        // stations, or a distorted radius when placed far from the origin.
        let radius_error = 2e-6 * radius.evaluate_f64(p)?;
        let height_error = 2e-6 * pitch.evaluate_f64(p)?;
        let unresolved = path.points.iter().zip(&lowered.points).any(|(a, b)| {
            (a[0] - b[0]).hypot(a[1] - b[1]) > radius_error || (a[2] - b[2]).abs() > height_error
        }) || lowered
            .points
            .windows(2)
            .any(|pair| pair[0][2] >= pair[1][2] || pair[0][..2] == pair[1][..2]);
        if unresolved {
            return Err(failure(
                Some(name),
                "helix radius or rise is unresolved in ordinary mesh coordinates",
            ));
        }
    }
    if let Some(Action::DefineArc { radius, .. }) = p
        .steps
        .iter()
        .find(|step| step.name == name)
        .map(|step| &step.action)
    {
        // Preserve the local radius and every represented chord direction,
        // including tiny transverse motion on shallow arcs at large offsets.
        let norm = |v: [f64; 3]| v[0].hypot(v[1]).hypot(v[2]);
        let radius_error = 2e-6 * radius.evaluate_f64(p)?;
        let unresolved = path
            .points
            .iter()
            .zip(&lowered.points)
            .any(|(a, b)| norm(std::array::from_fn(|i| a[i] - b[i])) > radius_error)
            || path
                .points
                .windows(2)
                .zip(lowered.points.windows(2))
                .any(|(a, b)| {
                    let chord: [f64; 3] = std::array::from_fn(|i| a[1][i] - a[0][i]);
                    let represented: [f64; 3] = std::array::from_fn(|i| b[1][i] - b[0][i]);
                    let error: [f64; 3] = std::array::from_fn(|i| chord[i] - represented[i]);
                    norm(error) > 2e-5 * norm(chord)
                        || chord
                            .iter()
                            .zip(represented)
                            .map(|(a, b)| a * b)
                            .sum::<f64>()
                            <= 0.
                });
        if unresolved {
            return Err(failure(
                Some(name),
                "circular arc radius or transverse motion is unresolved in ordinary mesh coordinates",
            ));
        }
    }
    if let Some(Action::DefineCatenary {
        start,
        end,
        gravity_direction,
        length,
        max_chord_deficit,
        ..
    }) = p
        .steps
        .iter()
        .find(|step| step.name == name)
        .map(|step| &step.action)
    {
        model(mesh_model::catenary::validate_ordinary(
            &path,
            &lowered,
            values(start, p)?,
            values(end, p)?,
            values(gravity_direction, p)?,
            length.evaluate_f64(p)?,
            max_chord_deficit.evaluate_f64(p)?,
        ))?;
    }
    if let Some(Action::DefineClothoid {
        start,
        start_direction,
        normal,
        length,
        start_curvature,
        end_curvature,
        ..
    }) = p.steps.iter().find(|s| s.name == name).map(|s| &s.action)
    {
        model(mesh_model::clothoid::validate_ordinary(
            &path,
            &lowered,
            values(start, p)?,
            values(start_direction, p)?,
            values(normal, p)?,
            length.evaluate_f64(p)?,
            start_curvature.evaluate_f64(p)?,
            end_curvature.evaluate_f64(p)?,
        ))?;
    }
    model(geometry::validate(&lowered))?;
    Ok(())
}
impl Program {
    /// Read-only physical-distance inspection of a bounded sampled path.
    pub fn inspect_path(&self, name: &str, distances: &[f64]) -> Result<PathReport> {
        self.inspect_path_with_parameterization(name, distances, None)
    }

    /// Read either legacy sampled distances or explicit direct-source ideal distances.
    pub fn inspect_path_with_parameterization(
        &self,
        name: &str,
        distances: &[f64],
        parameterization: Option<PathParameterization>,
    ) -> Result<PathReport> {
        self.validate()?;
        if distances.len() > 513 {
            return Err(failure(Some(name), "path inspection exceeds 513 distances"));
        }
        if let Some(PathParameterization::IdealArcArclength) = parameterization {
            let action = &self
                .steps
                .iter()
                .find(|s| s.name == name)
                .ok_or_else(|| failure(Some(name), "unknown path resource"))?
                .action;
            let Action::DefineArc {
                center,
                normal,
                start_direction,
                radius,
                sweep_degrees,
                segments_per_quarter,
            } = action
            else {
                return Err(failure(
                    Some(name),
                    "ideal_arc_arclength requires direct same-scope define_arc; derived, joined, sampled and other sources are unsupported",
                ));
            };
            let sampler = model(geometry::CircularArcSampler::new(
                values(center, self)?,
                values(normal, self)?,
                values(start_direction, self)?,
                radius.evaluate_f64(self)?,
                sweep_degrees.evaluate_f64(self)?,
                *segments_per_quarter,
            ))?;
            let samples = distances
                .iter()
                .map(|d| model(sampler.sample(*d)))
                .collect::<Result<_>>()?;
            return Ok(PathReport {
                points: sampler.points().to_vec(),
                length: sampler.length(),
                samples,
                parameterization,
            });
        }
        if let Some(PathParameterization::IdealClothoidArclength) = parameterization {
            let sampler = direct_clothoid_sampler(self, name)?;
            // Sampler requires sorted queries; preserve arbitrary caller order and duplicates.
            let mut order: Vec<usize> = (0..distances.len()).collect();
            order.sort_by(|&a, &b| distances[a].total_cmp(&distances[b]));
            let sorted: Vec<f64> = order.iter().map(|&i| distances[i]).collect();
            let mut samples = model(sampler.evaluate_many(&sorted))?;
            let original = samples.clone();
            for (sample, &index) in original.into_iter().zip(&order) {
                samples[index] = sample;
            }
            return Ok(PathReport {
                points: sampler.points().to_vec(),
                length: sampler.length(),
                samples,
                parameterization,
            });
        }
        let path = authored(self, name, 0, &mut 4096)?;
        let validated = model(geometry::ValidatedPath::new(&path))?;
        let length = validated.length();
        let samples = distances
            .iter()
            .map(|d| model(validated.sample(*d)))
            .collect::<Result<_>>()?;
        Ok(PathReport {
            points: path.points,
            length,
            samples,
            parameterization: None,
        })
    }
}
pub(crate) fn compile_deform(
    p: &Program,
    consumer: &str,
    path: &str,
    params: &PathDeformResource,
) -> Result<crate::SelectionOperation> {
    Ok(crate::SelectionOperation::PathDeform {
        params: mesh_model::path_deform::PathDeformParams {
            path: resolve(p, consumer, path)?.points,
            anchor: values(&params.anchor, p)?,
            source_forward: values(&params.source_forward, p)?,
            source_up: values(&params.source_up, p)?,
            target_up: values(&params.target_up, p)?,
            source_domain: values(&params.source_domain, p)?,
            length_policy: params.length_policy,
        },
    })
}
pub(crate) fn compile_repeat(
    p: &Program,
    consumer: &str,
    path: &str,
    params: &crate::program_resources::CurveRepeatResource,
) -> Result<crate::SelectionOperation> {
    let path = resolve(p, consumer, path)?
        .points
        .into_iter()
        .map(|v| v.map(Scalar::Literal))
        .collect();
    let legacy = crate::program_detail::CurveRepeat {
        path,
        distribution: params.distribution.clone(),
        start_margin: params.start_margin.clone(),
        end_margin: params.end_margin.clone(),
        anchor: params.anchor.clone(),
        source_forward: params.source_forward.clone(),
        source_up: params.source_up.clone(),
        orientation: params.orientation.clone(),
        keep_original: params.keep_original,
    };
    Ok(crate::SelectionOperation::CurveRepeat {
        params: legacy.compile(p)?,
    })
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn sweep(
    consumer: &str,
    p: &Program,
    path: &str,
    profile: &str,
    up: &[Scalar; 3],
    endpoint_frames: Option<EndpointFrames>,
    station_frames: Option<StationFrames>,
    start_tangent: Option<&[Scalar; 3]>,
    end_tangent: Option<&[Scalar; 3]>,
    capped: bool,
    material: u32,
) -> Result<mesh_model::Operation> {
    if !capped {
        return Err(failure(
            Some(consumer),
            "sampled path sweep requires capped: true",
        ));
    }
    let mut analytic_arc_path = None;
    let station_tangents = if let Some(StationFrames::AnalyticClothoid) = station_frames {
        if endpoint_frames.is_some() || start_tangent.is_some() || end_tangent.is_some() {
            return Err(failure(
                Some(consumer),
                "analytic_clothoid station_frames cannot be combined with endpoint_frames or explicit endpoint tangents",
            ));
        }
        let definition = crate::program_resources::resolve(p, consumer, path)?;
        let Action::DefineClothoid {
            start,
            start_direction,
            normal,
            length,
            start_curvature,
            end_curvature,
            segments,
        } = definition
        else {
            return Err(failure(
                Some(consumer),
                "analytic_clothoid station_frames requires a directly referenced define_clothoid in the same scope; derived, joined, sampled and other paths are unsupported",
            ));
        };
        // Ordinary authored-path preflight remains independent and unchanged.
        // This computes directions only from that exact direct source definition.
        Some(
            model(mesh_model::clothoid::station_tangents(
                values(start, p)?,
                values(start_direction, p)?,
                values(normal, p)?,
                length.evaluate_f64(p)?,
                start_curvature.evaluate_f64(p)?,
                end_curvature.evaluate_f64(p)?,
                *segments,
            ))?
            .into_iter()
            .map(|axis| crate::program::values(&axis.map(Scalar::Literal), p))
            .collect::<Result<Vec<_>>>()?,
        )
    } else if let Some(StationFrames::AnalyticArc) = station_frames {
        if endpoint_frames.is_some() || start_tangent.is_some() || end_tangent.is_some() {
            return Err(failure(
                Some(consumer),
                "analytic_arc station_frames cannot be combined with endpoint_frames or explicit endpoint tangents",
            ));
        }
        let definition = crate::program_resources::resolve(p, consumer, path)?;
        let Action::DefineArc {
            center,
            normal,
            start_direction,
            radius,
            sweep_degrees,
            segments_per_quarter,
        } = definition
        else {
            return Err(failure(
                Some(consumer),
                "analytic_arc station_frames requires a directly referenced define_arc in the same scope; derived, joined, sampled and other paths are unsupported",
            ));
        };
        let sampler = model(geometry::CircularArcSampler::new(
            values(center, p)?,
            values(normal, p)?,
            values(start_direction, p)?,
            radius.evaluate_f64(p)?,
            sweep_degrees.evaluate_f64(p)?,
            *segments_per_quarter,
        ))?;
        let (sampled, axes) = model(sampler.into_path_and_tangents())?;
        analytic_arc_path = Some(sampled);
        Some(
            axes.into_iter()
                .map(|axis| crate::program::values(&axis.map(Scalar::Literal), p))
                .collect::<Result<Vec<_>>>()?,
        )
    } else {
        None
    };
    let (sampled, start_tangent, end_tangent) = match endpoint_frames {
        Some(EndpointFrames::AnalyticArc) => {
            if start_tangent.is_some() || end_tangent.is_some() {
                return Err(failure(
                    Some(consumer),
                    "analytic_arc endpoint_frames cannot be combined with explicit start_tangent or end_tangent",
                ));
            }
            // Preserve lexical scope and earlier-definition rules. The program's
            // normal definition preflight still checks authored and lowered arc
            // precision; this source sampler reuses its exact validated frame.
            let definition = crate::program_resources::resolve(p, consumer, path)?;
            let Action::DefineArc {
                center,
                normal,
                start_direction,
                radius,
                sweep_degrees,
                segments_per_quarter,
            } = definition
            else {
                return Err(failure(
                    Some(consumer),
                    "analytic_arc endpoint_frames requires a directly referenced define_arc in the same scope; derived, joined, sampled and other paths are unsupported",
                ));
            };
            let arc = model(geometry::circular_arc_with_tangents(
                values(center, p)?,
                values(normal, p)?,
                values(start_direction, p)?,
                radius.evaluate_f64(p)?,
                sweep_degrees.evaluate_f64(p)?,
                *segments_per_quarter,
            ))?;
            let start = crate::program::values(&arc.start_tangent.map(Scalar::Literal), p)?;
            let end = crate::program::values(&arc.end_tangent.map(Scalar::Literal), p)?;
            (arc.path, Some(start), Some(end))
        }
        None => (
            match analytic_arc_path {
                Some(path) => path,
                None => resolve(p, consumer, path)?,
            },
            start_tangent
                .map(|v| crate::program::values(v, p))
                .transpose()?,
            end_tangent
                .map(|v| crate::program::values(v, p))
                .transpose()?,
        ),
    };
    let path = sampled
        .points
        .into_iter()
        .map(|point| crate::program::values(&point.map(Scalar::Literal), p))
        .collect::<Result<_>>()?;
    Ok(mesh_model::Operation::OpenPathSweep {
        profile: crate::program_resources::resolve_profile(p, consumer, profile)?,
        path,
        initial_up: crate::program::values(up, p)?,
        start_tangent,
        end_tangent,
        station_tangents,
        twist_degrees: 0.,
        material,
    })
}
