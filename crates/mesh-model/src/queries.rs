//! Deterministic semantic selections over validated logical polygon topology.
use crate::{EdgeId, FaceId, ModelError, PolyMesh, VertexId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SelectionKind {
    Faces,
    Edges,
    Vertices,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BoundsMode {
    Intersects,
    Contained,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Query {
    /// Inclusive spatial bounds over represented f32 vertex coordinates.
    VertexBounds {
        min: [f64; 3],
        max: [f64; 3],
    },
    EdgeLoop {
        edge: EdgeId,
    },
    EdgeRing {
        edge: EdgeId,
    },
    EdgeBounds {
        min: [f64; 3],
        max: [f64; 3],
        mode: BoundsMode,
    },
    Normal {
        direction: [f64; 3],
        min_dot: f64,
    },
    Material {
        material: u32,
    },
    ConnectedFaces {
        seeds: Vec<FaceId>,
        #[serde(default)]
        material_barrier: bool,
    },
    BoundaryLoops {},
    SharpEdges {
        minimum_angle_degrees: f64,
        #[serde(default)]
        include_boundary: bool,
    },
    /// Tests each polygon's axis-aligned bounds, not exact polygon/box clipping.
    FaceBounds {
        min: [f64; 3],
        max: [f64; 3],
        mode: BoundsMode,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QueryResult {
    pub kind: SelectionKind,
    pub faces: Vec<FaceId>,
    pub edges: Vec<EdgeId>,
    pub vertices: Vec<VertexId>,
    pub boundary_loops: Vec<Vec<VertexId>>,
}
fn empty(kind: SelectionKind) -> QueryResult {
    QueryResult {
        kind,
        faces: vec![],
        edges: vec![],
        vertices: vec![],
        boundary_loops: vec![],
    }
}
fn invalid(s: impl Into<String>) -> ModelError {
    ModelError::Invalid(s.into())
}
fn key(a: VertexId, b: VertexId) -> [VertexId; 2] {
    if a < b { [a, b] } else { [b, a] }
}
fn incidence(m: &PolyMesh) -> Result<BTreeMap<[VertexId; 2], Vec<FaceId>>, ModelError> {
    let mut out: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (&id, f) in &m.faces {
        for ring in f.rings()? {
            for i in 0..ring.len() {
                out.entry(key(ring[i], ring[(i + 1) % ring.len()]))
                    .or_default()
                    .push(id);
            }
        }
    }
    Ok(out)
}
fn normal(m: &PolyMesh, id: FaceId) -> Result<[f64; 3], ModelError> {
    let f = &m.faces[&id];
    let ring = &f.vertices[f.ring_ranges()?[0].clone()];
    let origin = m.vertices[&ring[0]];
    let mut n = [0.; 3];
    for i in 1..ring.len() - 1 {
        let a = std::array::from_fn::<_, 3, _>(|k| {
            f64::from(m.vertices[&ring[i]][k]) - f64::from(origin[k])
        });
        let b = std::array::from_fn::<_, 3, _>(|k| {
            f64::from(m.vertices[&ring[i + 1]][k]) - f64::from(origin[k])
        });
        n[0] += a[1] * b[2] - a[2] * b[1];
        n[1] += a[2] * b[0] - a[0] * b[2];
        n[2] += a[0] * b[1] - a[1] * b[0];
    }
    let length = n.iter().map(|v| v * v).sum::<f64>().sqrt();
    if length == 0. || !length.is_finite() {
        return Err(invalid("invalid polygon normal"));
    }
    Ok(n.map(|v| v / length))
}
pub fn evaluate(mesh: &PolyMesh, query: &Query) -> Result<QueryResult, ModelError> {
    crate::validate(mesh)?;
    match query {
        Query::EdgeLoop { edge } | Query::EdgeRing { edge } => {
            let mut r = empty(SelectionKind::Edges);
            r.edges = if matches!(query, Query::EdgeLoop { .. }) {
                crate::quad_edit::loop_edges(mesh, *edge)?
            } else {
                crate::quad_edit::ring_edges(mesh, *edge)?
            };
            Ok(r)
        }
        Query::VertexBounds { min, max } => {
            if min.iter().chain(max).any(|x| !x.is_finite()) || (0..3).any(|i| min[i] > max[i]) {
                return Err(invalid("vertex bounds require finite ordered bounds"));
            }
            let mut r = empty(SelectionKind::Vertices);
            r.vertices = mesh
                .vertices
                .iter()
                .filter_map(|(&id, p)| {
                    (0..3)
                        .all(|i| f64::from(p[i]) >= min[i] && f64::from(p[i]) <= max[i])
                        .then_some(id)
                })
                .collect();
            Ok(r)
        }
        Query::EdgeBounds { min, max, mode } => {
            if min.iter().chain(max).any(|x| !x.is_finite()) || (0..3).any(|i| min[i] > max[i]) {
                return Err(invalid("edge bounds require finite ordered bounds"));
            }
            let mut r = empty(SelectionKind::Edges);
            for (&id, e) in &mesh.edges {
                let a = mesh.vertices[&e.vertices[0]].map(f64::from);
                let b = mesh.vertices[&e.vertices[1]].map(f64::from);
                let include = match mode {
                    BoundsMode::Contained => {
                        (0..3).all(|i| a[i].min(b[i]) >= min[i] && a[i].max(b[i]) <= max[i])
                    }
                    BoundsMode::Intersects => {
                        (0..3).all(|i| a[i].max(b[i]) >= min[i] && a[i].min(b[i]) <= max[i])
                    }
                };
                if include {
                    r.edges.push(id);
                }
            }
            Ok(r)
        }
        Query::Normal { direction, min_dot } => {
            let mut r = empty(SelectionKind::Faces);
            r.faces = crate::select_normal(mesh, *direction, *min_dot)?;
            Ok(r)
        }
        Query::Material { material } => {
            let mut r = empty(SelectionKind::Faces);
            r.faces = mesh
                .faces
                .iter()
                .filter_map(|(&id, f)| (f.material == *material).then_some(id))
                .collect();
            Ok(r)
        }
        Query::ConnectedFaces {
            seeds,
            material_barrier,
        } => {
            if seeds.is_empty() || seeds.iter().any(|f| !mesh.faces.contains_key(f)) {
                return Err(invalid("connected query needs existing seed faces"));
            }
            let mut neighbors: BTreeMap<FaceId, Vec<FaceId>> = BTreeMap::new();
            for fs in incidence(mesh)?.values() {
                if let [a, b] = fs.as_slice()
                    && (!material_barrier || mesh.faces[a].material == mesh.faces[b].material)
                {
                    neighbors.entry(*a).or_default().push(*b);
                    neighbors.entry(*b).or_default().push(*a);
                }
            }
            let mut visited = seeds.iter().copied().collect::<BTreeSet<_>>();
            let mut queue = VecDeque::from_iter(visited.iter().copied());
            while let Some(f) = queue.pop_front() {
                for &other in neighbors.get(&f).into_iter().flatten() {
                    if visited.insert(other) {
                        queue.push_back(other);
                    }
                }
            }
            let mut r = empty(SelectionKind::Faces);
            r.faces = visited.into_iter().collect();
            Ok(r)
        }
        Query::BoundaryLoops {} => {
            let inc = incidence(mesh)?;
            let boundary = inc
                .iter()
                .filter_map(|(e, fs)| (fs.len() == 1).then_some(*e))
                .collect::<BTreeSet<_>>();
            let mut next = BTreeMap::new();
            for f in mesh.faces.values() {
                for ring in f.rings()? {
                    for k in 0..ring.len() {
                        let a = ring[k];
                        let b = ring[(k + 1) % ring.len()];
                        if boundary.contains(&key(a, b)) && next.insert(a, b).is_some() {
                            return Err(invalid("boundary has ambiguous successor"));
                        }
                    }
                }
            }
            let mut remaining = next.keys().copied().collect::<BTreeSet<_>>();
            let mut loops = vec![];
            while let Some(&start) = remaining.first() {
                let mut current = start;
                let mut loop_vertices = vec![];
                loop {
                    if !remaining.remove(&current) {
                        return Err(invalid("boundary is not a closed simple loop"));
                    }
                    loop_vertices.push(current);
                    current = *next
                        .get(&current)
                        .ok_or_else(|| invalid("open boundary chain"))?;
                    if current == start {
                        break;
                    }
                }
                loops.push(loop_vertices);
            }
            let mut r = empty(SelectionKind::Vertices);
            r.vertices = loops
                .iter()
                .flatten()
                .copied()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            r.edges = mesh
                .edges
                .iter()
                .filter_map(|(&id, e)| {
                    boundary
                        .contains(&key(e.vertices[0], e.vertices[1]))
                        .then_some(id)
                })
                .collect();
            r.boundary_loops = loops;
            Ok(r)
        }
        Query::SharpEdges {
            minimum_angle_degrees,
            include_boundary,
        } => {
            if !minimum_angle_degrees.is_finite() || !(0.0..=180.0).contains(minimum_angle_degrees)
            {
                return Err(invalid("sharp angle must be finite in 0..180 degrees"));
            }
            let cosine = minimum_angle_degrees.to_radians().cos();
            let inc = incidence(mesh)?;
            let normals = mesh
                .faces
                .keys()
                .map(|&f| normal(mesh, f).map(|n| (f, n)))
                .collect::<Result<BTreeMap<_, _>, _>>()?;
            let mut r = empty(SelectionKind::Edges);
            for (&id, e) in &mesh.edges {
                let fs = &inc[&key(e.vertices[0], e.vertices[1])];
                let selected = match fs.as_slice() {
                    [_] => *include_boundary,
                    [a, b] => {
                        normals[a]
                            .iter()
                            .zip(normals[b])
                            .map(|(a, b)| a * b)
                            .sum::<f64>()
                            .clamp(-1., 1.)
                            <= cosine
                    }
                    _ => return Err(invalid("invalid edge incidence")),
                };
                if selected {
                    r.edges.push(id);
                }
            }
            Ok(r)
        }
        Query::FaceBounds { min, max, mode } => {
            if min.iter().chain(max).any(|v| !v.is_finite()) || (0..3).any(|k| min[k] > max[k]) {
                return Err(invalid("finite ordered bounds required"));
            }
            let mut r = empty(SelectionKind::Faces);
            for (&id, f) in &mesh.faces {
                let mut low = [f64::INFINITY; 3];
                let mut high = [f64::NEG_INFINITY; 3];
                for v in &f.vertices {
                    for k in 0..3 {
                        let p = f64::from(mesh.vertices[v][k]);
                        low[k] = low[k].min(p);
                        high[k] = high[k].max(p);
                    }
                }
                let yes = match mode {
                    BoundsMode::Intersects => (0..3).all(|k| high[k] >= min[k] && low[k] <= max[k]),
                    BoundsMode::Contained => (0..3).all(|k| low[k] >= min[k] && high[k] <= max[k]),
                };
                if yes {
                    r.faces.push(id);
                }
            }
            Ok(r)
        }
    }
}
