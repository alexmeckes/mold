//! Source-edge sweep controls. Anchors resolve semantically on every regeneration.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SelectionOrdering {
    Open { start: String },
    Closed { seam: String, next: String },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectionParams {
    pub ordering: SelectionOrdering,
    pub section: Vec<[f64; 2]>,
    pub initial_up: [f64; 3],
    pub twist_degrees: f64,
    pub material: u32,
}
fn selected_vertex(c: &Content, name: &str) -> Result<mesh_model::VertexId> {
    let selected = crate::resolve(c, name)?;
    let mut entities = selected.entities.into_iter();
    match (entities.next(), entities.next()) {
        (Some(EntityRef::Vertex(vertex)), None) => Ok(vertex),
        _ => Err(DocumentError::Invalid(
            "edge path sweep ordering requires exactly one vertex per anchor selection".into(),
        )),
    }
}
impl SelectionParams {
    pub(crate) fn resolve(&self, c: &Content) -> Result<mesh_model::edge_path_sweep::Params> {
        let ordering = match &self.ordering {
            SelectionOrdering::Open { start } => mesh_model::edge_path_sweep::Ordering::Open {
                start: selected_vertex(c, start)?,
            },
            SelectionOrdering::Closed { seam, next } => {
                mesh_model::edge_path_sweep::Ordering::Closed {
                    seam: selected_vertex(c, seam)?,
                    next: selected_vertex(c, next)?,
                }
            }
        };
        Ok(mesh_model::edge_path_sweep::Params {
            ordering,
            section: self.section.clone(),
            initial_up: self.initial_up,
            twist_degrees: self.twist_degrees,
            material: self.material,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ordering {
    Open { start: Target },
    Closed { seam: Target, next: Target },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub ordering: Ordering,
    pub section: Vec<[Scalar; 2]>,
    pub initial_up: [Scalar; 3],
    pub twist_degrees: Scalar,
    pub material: u32,
}
impl Params {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionParams> {
        if !(3..=32).contains(&self.section.len()) {
            return Err(failure(
                None,
                "edge path sweep section requires 3..32 authored points",
            ));
        }
        Ok(SelectionParams {
            ordering: match &self.ordering {
                Ordering::Open { .. } => SelectionOrdering::Open {
                    start: String::new(),
                },
                Ordering::Closed { .. } => SelectionOrdering::Closed {
                    seam: String::new(),
                    next: String::new(),
                },
            },
            section: self
                .section
                .iter()
                .map(|v| Ok([v[0].evaluate_f64(p)?, v[1].evaluate_f64(p)?]))
                .collect::<Result<_>>()?,
            initial_up: [
                self.initial_up[0].evaluate_f64(p)?,
                self.initial_up[1].evaluate_f64(p)?,
                self.initial_up[2].evaluate_f64(p)?,
            ],
            twist_degrees: self.twist_degrees.evaluate_f64(p)?,
            material: self.material,
        })
    }
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let Edit::EdgePathSweep { params } = edit else {
        return Ok(vec![]);
    };
    let (minimum, maximum, anchors) = match &params.ordering {
        Ordering::Open { start } => (1, 63, vec![start]),
        Ordering::Closed { seam, next } => (3, 64, vec![seam, next]),
    };
    if primary.entity_kind != EntityKind::Edge
        || primary.min_count < minimum
        || primary.max_count > maximum
    {
        return Err(failure(
            None,
            format!("edge path sweep requires count-checked {minimum}..{maximum} source edges"),
        ));
    }
    for target in &anchors {
        if target.entity_kind != EntityKind::Vertex
            || target.min_count != 1
            || target.max_count != 1
        {
            return Err(failure(
                None,
                "edge path sweep ordering requires an exactly-one-vertex count-checked target for each anchor",
            ));
        }
    }
    Ok(anchors)
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    let (Edit::EdgePathSweep { params }, SelectionOperation::EdgePathSweep { params: resolved }) =
        (edit, compiled)
    else {
        return Ok(());
    };
    let mut bind = |label: &str, target: &Target| -> Result<String> {
        let selected = target.resolve(c, step)?;
        let name = format!("edge_path:{label}:{step}");
        c.selections.insert(name.clone(), selected);
        Ok(name)
    };
    resolved.ordering = match &params.ordering {
        Ordering::Open { start } => SelectionOrdering::Open {
            start: bind("start", start)?,
        },
        Ordering::Closed { seam, next } => SelectionOrdering::Closed {
            seam: bind("seam", seam)?,
            next: bind("next", next)?,
        },
    };
    Ok(())
}
