//! Scalar controls for attached boundary curve extrusion.
use crate::{
    Result,
    program::{Program, Scalar, values},
};
use serde::{Deserialize, Serialize};

pub use crate::program_detail::SweepSpan as Span;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub spans: Vec<Span>,
    pub up: [Scalar; 3],
}
impl Params {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::attached_curve_extrude::Params> {
        Ok(mesh_model::attached_curve_extrude::Params {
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
        })
    }
}
