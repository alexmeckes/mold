//! Semantic anchored pairing and an unrounded f64 displacement bound.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectionParams {
    pub primary_start: String,
    pub moving_start: String,
    pub max_displacement: f64,
}
fn vertex(c: &Content, name: &str) -> Result<mesh_model::VertexId> {
    let selected = crate::resolve(c, name)?;
    let mut entities = selected.entities.into_iter();
    match (entities.next(), entities.next()) {
        (Some(EntityRef::Vertex(v)), None) => Ok(v),
        _ => Err(DocumentError::Invalid(
            "boundary stitch requires exactly one vertex per start selection".into(),
        )),
    }
}
impl SelectionParams {
    pub(crate) fn resolve(&self, c: &Content) -> Result<mesh_model::stitch_boundary_loops::Params> {
        Ok(mesh_model::stitch_boundary_loops::Params {
            primary_start: vertex(c, &self.primary_start)?,
            moving_start: vertex(c, &self.moving_start)?,
            max_displacement: self.max_displacement,
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub primary_start: Target,
    pub moving_start: Target,
    pub max_displacement: Scalar,
}
impl Params {
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionParams> {
        let max_displacement = self.max_displacement.evaluate_f64(p)?;
        if !(0. ..=1e6).contains(&max_displacement) {
            return Err(failure(
                None,
                "boundary stitch max_displacement must be finite in [0,1e6]",
            ));
        }
        Ok(SelectionParams {
            primary_start: String::new(),
            moving_start: String::new(),
            max_displacement,
        })
    }
}
pub(crate) fn dependencies<'a>(edit: &'a Edit, primary: &Target) -> Result<Vec<&'a Target>> {
    let Edit::StitchBoundaryLoops { moving, params } = edit else {
        return Ok(vec![]);
    };
    for rim in [primary, moving] {
        if rim.entity_kind != EntityKind::Edge || rim.min_count < 3 || rim.max_count > 64 {
            return Err(failure(
                None,
                "boundary stitch requires separately count-checked 3..64 edge primary and moving targets",
            ));
        }
    }
    for start in [&params.primary_start, &params.moving_start] {
        if start.entity_kind != EntityKind::Vertex || start.min_count != 1 || start.max_count != 1 {
            return Err(failure(
                None,
                "boundary stitch requires an exactly-one-vertex count-checked target for each start",
            ));
        }
    }
    Ok(vec![moving, &params.primary_start, &params.moving_start])
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    let (
        Edit::StitchBoundaryLoops { moving, params },
        SelectionOperation::StitchBoundaryLoops {
            moving: resolved,
            params: anchors,
        },
    ) = (edit, compiled)
    else {
        return Ok(());
    };
    let mut bind = |label: &str, target: &Target| -> Result<String> {
        let selected = target.resolve(c, step)?;
        let name = format!("boundary_stitch:{label}:{step}");
        c.selections.insert(name.clone(), selected);
        Ok(name)
    };
    *resolved = bind("moving", moving)?;
    anchors.primary_start = bind("primary_start", &params.primary_start)?;
    anchors.moving_start = bind("moving_start", &params.moving_start)?;
    Ok(())
}
pub(crate) fn moving(c: &Content, name: &str) -> Result<Vec<mesh_model::EdgeId>> {
    let selected = crate::resolve(c, name)?;
    if !(3..=64).contains(&selected.entities.len()) {
        return Err(DocumentError::Invalid(
            "boundary stitch moving selection requires 3..64 edges".into(),
        ));
    }
    selected
        .entities
        .into_iter()
        .map(|r| match r {
            EntityRef::Edge(edge) => Ok(edge),
            _ => Err(DocumentError::Invalid(
                "boundary stitch moving selection requires only edges".into(),
            )),
        })
        .collect()
}
