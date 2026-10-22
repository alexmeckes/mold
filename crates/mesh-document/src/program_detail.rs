//! Bounded scalar wrappers for surface detailing construction programs.
use crate::{
    Result,
    program::{Program, Scalar, values},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SweepSpan {
    pub control_points: [[Scalar; 3]; 4],
    pub segments: u32,
    pub scale: [[Scalar; 2]; 4],
    pub twist: [Scalar; 4],
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MultiSweep {
    pub profile: Vec<[Scalar; 2]>,
    pub spans: Vec<SweepSpan>,
    pub up: [Scalar; 3],
    pub capped: bool,
    #[serde(default)]
    pub material: u32,
}
impl MultiSweep {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::multi_sweep::Params> {
        Ok(mesh_model::multi_sweep::Params {
            profile: self
                .profile
                .iter()
                .map(|v| values(v, p))
                .collect::<Result<_>>()?,
            spans: self
                .spans
                .iter()
                .map(|s| {
                    Ok(mesh_model::multi_sweep::Span {
                        control_points: [
                            values(&s.control_points[0], p)?,
                            values(&s.control_points[1], p)?,
                            values(&s.control_points[2], p)?,
                            values(&s.control_points[3], p)?,
                        ],
                        segments: s.segments,
                        scale: [
                            values(&s.scale[0], p)?,
                            values(&s.scale[1], p)?,
                            values(&s.scale[2], p)?,
                            values(&s.scale[3], p)?,
                        ],
                        twist: values(&s.twist, p)?,
                    })
                })
                .collect::<Result<_>>()?,
            up: values(&self.up, p)?,
            capped: self.capped,
            material: self.material,
        })
    }
}
