//! Bounded branching quad relief with lossless controls and semantic graph nodes.
use crate::{
    Content, DocumentError, EntityKind, EntityRef, Result, SelectionOperation,
    program::{Edit, Program, Scalar, Target, failure},
};
pub type SelectionParams = mesh_model::quad_detail_graph::Params<String, f64>;
pub type ProgramParams = mesh_model::quad_detail_graph::Params<Target, Scalar>;

pub(crate) fn compile(params: &ProgramParams, p: &Program) -> Result<SelectionParams> {
    check_counts(params.nodes.len(), params.subdivisions)?;
    Ok(SelectionParams {
        width: params.width.evaluate_f64(p)?,
        nodes: params
            .nodes
            .iter()
            .map(|node| {
                Ok(mesh_model::quad_detail_graph::Node {
                    vertex: String::new(),
                    depth: node.depth.evaluate_f64(p)?,
                    width: node.width.as_ref().map(|v| v.evaluate_f64(p)).transpose()?,
                })
            })
            .collect::<Result<_>>()?,
        subdivisions: params.subdivisions,
        max_displacement: params.max_displacement.evaluate_f64(p)?,
    })
}
fn check_counts(nodes: usize, subdivisions: u32) -> Result<()> {
    if !(2..=65).contains(&nodes)
        || !(4..=16).contains(&subdivisions)
        || !subdivisions.is_multiple_of(2)
    {
        return Err(failure(
            None,
            "quad detail graph requires 2..65 nodes and even 4..16 subdivisions",
        ));
    }
    Ok(())
}
pub(crate) fn resolve(
    params: &SelectionParams,
    c: &Content,
) -> Result<mesh_model::quad_detail_graph::Params> {
    check_counts(params.nodes.len(), params.subdivisions)?;
    Ok(mesh_model::quad_detail_graph::Params {
        width: params.width,
        nodes: params
            .nodes
            .iter()
            .map(|node| {
                let selected = crate::resolve(c, &node.vertex)?;
                let [EntityRef::Vertex(vertex)] = selected.entities.as_slice() else {
                    return Err(DocumentError::Invalid(
                        "quad detail node requires exactly one vertex".into(),
                    ));
                };
                Ok(mesh_model::quad_detail_graph::Node {
                    vertex: *vertex,
                    depth: node.depth,
                    width: node.width,
                })
            })
            .collect::<Result<_>>()?,
        subdivisions: params.subdivisions,
        max_displacement: params.max_displacement,
    })
}
pub(crate) fn validate_targets(edit: &Edit, target: &Target) -> Result<()> {
    if matches!(edit, Edit::QuadDetailGraph { .. })
        && (target.entity_kind != EntityKind::Edge || target.min_count < 2 || target.max_count > 64)
    {
        return Err(failure(
            None,
            "quad detail graph requires count-checked 2..64 edges",
        ));
    }
    Ok(())
}
pub(crate) fn dependencies(edit: &Edit) -> Result<Vec<&Target>> {
    let mut out = vec![];
    if let Edit::QuadDetailGraph { params } = edit {
        check_counts(params.nodes.len(), params.subdivisions)?;
        for node in &params.nodes {
            let t = &node.vertex;
            if t.entity_kind != EntityKind::Vertex || t.min_count != 1 || t.max_count != 1 {
                return Err(failure(
                    None,
                    "quad detail nodes require exactly-one-vertex targets",
                ));
            }
            out.push(t);
        }
    }
    Ok(out)
}
pub(crate) fn bind(
    edit: &Edit,
    compiled: &mut SelectionOperation,
    c: &mut Content,
    step: &str,
) -> Result<()> {
    if let (Edit::QuadDetailGraph { params }, SelectionOperation::QuadDetailGraph { params: out }) =
        (edit, compiled)
    {
        for (i, (node, result)) in params.nodes.iter().zip(&mut out.nodes).enumerate() {
            let selection = node.vertex.resolve(c, step)?;
            let name = format!("quad_detail:{step}:node:{i}");
            c.selections.insert(name.clone(), selection);
            result.vertex = name;
        }
    }
    Ok(())
}
#[cfg(test)]
pub(crate) mod tests;
