//! Parameterized mesh editing inputs.
use crate::{
    Result,
    program::{Program, Scalar, Target, values},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MergeTarget {
    Vertex { target: Box<Target> },
    Position { position: [Scalar; 3] },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtrudeRegionTransform {
    pub offset: [Scalar; 3],
    pub scale: [Scalar; 2],
    pub twist_degrees: Scalar,
    pub segments: u32,
    pub pivot: [Scalar; 3],
    pub tangent: [Scalar; 3],
}
impl ExtrudeRegionTransform {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::region_extrude_transform::Params> {
        Ok(mesh_model::region_extrude_transform::Params {
            offset: values(&self.offset, p)?,
            scale: values(&self.scale, p)?,
            twist_degrees: self.twist_degrees.evaluate(p)?,
            segments: self.segments,
            pivot: values(&self.pivot, p)?,
            tangent: values(&self.tangent, p)?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtrudeCurvedRegion {
    pub direction: [Scalar; 3],
    pub offset: [Scalar; 3],
    pub scale: [Scalar; 2],
    pub twist_degrees: Scalar,
    pub segments: u32,
    pub pivot: [Scalar; 3],
    pub tangent: [Scalar; 3],
}
impl ExtrudeCurvedRegion {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::curved_region_extrude::Params> {
        Ok(mesh_model::curved_region_extrude::Params {
            direction: values(&self.direction, p)?,
            offset: values(&self.offset, p)?,
            scale: values(&self.scale, p)?,
            twist_degrees: self.twist_degrees.evaluate(p)?,
            segments: self.segments,
            pivot: values(&self.pivot, p)?,
            tangent: values(&self.tangent, p)?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExtrudeNormalRegion {
    pub distance: Scalar,
    pub taper: Scalar,
    pub segments: u32,
}
impl ExtrudeNormalRegion {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::extrude_normal_region::Params> {
        Ok(mesh_model::extrude_normal_region::Params {
            distance: self.distance.evaluate(p)?,
            taper: self.taper.evaluate(p)?,
            segments: self.segments,
        })
    }
}
