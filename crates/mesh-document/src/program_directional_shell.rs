//! Authored direction and thickness retain f64 through program compilation.
use crate::{
    Result,
    program::{Program, Scalar},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub thickness: Scalar,
    pub placement: mesh_model::variable_shell::ShellPlacement,
    pub direction: [Scalar; 3],
}
impl Params {
    pub(crate) fn compile(
        &self,
        p: &Program,
    ) -> Result<mesh_model::directional_quad_shell::DirectionalQuadShellParams> {
        Ok(
            mesh_model::directional_quad_shell::DirectionalQuadShellParams {
                thickness: self.thickness.evaluate_f64(p)?,
                placement: self.placement,
                direction: [
                    self.direction[0].evaluate_f64(p)?,
                    self.direction[1].evaluate_f64(p)?,
                    self.direction[2].evaluate_f64(p)?,
                ],
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    #[test]
    fn scalar_compilation_preserves_authored_f64_controls() {
        let thickness = 0.0625000000001;
        let axis = 1.0000000000001;
        let definition: Program = serde_json::from_value(serde_json::json!({
            "version":1,"steps":[],"parameters":{
                "thickness":{"value":thickness,"min":0.01,"max":1.},
                "axis":{"value":axis,"min":1.,"max":2.}
            }
        }))
        .unwrap();
        let params: Params = serde_json::from_value(serde_json::json!({
            "thickness":{"parameter":"thickness"},"placement":"centered",
            "direction":[{"parameter":"axis"},0.,1e100]
        }))
        .unwrap();
        let compiled = params.compile(&definition).unwrap();
        assert_eq!(compiled.thickness, thickness);
        assert_eq!(compiled.direction, [axis, 0., 1e100]);
        assert_ne!(compiled.thickness, f64::from(thickness as f32));
        assert_ne!(compiled.direction[0], f64::from(axis as f32));
        let literal = Params {
            thickness: Scalar::Literal(thickness),
            placement: compiled.placement,
            direction: [
                Scalar::Literal(axis),
                Scalar::Literal(0.),
                Scalar::Literal(1e100),
            ],
        };
        let no_parameters = Program {
            version: 1,
            parameters: BTreeMap::new(),
            steps: vec![],
        };
        assert_eq!(literal.compile(&no_parameters).unwrap(), compiled);
    }
}
