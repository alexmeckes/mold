//! Public-operation adapters for bounded surface-detailing modules.
use super::*;
pub(crate) fn finish(
    source: &PolyMesh,
    mesh: PolyMesh,
    roles: BTreeMap<String, Vec<FaceId>>,
    provenance: BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<OperationPlan, ModelError> {
    validate(&mesh)?;
    let mut p = game::explicit_plan(source, mesh, roles)?;
    p.provenance.extend(provenance);
    Ok(p)
}
pub(crate) fn sweep(
    source: &PolyMesh,
    params: &multi_sweep::Params,
) -> Result<OperationPlan, ModelError> {
    let out = multi_sweep::build(params)?;
    append_sweep_output(source, out)
}
pub(crate) fn append_sweep_output(
    source: &PolyMesh,
    out: multi_sweep::Output,
) -> Result<OperationPlan, ModelError> {
    let mut mesh = source.clone();
    let mut vertices = BTreeMap::new();
    let mut faces = BTreeMap::new();
    for (old, position) in out.mesh.vertices {
        let id = VertexId(alloc(&mut mesh)?);
        vertices.insert(old, id);
        mesh.vertices.insert(id, position);
    }
    for (old, mut face) in out.mesh.faces {
        let id = FaceId(alloc(&mut mesh)?);
        faces.insert(old, id);
        face.vertices = face.vertices.iter().map(|v| vertices[v]).collect();
        mesh.faces.insert(id, face);
    }
    for (_, mut edge) in out.mesh.edges {
        let id = EdgeId(alloc(&mut mesh)?);
        edge.vertices = edge.vertices.map(|v| vertices[&v]);
        mesh.edges.insert(id, edge);
    }
    for (old, uv) in out.mesh.game_attributes.uv1 {
        mesh.game_attributes.uv1.insert(faces[&old], uv);
    }
    for (old, color) in out.mesh.game_attributes.colors {
        mesh.game_attributes.colors.insert(faces[&old], color);
    }
    let roles = out
        .roles
        .into_iter()
        .map(|(role, ids)| (role, ids.into_iter().map(|id| faces[&id]).collect()))
        .collect();
    finish(source, mesh, roles, BTreeMap::new())
}
