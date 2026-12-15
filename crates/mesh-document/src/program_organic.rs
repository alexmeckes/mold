//! Parameterized controls for bounded organic topology operations.
use crate::{
    Result,
    program::{Program, Scalar, values},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Strip {
    pub anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub frontier: Vec<[Scalar; 3]>,
}
impl Strip {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::character_retopology::StripParameters> {
        Ok(mesh_model::character_retopology::StripParameters {
            anchor: values(&self.anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            frontier: self
                .frontier
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Bridge {
    pub first_anchor: [Scalar; 3],
    pub second_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub controls: [[Scalar; 3]; 2],
    pub segments: u32,
}
impl Bridge {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::character_retopology::BridgeParameters> {
        Ok(mesh_model::character_retopology::BridgeParameters {
            first_anchor: values(&self.first_anchor, p)?,
            second_anchor: values(&self.second_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            controls: [values(&self.controls[0], p)?, values(&self.controls[1], p)?],
            segments: self.segments,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Remesh {
    pub target_length: Scalar,
    pub iterations: u32,
    pub max_edits: u32,
    pub relaxation: Scalar,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality: Option<mesh_model::character_remesh::RemeshQuality>,
}
impl Remesh {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::character_remesh::RemeshParams> {
        Ok(mesh_model::character_remesh::RemeshParams {
            target_length: self.target_length.evaluate(p)?,
            iterations: self.iterations,
            max_edits: self.max_edits,
            relaxation: self.relaxation.evaluate(p)?,
            quality: self.quality.clone(),
        })
    }
}
