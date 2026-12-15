//! Existing represented-f32 local tangent inset controls with an explicit graph direction.
use crate::{
    Result,
    program::{Program, Scalar, failure, values},
    program_curved_modeling::InsetRing,
};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PerforatedSurfaceInsetParams")]
pub struct Params {
    pub direction: [Scalar; 3],
    pub rings: Vec<InsetRing>,
}
impl Params {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::perforated_surface_inset::Params> {
        if !(1..=4).contains(&self.rings.len()) {
            return Err(failure(None, "surface region inset requires 1..4 rings"));
        }
        Ok(mesh_model::perforated_surface_inset::Params {
            direction: values(&self.direction, p)?,
            rings: self
                .rings
                .iter()
                .map(|r| {
                    Ok(mesh_model::inset_surface_region::Ring {
                        width: r.width.evaluate(p)?,
                        depth: r.depth.evaluate(p)?,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }
}
