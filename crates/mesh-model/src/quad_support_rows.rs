//! Shared bounded support-row anchor and represented-feature helpers.
use super::*;
pub(crate) fn anchor(
    source: &PolyMesh,
    vertices: &BTreeSet<VertexId>,
    point: [f32; 3],
    tolerance: f32,
) -> Result<VertexId, ModelError> {
    if point.iter().any(|x| !x.is_finite()) || !tolerance.is_finite() || tolerance <= 0. {
        return Err(invalid(
            "row anchor requires finite point and positive tolerance",
        ));
    }
    let matches = vertices
        .iter()
        .copied()
        .filter(|v| {
            let d = sub(source.vertices[v], point);
            dot(d, d).sqrt() <= f64::from(tolerance)
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(invalid(
            "row anchor must uniquely identify one eligible vertex",
        ));
    }
    Ok(matches[0])
}
pub(crate) fn feature_scale(mesh: &PolyMesh, faces: &[FaceId]) -> Result<f64, ModelError> {
    let mut scale = f64::INFINITY;
    for id in faces {
        let face = &mesh.faces[id];
        for triangle in face_triangles(mesh, face)? {
            let p = triangle.map(|i| mesh.vertices[&face.vertices[i]]);
            let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let area = dot(normal, normal).sqrt();
            for i in 0..3 {
                let d = sub(p[i], p[(i + 1) % 3]);
                let length = dot(d, d).sqrt();
                scale = scale.min(length).min(area / length);
            }
        }
    }
    if !scale.is_finite() || scale <= 0. {
        return Err(unsupported(
            "support row requires nondegenerate local features",
        ));
    }
    Ok(scale)
}
pub(crate) fn ordered(
    source: &PolyMesh,
    edges: &[EdgeId],
    start: [f32; 3],
    tolerance: f32,
) -> Result<Vec<VertexId>, ModelError> {
    if !(3..=33).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid("row requires3..33 distinct edges"));
    }
    let mut graph: BTreeMap<VertexId, BTreeSet<VertexId>> = BTreeMap::new();
    for id in edges {
        let edge = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing row edge"))?;
        graph
            .entry(edge.vertices[0])
            .or_default()
            .insert(edge.vertices[1]);
        graph
            .entry(edge.vertices[1])
            .or_default()
            .insert(edge.vertices[0]);
    }
    let endpoints = graph
        .iter()
        .filter_map(|(v, g)| (g.len() == 1).then_some(*v))
        .collect::<BTreeSet<_>>();
    if endpoints.len() != 2 || graph.values().any(|g| g.len() > 2) {
        return Err(invalid("row must be one unbranched open edge path"));
    }
    let first = anchor(source, &endpoints, start, tolerance)?;
    let mut row = vec![first];
    let mut previous = None;
    loop {
        let current = *row.last().unwrap();
        let next = graph[&current]
            .iter()
            .copied()
            .find(|v| Some(*v) != previous);
        let Some(next) = next else {
            break;
        };
        if row.contains(&next) {
            return Err(invalid("row path cycles"));
        }
        row.push(next);
        previous = Some(current);
    }
    if row.len() != edges.len() + 1 {
        return Err(invalid("row selection must be connected"));
    }
    Ok(row)
}
