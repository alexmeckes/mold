//! Authored planar offset controls retain f64 values during regeneration.
use crate::Result;
use crate::program::{Program, Scalar};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProfileOffsetJoin {
    Miter { limit: Scalar },
    Bevel,
    Round { segments: u32 },
}
impl ProfileOffsetJoin {
    fn compile(&self, p: &Program) -> Result<mesh_model::planar_offset::ProfileOffsetJoin> {
        use mesh_model::planar_offset::ProfileOffsetJoin as Join;
        Ok(match self {
            Self::Miter { limit } => Join::Miter {
                limit: limit.evaluate_f64(p)?,
            },
            Self::Bevel => Join::Bevel,
            Self::Round { segments } => Join::Round {
                segments: *segments,
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileOffsetJoinedParams {
    pub distance: Scalar,
    pub join: ProfileOffsetJoin,
}
impl ProfileOffsetJoinedParams {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::planar_offset::ProfileOffsetJoinedParams> {
        Ok(mesh_model::planar_offset::ProfileOffsetJoinedParams {
            distance: self.distance.evaluate_f64(p)?,
            join: self.join.compile(p)?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileOffsetBandParams {
    pub inner_distance: Scalar,
    pub outer_distance: Scalar,
    pub join: ProfileOffsetJoin,
}
impl ProfileOffsetBandParams {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::planar_offset::ProfileOffsetBandParams> {
        Ok(mesh_model::planar_offset::ProfileOffsetBandParams {
            inner_distance: self.inner_distance.evaluate_f64(p)?,
            outer_distance: self.outer_distance.evaluate_f64(p)?,
            join: self.join.compile(p)?,
        })
    }
}
