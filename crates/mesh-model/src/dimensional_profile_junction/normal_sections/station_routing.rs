//! Propagate mouth station provenance through opposite selected quad edges.
use super::*;

/// Walk opposite edges through selected quads, carrying exact mouth station labels.
/// Conflicting station or branch labels are never averaged or force assigned.
pub(super) fn route_mouth_stations(
    source: &PolyMesh,
    faces: &[FaceId],
    sections: &[Vec<VertexId>],
    center: VertexId,
) -> Result<BTreeMap<VertexId, Option<(usize, usize)>>, ModelError> {
    let mut adjacency = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for &id in faces {
        let f = &source.faces[&id];
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(unsupported(
                "normal-offset band propagation requires quads without holes",
            ));
        }
        for i in 0..4 {
            let mut e = [f.vertices[i], f.vertices[(i + 1) % 4]];
            e.sort();
            adjacency.entry(e).or_default().push(id);
        }
    }
    let mut labels = BTreeMap::new();
    let mut claim = |v, branch, station| {
        let label = (branch, station);
        labels
            .entry(v)
            .and_modify(|old| {
                if *old != Some(label) {
                    *old = None;
                }
            })
            .or_insert(Some(label));
    };
    for (branch, section) in sections.iter().enumerate() {
        for (station, edge) in section.windows(2).enumerate() {
            let mut edge = [edge[0], edge[1]];
            let mut previous = None;
            let mut visited = BTreeSet::new();
            loop {
                claim(edge[0], branch, station);
                claim(edge[1], branch, station + 1);
                let mut key = edge;
                key.sort();
                let next = adjacency
                    .get(&key)
                    .into_iter()
                    .flatten()
                    .copied()
                    .filter(|f| Some(*f) != previous)
                    .collect::<Vec<_>>();
                if next.is_empty() {
                    break;
                }
                if next.len() != 1 {
                    return Err(unsupported(
                        "normal-offset band propagation meets ambiguous edge incidence",
                    ));
                }
                let face = next[0];
                if source.faces[&face].vertices.contains(&center) || !visited.insert(face) {
                    break;
                }
                let q = &source.faces[&face].vertices;
                let i = q.iter().position(|&v| v == edge[0]).unwrap();
                let opposite = if q[(i + 1) % 4] == edge[1] {
                    [q[(i + 3) % 4], q[(i + 2) % 4]]
                } else if q[(i + 3) % 4] == edge[1] {
                    [q[(i + 1) % 4], q[(i + 2) % 4]]
                } else {
                    return Err(invalid("band propagation lost its selected edge"));
                };
                previous = Some(face);
                edge = opposite;
            }
        }
    }
    Ok(labels)
}
