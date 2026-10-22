//! Explicit bounded profile append without changing legacy primitive semantics.
use super::*;
pub(crate) fn build(source: &PolyMesh, profile: &Profile) -> Result<OperationPlan, ModelError> {
    if source.vertices.len() > 8192 || source.faces.len() >= 8192 {
        return Err(unsupported(
            "append_profile source/output budget is 8192 vertices and faces",
        ));
    }
    let mut addition = PolyMesh {
        next_id: source.next_id,
        ..PolyMesh::default()
    };
    profile::append(&mut addition, profile)?;
    rebuild_edges(&mut addition)?;
    validate(&addition)?;
    if source.vertices.len() + addition.vertices.len() > 8192 {
        return Err(unsupported(
            "append_profile source/output budget is 8192 vertices and faces",
        ));
    }
    let roles = BTreeMap::from([("faces".into(), addition.faces.keys().copied().collect())]);
    let mut mesh = source.clone();
    mesh.next_id = addition.next_id;
    mesh.vertices.extend(addition.vertices);
    mesh.faces.extend(addition.faces);
    mesh.edges.extend(addition.edges);
    // Full represented-triangle intersection validation, including coplanar
    // overlap and contact, precedes publication of the appended component.
    let mut plan = detail_plan::finish(source, mesh, roles, BTreeMap::new())?;
    for recipe in &mut plan.positions {
        if source.vertices.contains_key(&recipe.vertex) {
            *recipe = copy_recipe(recipe.vertex);
        }
    }
    Ok(plan)
}
