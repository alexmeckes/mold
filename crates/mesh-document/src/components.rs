//! Live face-component selections resolve semantic seeds against the current mesh.
use crate::{Content, DocumentError, EntityKind, EntityRef, Result, Selection, model, program};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ComponentSelection {
    /// A count-checked face output or semantic face query. Component recursion is forbidden.
    pub seed: program::Target,
    pub min_count: usize,
    pub max_count: usize,
}
impl ComponentSelection {
    pub(crate) fn validate(&self, previous: Option<&BTreeSet<String>>) -> Result<()> {
        if self.seed.entity_kind != EntityKind::Face
            || self.min_count == 0
            || self.min_count > self.max_count
            || self.max_count > 100_000
        {
            return Err(DocumentError::Invalid(
                "component selection requires face seeds and 1 <= min_count <= max_count <= 100000"
                    .into(),
            ));
        }
        let inferred;
        let allowed = match &self.seed.source {
            program::Source::Output { step, .. } => {
                inferred = BTreeSet::from([step.clone()]);
                previous.unwrap_or(&inferred)
            }
            program::Source::Query { .. } => {
                inferred = BTreeSet::new();
                previous.unwrap_or(&inferred)
            }
            _ => return Err(DocumentError::Invalid(
                "component seed must be a face output or semantic query; recursive components and edge/vertex projections are unsupported".into(),
            )),
        };
        self.seed.validate(allowed)
    }
    pub(crate) fn resolve(&self, content: &Content, name: &str) -> Result<Selection> {
        self.validate(None)?;
        let selected = self.seed.resolve(content, name)?;
        let seeds = selected
            .entities
            .iter()
            .map(|entity| match entity {
                EntityRef::Face(id) => Ok(*id),
                _ => Err(DocumentError::Invalid(
                    "component seed resolved a non-face".into(),
                )),
            })
            .collect::<Result<Vec<_>>>()?;
        let first = *seeds
            .first()
            .ok_or_else(|| DocumentError::Invalid("component seed is empty".into()))?;
        let query = mesh_model::queries::Query::ConnectedFaces {
            seeds: vec![first],
            material_barrier: false,
        };
        let result = model(mesh_model::queries::evaluate(&content.mesh, &query))?;
        let faces = result.faces.into_iter().collect::<BTreeSet<_>>();
        if !seeds.iter().all(|id| faces.contains(id)) {
            return Err(DocumentError::Invalid(format!(
                "component {name} seeds span disconnected components"
            )));
        }
        if faces.len() < self.min_count || faces.len() > self.max_count {
            return Err(DocumentError::Invalid(format!(
                "component {name} resolved {} faces outside {}..{}",
                faces.len(),
                self.min_count,
                self.max_count
            )));
        }
        Ok(Selection::faces(faces))
    }
}

pub(crate) fn check(content: &Content) -> Result<()> {
    if content.components.len() > 128 {
        return Err(DocumentError::Invalid(
            "at most 128 live component selections are supported".into(),
        ));
    }
    for (name, selection) in &content.components {
        if !crate::valid_name(name)
            || content.selections.contains_key(name)
            || content.outputs.contains_key(name)
        {
            return Err(DocumentError::Invalid(
                "invalid or ambiguous component selection name".into(),
            ));
        }
        selection.resolve(content, name)?;
    }
    Ok(())
}
