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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PathEdit {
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PathReport {
    pub points: Vec<[f64; 3]>,
    pub length: f64,
    pub samples: Vec<geometry::Station>,
}
fn values<const N: usize>(v: &[Scalar; N], p: &Program) -> Result<[f64; N]> {
    let mut out = [0.; N];
    for (a, b) in out.iter_mut().zip(v) {
        *a = b.evaluate_f64(p)?;
    }
    Ok(out)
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
            .into_iter()
            .map(|v| crate::program::values(&v.map(Scalar::Literal), p).map(|v| v.map(f64::from)))
            .collect::<Result<_>>()?,
    };
    model(geometry::validate(&lowered))?;
    Ok(())
}
impl Program {
    /// Read-only physical-distance inspection of a bounded sampled path.
    pub fn inspect_path(&self, name: &str, distances: &[f64]) -> Result<PathReport> {
        self.validate()?;
        if distances.len() > 513 {
            return Err(failure(Some(name), "path inspection exceeds 513 distances"));
        }
        let path = authored(self, name, 0, &mut 4096)?;
        let length = model(geometry::validate(&path))?;
        let samples = distances
            .iter()
            .map(|d| model(geometry::sample(&path, *d)))
            .collect::<Result<_>>()?;
        Ok(PathReport {
            points: path.points,
            length,
            samples,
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
    capped: bool,
    material: u32,
) -> Result<mesh_model::Operation> {
    if !capped {
        return Err(failure(
            Some(consumer),
            "sampled path sweep requires capped: true",
        ));
    }
    let path = resolve(p, consumer, path)?
        .points
        .into_iter()
        .map(|point| crate::program::values(&point.map(Scalar::Literal), p))
        .collect::<Result<_>>()?;
    Ok(mesh_model::Operation::OpenPathSweep {
        profile: crate::program_resources::resolve_profile(p, consumer, profile)?,
        path,
        initial_up: crate::program::values(up, p)?,
        twist_degrees: 0.,
        material,
    })
}
