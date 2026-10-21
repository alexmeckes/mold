//! Portable assembly manifests resolve named document selections at the current revision.
//! Manifests are separate assets; resolving/exporting never mutates modeling history.
use crate::{Document, Result};
use mesh_model::assembly as model;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    pub selection: String,
    pub pivot: [f32; 3],
    #[serde(default)]
    pub sockets: BTreeMap<String, model::Frame>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub parts: Vec<Part>,
    pub instances: Vec<model::Instance>,
}
impl Spec {
    pub fn resolve(&self, document: &Document) -> Result<model::Output> {
        let parts = self
            .parts
            .iter()
            .map(|p| {
                Ok(model::Part {
                    name: p.name.clone(),
                    faces: document.resolve_faces(&p.selection)?,
                    pivot: p.pivot,
                    sockets: p.sockets.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        model::resolve(
            document.mesh(),
            &model::Spec {
                parts,
                instances: self.instances.clone(),
            },
        )
        .map_err(crate::DocumentError::Model)
    }
}
