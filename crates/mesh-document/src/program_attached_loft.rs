//! Scalar controls for attached multi-section lofts and spatial quad patches.
use crate::{
    Result,
    program::{Program, Scalar, values},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Section {
    pub points: Vec<[Scalar; 3]>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub first_anchor: [Scalar; 3],
    pub second_anchor: [Scalar; 3],
    pub anchor_tolerance: Scalar,
    pub sections: Vec<Section>,
    pub segments_per_span: u32,
}
impl Params {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::AttachedLoftParameters> {
        Ok(mesh_model::AttachedLoftParameters {
            first_anchor: values(&self.first_anchor, p)?,
            second_anchor: values(&self.second_anchor, p)?,
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            sections: self
                .sections
                .iter()
                .map(|s| {
                    Ok(mesh_model::AttachedLoftSection {
                        points: s
                            .points
                            .iter()
                            .map(|point| values(point, p))
                            .collect::<Result<_>>()?,
                    })
                })
                .collect::<Result<_>>()?,
            segments_per_span: self.segments_per_span,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatchParams {
    pub corners: [[Scalar; 3]; 4],
    pub anchor_tolerance: Scalar,
    pub projection_normal: [Scalar; 3],
    pub bulge: [Scalar; 3],
    pub tangents: [[Scalar; 3]; 4],
    pub material: u32,
}
impl PatchParams {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::NonplanarQuadFillParameters> {
        Ok(mesh_model::NonplanarQuadFillParameters {
            corners: [
                values(&self.corners[0], p)?,
                values(&self.corners[1], p)?,
                values(&self.corners[2], p)?,
                values(&self.corners[3], p)?,
            ],
            anchor_tolerance: self.anchor_tolerance.evaluate(p)?,
            projection_normal: values(&self.projection_normal, p)?,
            bulge: values(&self.bulge, p)?,
            tangents: [
                values(&self.tangents[0], p)?,
                values(&self.tangents[1], p)?,
                values(&self.tangents[2], p)?,
                values(&self.tangents[3], p)?,
            ],
            material: self.material,
        })
    }
}
