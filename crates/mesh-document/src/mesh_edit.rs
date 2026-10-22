//! Semantic secondary targets for mesh editing.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MergeTarget {
    Vertex { selection: String },
    Position { position: [f32; 3] },
}
