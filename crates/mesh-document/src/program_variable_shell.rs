//! Explicit semantic thickness groups for variable shell construction.
use crate::{
    Content, DocumentError, EntityRef, Result,
    program::{Scalar, Target},
};
use mesh_model::variable_shell::VertexThicknessWeight;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgramThicknessWeight {
    pub target: Target,
    pub weight: Scalar,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectionThicknessWeight {
    pub selection: String,
    pub weight: f32,
}

pub(crate) fn resolve_weights(
    c: &Content,
    weights: &[SelectionThicknessWeight],
) -> Result<Vec<VertexThicknessWeight>> {
    if weights.len() > 256 {
        return Err(DocumentError::Invalid(
            "variable shell permits at most 256 named weight groups".into(),
        ));
    }
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    for group in weights {
        if !group.weight.is_finite() || group.weight <= 0. {
            return Err(DocumentError::Invalid(
                "variable shell weights must be positive and finite".into(),
            ));
        }
        let selection = crate::resolve(c, &group.selection)?;
        if selection.entities.is_empty() {
            return Err(DocumentError::Invalid(
                "shell weight selections must be nonempty".into(),
            ));
        }
        for entity in selection.entities {
            let EntityRef::Vertex(vertex) = entity else {
                return Err(DocumentError::Invalid(
                    "variable shell weight selections must contain vertices".into(),
                ));
            };
            if !seen.insert(vertex) {
                return Err(DocumentError::Invalid(
                    "variable shell weight groups overlap".into(),
                ));
            }
            if result.len() == 16384 {
                return Err(DocumentError::Invalid(
                    "variable shell weight groups exceed 16384 vertices".into(),
                ));
            }
            result.push(VertexThicknessWeight {
                vertex,
                weight: group.weight,
            });
        }
    }
    result.sort_by_key(|entry| entry.vertex);
    Ok(result)
}
