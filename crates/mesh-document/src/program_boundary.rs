//! Scalar controls for attached boundary modeling.
use crate::{
    Result,
    program::{Program, Scalar},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EndpointTreatment {
    Butt,
    TangentExtension { start: Scalar, end: Scalar },
}
impl EndpointTreatment {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::open_edge_offset::EndpointTreatment> {
        Ok(match self {
            Self::Butt => mesh_model::open_edge_offset::EndpointTreatment::Butt,
            Self::TangentExtension { start, end } => {
                mesh_model::open_edge_offset::EndpointTreatment::TangentExtension {
                    start: start.evaluate(p)?,
                    end: end.evaluate(p)?,
                }
            }
        })
    }
}
