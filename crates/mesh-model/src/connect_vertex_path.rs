//! Connect an ordered simple path of existing source vertices through planar faces.
use super::*;

pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    vertices: &[VertexId],
) -> Result<OperationPlan, ModelError> {
    if !(2..=65).contains(&vertices.len()) {
        return Err(invalid(
            "connect_vertex_path requires 2..65 ordered vertices",
        ));
    }
    let closed = vertices.first() == vertices.last();
    let unique = vertices[..vertices.len() - usize::from(closed)]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    if unique.len() != vertices.len() - usize::from(closed)
        || (closed && unique.len() < 3)
        || unique.iter().any(|v| !source.vertices.contains_key(v))
    {
        return Err(invalid(
            "connect_vertex_path requires live unique vertices except a closing repeat",
        ));
    }
    if unique.iter().any(|v| {
        !faces
            .iter()
            .any(|f| source.faces.get(f).is_some_and(|f| f.vertices.contains(v)))
    }) {
        return Err(invalid(
            "connect_vertex_path vertices must belong to the selected face domain",
        ));
    }
    let points = vertices
        .iter()
        .map(|v| source.vertices[v])
        .collect::<Vec<_>>();
    let plan = knife_path::build_vertex_path(source, faces, &points)?;
    // Coordinate coincidence cannot substitute a different source identity.
    let reused = plan.vertex_roles.get("reused");
    if unique
        .iter()
        .any(|v| !reused.is_some_and(|values| values.contains(v)))
    {
        return Err(unsupported(
            "connect_vertex_path did not retain the supplied vertex identities",
        ));
    }
    Ok(plan)
}
