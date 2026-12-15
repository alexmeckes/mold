//! Immutable section correspondence and open sections for bounded surface consumers.
//! Scalars are evaluated in f64; model planners own the checked ordinary boundary.
use crate::{
    Result, model,
    program::{Action, ProfileShape, Program, Scalar, failure},
};
use mesh_model::{Operation, profile_transition as transition, rail_surface as rail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileSampling {
    pub edge_intervals: Vec<u32>,
    pub seam_offset: u32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileHoleSampling {
    pub name: String,
    pub sampling: ProfileSampling,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourceTransitionSection {
    pub profile: String,
    pub origin: [Scalar; 3],
    pub axis_u: [Scalar; 3],
    pub axis_v: [Scalar; 3],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourcePathLoftStation {
    pub profile: String,
    pub distance: Scalar,
    pub rotation_degrees: Scalar,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ResourceOpenSweepStation {
    pub section: String,
    pub distance: Scalar,
    pub rotation_degrees: Scalar,
}
fn values<const N: usize>(v: &[Scalar; N], p: &Program) -> Result<[f64; N]> {
    let mut out = [0.; N];
    for (a, b) in out.iter_mut().zip(v) {
        *a = b.evaluate_f64(p)?;
    }
    Ok(out)
}
fn sin_cos(degrees: f64) -> (f64, f64) {
    match degrees.rem_euclid(360.) {
        0. => (0., 1.),
        90. => (1., 0.),
        180. => (0., -1.),
        270. => (-1., 0.),
        _ => degrees.to_radians().sin_cos(),
    }
}
fn shape(s: &ProfileShape, p: &Program) -> Result<Vec<[f64; 2]>> {
    let bad = || failure(None, "invalid authored profile shape or sampling bounds");
    let points = match s {
        ProfileShape::Superellipse {
            center,
            width,
            height,
            exponent,
            segments,
        } => model(mesh_model::profile::sample_superellipse(
            values(center, p)?,
            width.evaluate_f64(p)?,
            height.evaluate_f64(p)?,
            exponent.evaluate_f64(p)?,
            *segments,
        ))?,
        ProfileShape::Polygon { points } => {
            if !(3..=64).contains(&points.len()) {
                return Err(bad());
            }
            points.iter().map(|v| values(v, p)).collect::<Result<_>>()?
        }
        ProfileShape::Rectangle { center, size } => {
            let c = values(center, p)?;
            let z = values(size, p)?;
            if z.iter().any(|v| *v <= 0.) {
                return Err(bad());
            }
            [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]]
                .map(|v| [c[0] + v[0] * z[0] / 2., c[1] + v[1] * z[1] / 2.])
                .to_vec()
        }
        ProfileShape::Circle {
            center,
            radius,
            segments,
        } => radial(values(center, p)?, radius.evaluate_f64(p)?, *segments, 0.)?,
        ProfileShape::RegularPolygon {
            center,
            radius,
            sides,
            rotation_degrees,
        } => radial(
            values(center, p)?,
            radius.evaluate_f64(p)?,
            *sides,
            rotation_degrees.evaluate_f64(p)?,
        )?,
        ProfileShape::RoundedRectangle {
            center,
            size,
            radius,
            segments,
        } => {
            let c = values(center, p)?;
            let z = values(size, p)?;
            let r = radius.evaluate_f64(p)?;
            if r <= 0. || z.iter().any(|v| *v <= 2. * r) || !(1..=15).contains(segments) {
                return Err(bad());
            }
            let mut out = Vec::new();
            for (k, sign) in [[1., 1.], [-1., 1.], [-1., -1.], [1., -1.]]
                .into_iter()
                .enumerate()
            {
                for j in 0..=*segments {
                    let (sin, cos) =
                        sin_cos(90. * (k as f64 + f64::from(j) / f64::from(*segments)));
                    out.push([
                        c[0] + sign[0] * (z[0] / 2. - r) + r * cos,
                        c[1] + sign[1] * (z[1] / 2. - r) + r * sin,
                    ]);
                }
            }
            out
        }
        ProfileShape::Slot {
            center,
            length,
            width,
            segments,
        } => {
            let c = values(center, p)?;
            let l = length.evaluate_f64(p)?;
            let w = width.evaluate_f64(p)?;
            if w <= 0. || l <= w || !(2..=31).contains(segments) {
                return Err(bad());
            }
            let mut out = Vec::new();
            for k in 0..2 {
                for j in 0..=*segments {
                    let (sin, cos) =
                        sin_cos(-90. + 180. * (k as f64 + f64::from(j) / f64::from(*segments)));
                    out.push([
                        c[0] + if k == 0 { (l - w) / 2. } else { -(l - w) / 2. } + w / 2. * cos,
                        c[1] + w / 2. * sin,
                    ]);
                }
            }
            out
        }
    };
    if points.iter().flatten().any(|v| !v.is_finite()) {
        return Err(bad());
    }
    Ok(points)
}
fn radial(c: [f64; 2], r: f64, n: u32, rotation: f64) -> Result<Vec<[f64; 2]>> {
    if r <= 0. || !(3..=64).contains(&n) || rotation.abs() > 3600. {
        return Err(failure(None, "invalid authored radial profile"));
    }
    Ok((0..n)
        .map(|i| {
            let (s, cosa) = sin_cos(rotation + 360. * f64::from(i) / f64::from(n));
            [c[0] + r * cosa, c[1] + r * s]
        })
        .collect())
}
fn boundary(points: Vec<[f64; 2]>, sampling: &ProfileSampling) -> transition::TransitionLoop {
    transition::TransitionLoop {
        points,
        edge_intervals: sampling.edge_intervals.clone(),
        seam_offset: sampling.seam_offset,
    }
}
fn prepared(p: &Program, name: &str) -> Result<transition::TransitionProfile> {
    let action = &p
        .steps
        .iter()
        .find(|s| s.name == name)
        .ok_or_else(|| failure(Some(name), "unknown prepared profile"))?
        .action;
    let Action::ResampleProfile {
        profile,
        outer,
        holes,
    } = action
    else {
        return Err(failure(Some(name), "expected resampled profile resource"));
    };
    let Action::DefineProfile {
        outer: source,
        holes: source_holes,
    } = crate::program_resources::resolve(p, name, profile)?
    else {
        return Err(failure(
            Some(name),
            "resampling source must be a local profile definition",
        ));
    };
    if holes.len() != source_holes.len() || holes.len() > 16 {
        return Err(failure(
            Some(name),
            "resampling must name every profile hole exactly once",
        ));
    }
    let mut names = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for h in holes {
        if !names.insert(&h.name) {
            return Err(failure(Some(name), "duplicate resampling hole name"));
        }
        let source = source_holes
            .iter()
            .find(|x| x.name == h.name)
            .ok_or_else(|| failure(Some(name), "unknown resampling hole name"))?;
        out.push(transition::TransitionHole {
            name: h.name.clone(),
            boundary: boundary(shape(&source.shape, p)?, &h.sampling),
        });
    }
    let out = transition::TransitionProfile {
        outer: boundary(shape(source, p)?, outer),
        holes: out,
    };
    model(transition::resample(&out))?;
    Ok(out)
}
fn profile(p: &Program, consumer: &str, name: &str) -> Result<transition::TransitionProfile> {
    crate::program_resources::resolve(p, consumer, name)?;
    prepared(p, name)
}
fn section(p: &Program, consumer: &str, name: &str) -> Result<Vec<[f64; 2]>> {
    let Action::DefineOpenSection { points } =
        crate::program_resources::resolve(p, consumer, name)?
    else {
        return Err(failure(Some(consumer), "expected open section resource"));
    };
    checked_section(points, p)
}
fn checked_section(points: &[[Scalar; 2]], p: &Program) -> Result<Vec<[f64; 2]>> {
    if !(2..=64).contains(&points.len()) {
        return Err(failure(None, "open section requires 2..64 points"));
    }
    let points = points
        .iter()
        .map(|v| values(v, p))
        .collect::<Result<Vec<_>>>()?;
    // Validate the independent authored and ordinary represented section domains.
    for lowered in [false, true] {
        let q = points
            .iter()
            .map(|v| {
                let mut checked = *v;
                if lowered {
                    for value in &mut checked {
                        *value = f64::from(Scalar::Literal(*value).evaluate(p)?);
                    }
                }
                Ok(checked)
            })
            .collect::<Result<Vec<_>>>()?;
        model(mesh_model::authored_path::validate(
            &mesh_model::authored_path::Path {
                points: q.iter().map(|v| [v[0], v[1], 0.]).collect(),
            },
        ))?;
    }
    Ok(points)
}
pub(crate) fn validate_definition(p: &Program, name: &str) -> Result<()> {
    let action = &p
        .steps
        .iter()
        .find(|s| s.name == name)
        .ok_or_else(|| failure(Some(name), "unknown surface resource"))?
        .action;
    match action {
        Action::ResampleProfile { .. } => {
            prepared(p, name)?;
        }
        Action::DefineOpenSection { points } => {
            checked_section(points, p)?;
        }
        _ => return Err(failure(Some(name), "expected surface resource definition")),
    }
    Ok(())
}
pub(crate) fn consumer(p: &Program, name: &str, action: &Action) -> Result<Option<Operation>> {
    Ok(Some(match action {
        Action::ProfileTransitionResources { sections, material } => {
            if !(2..=32).contains(&sections.len()) {
                return Err(failure(Some(name), "transition requires 2..32 sections"));
            }
            Operation::ProfileTransition {
                sections: sections
                    .iter()
                    .map(|s| {
                        Ok(transition::TransitionSection {
                            profile: profile(p, name, &s.profile)?,
                            origin: values(&s.origin, p)?,
                            axis_u: values(&s.axis_u, p)?,
                            axis_v: values(&s.axis_v, p)?,
                        })
                    })
                    .collect::<Result<_>>()?,
                material: *material,
            }
        }
        Action::PathLoftResources {
            path,
            initial_up,
            stations,
            material,
        } => {
            if !(2..=32).contains(&stations.len()) {
                return Err(failure(Some(name), "path loft requires 2..32 stations"));
            }
            Operation::PathLoft {
                params: transition::PathLoftParams {
                    path: crate::program_paths::resolve(p, name, path)?.points,
                    initial_up: values(initial_up, p)?,
                    stations: stations
                        .iter()
                        .map(|s| {
                            Ok(transition::PathLoftStation {
                                profile: profile(p, name, &s.profile)?,
                                distance: s.distance.evaluate_f64(p)?,
                                rotation_degrees: s.rotation_degrees.evaluate_f64(p)?,
                            })
                        })
                        .collect::<Result<_>>()?,
                },
                material: *material,
            }
        }
        Action::VariableOpenSweepResources {
            path,
            initial_up,
            stations,
            topology,
            material,
        } => {
            if !(2..=32).contains(&stations.len()) {
                return Err(failure(
                    Some(name),
                    "variable open sweep requires 2..32 stations",
                ));
            }
            Operation::VariableOpenSweep {
                params: mesh_model::VariableOpenSweepParams {
                    path: crate::program_paths::resolve(p, name, path)?.points,
                    initial_up: values(initial_up, p)?,
                    stations: stations
                        .iter()
                        .map(|s| {
                            Ok(mesh_model::OpenSweepStation {
                                section: section(p, name, &s.section)?,
                                distance: s.distance.evaluate_f64(p)?,
                                rotation_degrees: s.rotation_degrees.evaluate_f64(p)?,
                            })
                        })
                        .collect::<Result<_>>()?,
                    topology: *topology,
                    material: *material,
                },
            }
        }
        Action::TwoRailSweepResources {
            left_rail,
            right_rail,
            stations,
            section: section_name,
            topology,
            material,
        } => {
            if !(2..=64).contains(&stations.len()) {
                return Err(failure(
                    Some(name),
                    "two rail sweep requires 2..64 stations",
                ));
            }
            Operation::TwoRailSweep {
                params: rail::TwoRailSweepParams {
                    left_rail: crate::program_paths::resolve(p, name, left_rail)?.points,
                    right_rail: crate::program_paths::resolve(p, name, right_rail)?.points,
                    stations: stations
                        .iter()
                        .map(|v| values(v, p))
                        .collect::<Result<_>>()?,
                    section: section(p, name, section_name)?,
                    topology: *topology,
                    material: *material,
                },
            }
        }
        Action::OpenSectionSweepResources {
            path,
            section: section_name,
            initial_up,
            topology,
            material,
        } => Operation::OpenSectionSweep {
            params: rail::OpenSectionSweepParams {
                path: crate::program_paths::resolve(p, name, path)?.points,
                section: section(p, name, section_name)?,
                initial_up: values(initial_up, p)?,
                topology: *topology,
                material: *material,
            },
        },
        _ => return Ok(None),
    }))
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PreparedProfileLoop {
    pub name: String,
    pub points: Vec<[f64; 2]>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ProfileReport {
    pub source: transition::TransitionProfile,
    pub loops: Vec<PreparedProfileLoop>,
}
pub(crate) fn lower_profile(p: &Program, name: &str) -> Result<mesh_model::Profile> {
    model(transition::resample(&prepared(p, name)?))
}
impl Program {
    pub fn inspect_profile(&self, name: &str) -> Result<ProfileReport> {
        self.validate()?;
        let source = match &self
            .steps
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| failure(Some(name), "unknown profile resource"))?
            .action
        {
            Action::DefineProfile { outer, holes } => {
                let default_boundary =
                    |shape_: &ProfileShape| -> Result<transition::TransitionLoop> {
                        let points = shape(shape_, self)?;
                        Ok(transition::TransitionLoop {
                            edge_intervals: vec![1; points.len()],
                            points,
                            seam_offset: 0,
                        })
                    };
                let profile = transition::TransitionProfile {
                    outer: default_boundary(outer)?,
                    holes: holes
                        .iter()
                        .map(|h| {
                            Ok(transition::TransitionHole {
                                name: h.name.clone(),
                                boundary: default_boundary(&h.shape)?,
                            })
                        })
                        .collect::<Result<_>>()?,
                };
                model(transition::resample(&profile))?;
                profile
            }
            Action::ResampleProfile { .. } => prepared(self, name)?,
            _ => return Err(failure(Some(name), "expected profile resource")),
        };
        let loops = model(transition::sampled_loops(&source))?
            .into_iter()
            .map(|(name, points)| PreparedProfileLoop { name, points })
            .collect();
        Ok(ProfileReport { source, loops })
    }

    /// Read-only authored f64 correspondence recipe, independently validated at the ordinary boundary.
    pub fn inspect_prepared_profile(&self, name: &str) -> Result<transition::TransitionProfile> {
        self.validate()?;
        prepared(self, name)
    }
    /// Read-only authored f64 open section.
    pub fn inspect_open_section(&self, name: &str) -> Result<Vec<[f64; 2]>> {
        self.validate()?;
        match &self
            .steps
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| failure(Some(name), "unknown section"))?
            .action
        {
            Action::DefineOpenSection { points } => checked_section(points, self),
            _ => Err(failure(Some(name), "expected open section resource")),
        }
    }
}
