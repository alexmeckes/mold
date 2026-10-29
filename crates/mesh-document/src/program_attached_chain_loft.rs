//! Authored f64 world-space guides for connected open boundary-chain lofts.
use crate::{
    Result,
    program::{Program, Scalar},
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
    pub sections: Vec<Section>,
    pub segments_per_span: u32,
}
impl Params {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::AttachedChainLoftParams> {
        // Bound authored arrays before evaluating or copying any scalar controls.
        if self.sections.len() > 16
            || !(1..=32).contains(&self.segments_per_span)
            || self
                .sections
                .iter()
                .any(|s| !(2..=65).contains(&s.points.len()))
        {
            return Err(crate::program::failure(
                None,
                "attached chain loft resource bounds require 0..16 guides, 2..65 points per guide and 1..32 segments per span",
            ));
        }
        Ok(mesh_model::AttachedChainLoftParams {
            sections: self
                .sections
                .iter()
                .map(|s| {
                    Ok(mesh_model::OpenChainLoftSection {
                        points: s
                            .points
                            .iter()
                            .map(|point| {
                                Ok([
                                    point[0].evaluate_f64(p)?,
                                    point[1].evaluate_f64(p)?,
                                    point[2].evaluate_f64(p)?,
                                ])
                            })
                            .collect::<Result<_>>()?,
                    })
                })
                .collect::<Result<_>>()?,
            segments_per_span: self.segments_per_span,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_guides_reject_before_scalar_evaluation() {
        let program: Program =
            serde_json::from_value(serde_json::json!({"version":1,"parameters":{},"steps":[]}))
                .unwrap();
        let point = serde_json::json!([{"parameter":"missing"},0,0]);
        for (guides, points, segments) in [(17, 2, 1), (1, 66, 1), (1, 2, 33)] {
            let params: Params = serde_json::from_value(serde_json::json!({
                "sections":vec![serde_json::json!({"points":vec![point.clone();points]});guides],
                "segments_per_span":segments
            }))
            .unwrap();
            assert!(
                params
                    .compile(&program)
                    .unwrap_err()
                    .to_string()
                    .contains("resource bounds")
            );
        }
    }
}
