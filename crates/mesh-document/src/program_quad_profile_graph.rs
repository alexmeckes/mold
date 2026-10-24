//! Local explicit channel profiles with independently resolved face and graph targets.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
pub type SelectionParams = mesh_model::quad_profile_graph::Params<f64>;
pub type ProgramParams = mesh_model::quad_profile_graph::Params<Scalar>;

pub(crate) fn compile(params: &ProgramParams, p: &Program) -> Result<SelectionParams> {
    if params.support.len() > 8 {
        return Err(failure(
            None,
            "quad profile graph requires at most eight support fractions",
        ));
    }
    Ok(SelectionParams {
        width: params.width.evaluate_f64(p)?,
        floor_width: params.floor_width.evaluate_f64(p)?,
        depth: params.depth.evaluate_f64(p)?,
        support: params
            .support
            .iter()
            .map(|v| v.evaluate_f64(p))
            .collect::<Result<_>>()?,
        max_displacement: params.max_displacement.evaluate_f64(p)?,
    })
}
pub(crate) fn resolve_graph(name: &str, c: &Content) -> Result<Vec<mesh_model::EdgeId>> {
    let selected = crate::resolve(c, name)?;
    selected
        .entities
        .iter()
        .map(|entity| match entity {
            EntityRef::Edge(edge) => Ok(*edge),
            _ => Err(DocumentError::Invalid(
                "quad profile graph requires an edge selection".into(),
            )),
        })
        .collect()
}
pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if matches!(edit, Edit::QuadProfileGraph { .. })
        && (target.entity_kind != EntityKind::Face
            || target.min_count < 1
            || target.max_count > 256)
    {
        return Err(failure(
            None,
            "quad profile graph requires count-checked 1..256 local faces",
        ));
    }
    Ok(())
}
pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    if let Edit::QuadProfileGraph { graph, .. } = edit {
        if graph.entity_kind != EntityKind::Edge || graph.min_count < 3 || graph.max_count > 4 {
            return Err(failure(
                None,
                "quad profile graph requires count-checked 3..4 graph edges",
            ));
        }
        Ok(vec![graph])
    } else {
        Ok(vec![])
    }
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    if let (
        Edit::QuadProfileGraph { graph, .. },
        SelectionOperation::QuadProfileGraph { graph: out, .. },
    ) = (edit, compiled)
    {
        let selection = graph.resolve(c, step)?;
        let name = format!("quad_profile:{step}:graph");
        c.selections.insert(name.clone(), selection);
        *out = name;
    }
    Ok(())
}
#[cfg(test)]
pub(crate) mod tests;
