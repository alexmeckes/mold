//! Lossless route controls and independently resolved semantic anchors.
use crate::program_connected_bevel::{Pole, Terminated};
use crate::program_controlled_bevel::{Controlled, EndControl, WidthControl};
use crate::{
    Content, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ending<T, S> {
    pub length: S,
    pub poles: Vec<Pole<T, S>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T, S: Default> {
    pub width: WidthControl<T, S>,
    pub profile: Vec<[S; 2]>,
    #[serde(default)]
    pub corner_support: Vec<S>,
    #[serde(default)]
    pub pole_offset: usize,
    #[serde(default)]
    pub corner_bias: S,
    pub start: Option<Ending<T, S>>,
    pub end: Option<Ending<T, S>>,
}

pub type SelectionParams = Params<String, f64>;
pub type ProgramParams = Params<Target, Scalar>;

impl<T: Clone, S: Clone + Default> Params<T, S> {
    // Reuse width/profile compilation and semantic station binding. Route endings
    // are handled separately, so the controlled-bevel adapter always uses caps.
    fn controlled_adapter(&self) -> Controlled<T, S> {
        Controlled {
            width: self.width.clone(),
            profile: self.profile.clone(),
            ends: EndControl::Capped,
        }
    }
    // Reuse termination-length/pole handling without making the route a terminated
    // chain. The first profile coefficient fills unused width/absent-end fields;
    // keep this authored scalar so compilation retains its existing error ordering.
    // compile/resolve validate the profile before calling this adapter; bind receives
    // controls that have already compiled successfully.
    fn terminated_adapter(&self) -> Terminated<T, S> {
        let placeholder = &self.profile[0][0];
        Terminated {
            width: placeholder.clone(),
            profile: self.profile.clone(),
            start_length: self
                .start
                .as_ref()
                .map(|ending| ending.length.clone())
                .unwrap_or_else(|| placeholder.clone()),
            end_length: self
                .end
                .as_ref()
                .map(|ending| ending.length.clone())
                .unwrap_or_else(|| placeholder.clone()),
            start_poles: self
                .start
                .as_ref()
                .map(|ending| ending.poles.clone())
                .unwrap_or_default(),
            end_poles: self
                .end
                .as_ref()
                .map(|ending| ending.poles.clone())
                .unwrap_or_default(),
        }
    }
}

impl ProgramParams {
    pub(crate) fn compile(&self, program: &Program) -> Result<SelectionParams> {
        if !(3..=17).contains(&self.profile.len())
            || self.profile.len().is_multiple_of(2)
            || self.corner_support.len() > 8
        {
            return Err(failure(
                None,
                "quad route requires odd 3..17 profile samples and at most eight support fractions",
            ));
        }
        let controlled = self.controlled_adapter().compile(program)?;
        let terminated = self.terminated_adapter().compile(program)?;
        Ok(SelectionParams {
            width: controlled.width,
            profile: controlled.profile,
            corner_support: self
                .corner_support
                .iter()
                .map(|v| v.evaluate_f64(program))
                .collect::<Result<_>>()?,
            pole_offset: self.pole_offset,
            corner_bias: self.corner_bias.evaluate_f64(program)?,
            start: self.start.as_ref().map(|_| Ending {
                length: terminated.start_length,
                poles: terminated.start_poles,
            }),
            end: self.end.as_ref().map(|_| Ending {
                length: terminated.end_length,
                poles: terminated.end_poles,
            }),
        })
    }
}

impl SelectionParams {
    pub(crate) fn resolve(
        &self,
        content: &Content,
    ) -> Result<mesh_model::quad_bevel_route::Params> {
        if !(3..=17).contains(&self.profile.len()) || self.profile.len().is_multiple_of(2) {
            return Err(crate::DocumentError::Invalid(
                "route requires odd 3..17 profile samples".into(),
            ));
        }
        let controlled = self.controlled_adapter().resolve(content)?;
        let terminated = self.terminated_adapter().resolve(content)?;
        Ok(mesh_model::quad_bevel_route::Params {
            width: controlled.width,
            profile: controlled.profile,
            corner_support: self.corner_support.clone(),
            pole_offset: self.pole_offset,
            corner_bias: self.corner_bias,
            start: self
                .start
                .as_ref()
                .map(|_| mesh_model::quad_bevel_route_controls::Ending {
                    length: terminated.start_length,
                    poles: terminated.start_poles,
                }),
            end: self
                .end
                .as_ref()
                .map(|_| mesh_model::quad_bevel_route_controls::Ending {
                    length: terminated.end_length,
                    poles: terminated.end_poles,
                }),
        })
    }
}

pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if matches!(edit, Edit::BevelQuadRoute { .. })
        && (target.entity_kind != crate::EntityKind::Edge
            || target.min_count < 2
            || target.max_count > 64)
    {
        return Err(failure(
            None,
            "quad bevel routes require count-checked 2..64 edges",
        ));
    }
    Ok(())
}

pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    let mut out = vec![];
    if let Edit::BevelQuadRoute { params } = edit {
        if let WidthControl::Stations { stations, .. } = &params.width {
            for station in stations {
                if let crate::program_controlled_bevel::StationAnchor::Vertex { vertex } =
                    &station.anchor
                {
                    out.push(vertex);
                }
            }
        }
        for ending in params.start.iter().chain(params.end.iter()) {
            for pole in &ending.poles {
                if let Pole::Vertex { vertex } = pole {
                    out.push(vertex);
                }
            }
        }
        for target in &out {
            if target.entity_kind != crate::EntityKind::Vertex
                || target.min_count != 1
                || target.max_count != 1
            {
                return Err(failure(
                    None,
                    "route anchors require exactly-one-vertex targets",
                ));
            }
        }
    }
    Ok(out)
}

pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    content: &mut Content,
    step: &str,
) -> Result<()> {
    if let (Edit::BevelQuadRoute { params }, SelectionOperation::BevelQuadRoute { params: out }) =
        (edit, compiled)
    {
        let mut controlled = SelectionOperation::BevelQuadChainControlled {
            params: out.controlled_adapter(),
        };
        crate::program_controlled_bevel::bind(
            &Edit::BevelQuadChainControlled {
                params: params.controlled_adapter(),
            },
            &mut controlled,
            content,
            step,
        )?;
        if let SelectionOperation::BevelQuadChainControlled { params } = controlled {
            out.width = params.width;
        }
        let mut terminated = SelectionOperation::BevelQuadChainTerminated {
            params: out.terminated_adapter(),
        };
        crate::program_connected_bevel::bind(
            &Edit::BevelQuadChainTerminated {
                params: params.terminated_adapter(),
            },
            &mut terminated,
            content,
            step,
        )?;
        if let SelectionOperation::BevelQuadChainTerminated { params } = terminated {
            if let Some(ending) = &mut out.start {
                ending.poles = params.start_poles;
            }
            if let Some(ending) = &mut out.end {
                ending.poles = params.end_poles;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
