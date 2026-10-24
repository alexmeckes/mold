//! Bounded sampled graph relief on an existing planar quad disk.
//!
//! The entire connected disk is tensor-refined. This is a compact blended height
//! field, not a constant-width rail bevel or a general automatic quadrangulator.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Node<T = VertexId, S = f64> {
    pub vertex: T,
    pub depth: S,
    pub width: Option<S>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T = VertexId, S = f64> {
    pub width: S,
    pub nodes: Vec<Node<T, S>>,
    pub subdivisions: u32,
    pub max_displacement: S,
}

fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn length(v: [f64; 3]) -> f64 {
    dot(v, v).sqrt()
}
fn projection(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> (f64, f64) {
    let ab = difference(b, a);
    let t = (dot(difference(p, a), ab) / dot(ab, ab)).clamp(0., 1.);
    let closest = std::array::from_fn(|k| a[k] + t * ab[k]);
    (t, length(difference(p, closest)))
}

struct Graph {
    graph: BTreeMap<VertexId, BTreeSet<VertexId>>,
    pairs: Vec<[VertexId; 2]>,
    nodes: BTreeMap<VertexId, (f64, f64)>,
}
struct Domain {
    faces: Vec<FaceId>,
    normal: [f64; 3],
    scale: f64,
}
struct Sampled {
    mesh: PolyMesh,
    targets: BTreeMap<VertexId, [f64; 3]>,
    affected: BTreeSet<VertexId>,
    junction_vertices: BTreeSet<VertexId>,
    transition_vertices: BTreeSet<VertexId>,
    centerline: Vec<BTreeSet<[VertexId; 2]>>,
    faces: Vec<FaceId>,
    provenance: BTreeMap<FaceId, Vec<FaceId>>,
}
/// Build compact blended relief with a fixed outer boundary and shared quads.
pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let graph = prepare_graph(source, edges, params)?;
    let domain = prepare_domain(source, &graph)?;
    let (refined, edge_samples) =
        face_subdivide::build_with_edge_samples(source, &domain.faces, params.subdivisions)?;
    let sampled = sample_field(source, params, &graph, &domain, refined, &edge_samples)?;
    finish(source, params, &graph, &domain, sampled)
}
fn prepare_graph(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<Graph, ModelError> {
    if !(2..=64).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || !(2..=65).contains(&params.nodes.len())
        || !(4..=16).contains(&params.subdivisions)
        || !params.subdivisions.is_multiple_of(2)
        || !params.width.is_finite()
        || params.width <= 0.
        || !params.max_displacement.is_finite()
        || params.max_displacement <= 0.
    {
        return Err(invalid(
            "quad detail graph requires 2..64 distinct edges, 2..65 nodes, even 4..16 subdivisions and positive finite width/displacement bounds",
        ));
    }
    boundary_extrude::source_budget(source)?;
    if source.edges.len() > 32768 {
        return Err(unsupported("quad detail graph source edge budget exceeded"));
    }
    let mut graph: BTreeMap<VertexId, BTreeSet<VertexId>> = BTreeMap::new();
    let mut pairs = Vec::new();
    for id in edges {
        let e = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing quad detail graph edge"))?;
        for (a, b) in [
            (e.vertices[0], e.vertices[1]),
            (e.vertices[1], e.vertices[0]),
        ] {
            graph.entry(a).or_default().insert(b);
        }
        pairs.push(e.vertices);
    }
    if graph.values().any(|v| v.len() > 4) || !graph.values().any(|v| v.len() >= 3) {
        return Err(unsupported(
            "quad detail graph requires a degree-three/four junction and maximum degree four",
        ));
    }
    let mut visited = BTreeSet::new();
    let mut queue = vec![*graph.keys().next().unwrap()];
    while let Some(v) = queue.pop() {
        if visited.insert(v) {
            queue.extend(&graph[&v]);
        }
    }
    if visited.len() != graph.len() {
        return Err(unsupported("quad detail graph must be connected"));
    }
    let mut nodes = BTreeMap::new();
    for n in &params.nodes {
        let width = n.width.unwrap_or(params.width);
        if !n.depth.is_finite()
            || n.depth.abs() > params.max_displacement
            || !width.is_finite()
            || width <= 0.
            || nodes.insert(n.vertex, (n.depth, width)).is_some()
        {
            return Err(invalid(
                "quad detail graph nodes require distinct vertices, finite bounded depths and positive finite widths",
            ));
        }
    }
    if nodes.keys().copied().collect::<BTreeSet<_>>() != graph.keys().copied().collect() {
        return Err(invalid(
            "quad detail graph needs exactly one node for every graph vertex",
        ));
    }
    Ok(Graph {
        graph,
        pairs,
        nodes,
    })
}
fn prepare_domain(source: &PolyMesh, data: &Graph) -> Result<Domain, ModelError> {
    let Graph {
        graph,
        pairs,
        nodes,
    } = data;
    let mut owners: BTreeMap<[VertexId; 2], Vec<FaceId>> = BTreeMap::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            owners
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    if pairs
        .iter()
        .any(|p| owners.get(&key(*p)).is_none_or(|v| v.len() != 2))
    {
        return Err(unsupported(
            "quad detail graph edges must have two face owners",
        ));
    }
    let mut component = BTreeSet::new();
    let mut queue = vec![owners[&key(pairs[0])][0]];
    while let Some(f) = queue.pop() {
        if component.insert(f) {
            if component.len() > 256 {
                return Err(unsupported("quad detail graph component exceeds 256 faces"));
            }
            let face = &source.faces[&f];
            if face.vertices.len() != 4
                || !face.hole_starts.is_empty()
                || face.quad_diagonal.is_some()
            {
                return Err(unsupported(
                    "quad detail graph component needs ordinary convex planar quads",
                ));
            }
            for (i, j) in face.boundary_corner_pairs()? {
                queue.extend(&owners[&key([face.vertices[i], face.vertices[j]])]);
            }
        }
    }
    if pairs
        .iter()
        .any(|p| owners[&key(*p)].iter().any(|f| !component.contains(f)))
    {
        return Err(unsupported(
            "quad detail graph must belong to one quad component",
        ));
    }
    let quads = component
        .iter()
        .map(|f| source.faces[f].vertices.clone())
        .collect::<Vec<_>>();
    let (boundary, _) = quad_junction::disk(&quads, None)?;
    if boundary.iter().any(|v| graph.contains_key(v)) {
        return Err(unsupported(
            "quad detail graph nodes must be interior to the disk",
        ));
    }
    let first = *component.first().unwrap();
    let normal = quad_chain_bevel::source_normal(source, first)?;
    let origin = source.vertices[&source.faces[&first].vertices[0]].map(f64::from);
    let scale = pairs
        .iter()
        .map(|p| length(sub(source.vertices[&p[0]], source.vertices[&p[1]])))
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. {
        return Err(unsupported("quad detail graph has collapsed source edges"));
    }
    for f in &component {
        for v in &source.faces[f].vertices {
            if dot(
                difference(source.vertices[v].map(f64::from), origin),
                normal,
            )
            .abs()
                > scale * 2e-6
            {
                return Err(unsupported(
                    "quad detail graph component must lie in one plane",
                ));
            }
        }
        if dot(quad_chain_bevel::source_normal(source, *f)?, normal) < 1. - 1e-8 {
            return Err(unsupported(
                "quad detail graph needs consistently oriented planar faces",
            ));
        }
    }
    // A conservative continuous clearance uses the larger endpoint width. On
    // this validated planar disk, distinct graph/boundary edges cannot cross;
    // their minimum distance therefore occurs at an endpoint projection.
    for pair in pairs {
        let a = source.vertices[&pair[0]].map(f64::from);
        let b = source.vertices[&pair[1]].map(f64::from);
        let width = nodes[&pair[0]].1.max(nodes[&pair[1]].1);
        for i in 0..boundary.len() {
            let c = source.vertices[&boundary[i]].map(f64::from);
            let d = source.vertices[&boundary[(i + 1) % boundary.len()]].map(f64::from);
            let clearance = projection(a, c, d)
                .1
                .min(projection(b, c, d).1)
                .min(projection(c, a, b).1)
                .min(projection(d, a, b).1);
            if clearance < width {
                return Err(unsupported(
                    "quad detail graph support must clear the entire fixed disk boundary",
                ));
            }
        }
    }
    let faces = component.iter().copied().collect::<Vec<_>>();
    Ok(Domain {
        faces,
        normal,
        scale,
    })
}
fn sample_field(
    source: &PolyMesh,
    params: &Params,
    data: &Graph,
    domain: &Domain,
    refined: OperationPlan,
    edge_samples: &face_subdivide::EdgeSamples,
) -> Result<Sampled, ModelError> {
    let Graph {
        graph,
        pairs,
        nodes,
    } = data;
    let normal = domain.normal;
    let scale = domain.scale;
    let mut mesh = refined.topology;
    let mut targets = BTreeMap::new();
    let mut affected = BTreeSet::new();
    let mut junction_vertices = BTreeSet::new();
    let mut transition_vertices = BTreeSet::new();
    let centerline = pairs
        .iter()
        .map(|pair| {
            edge_samples[&key(*pair)]
                .windows(2)
                .map(|p| key([p[0], p[1]]))
                .collect()
        })
        .collect();
    let mut refined_owners: BTreeMap<[VertexId; 2], usize> = BTreeMap::new();
    for id in &refined.output_roles["faces"] {
        let f = &mesh.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            *refined_owners
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default() += 1;
        }
    }
    let fixed = refined_owners
        .iter()
        .filter(|(_, n)| **n == 1)
        .flat_map(|(p, _)| p.iter().copied())
        .collect::<BTreeSet<_>>();
    let component_vertices = refined.output_roles["faces"]
        .iter()
        .flat_map(|f| mesh.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    for v in component_vertices {
        let p = mesh.vertices[&v].map(f64::from);
        let mut weighted_depth = 0.;
        let mut weight_sum = 0.;
        let mut exterior = 1.;
        for pair in pairs {
            let (t, d) = projection(
                p,
                source.vertices[&pair[0]].map(f64::from),
                source.vertices[&pair[1]].map(f64::from),
            );
            let s = t * t * (3. - 2. * t);
            let (da, wa) = nodes[&pair[0]];
            let (db, wb) = nodes[&pair[1]];
            let width = wa + (wb - wa) * s;
            if d < width {
                let w = (1. - (d / width).powi(2)).powi(2);
                weighted_depth += w * (da + (db - da) * s);
                weight_sum += w;
                exterior *= 1. - w;
                if da != db || wa != wb {
                    transition_vertices.insert(v);
                }
                if pair.iter().any(|a| {
                    graph[a].len() >= 3
                        && length(difference(p, source.vertices[a].map(f64::from))) < width
                }) {
                    junction_vertices.insert(v);
                }
            }
        }
        let depth = if weight_sum > 0. {
            weighted_depth / weight_sum * (1. - exterior)
        } else {
            0.
        };
        if fixed.contains(&v) && depth.abs() > scale * 1e-12 {
            return Err(unsupported(
                "quad detail graph nonzero support reaches fixed disk boundary",
            ));
        }
        let depth = if fixed.contains(&v) { 0. } else { depth };
        if !depth.is_finite() || depth.abs() > params.max_displacement {
            return Err(unsupported(
                "quad detail graph displacement exceeds authored bound",
            ));
        }
        let target = std::array::from_fn(|k| p[k] + normal[k] * depth);
        let represented =
            boundary_extrude::represented(target, scale / f64::from(params.subdivisions))?;
        let movement = length(difference(represented.map(f64::from), p));
        if movement > params.max_displacement {
            return Err(unsupported(
                "quad detail graph represented displacement exceeds authored bound",
            ));
        }
        if depth != 0. {
            affected.insert(v);
        }
        mesh.vertices.insert(v, represented);
        targets.insert(v, target);
    }
    Ok(Sampled {
        mesh,
        targets,
        affected,
        junction_vertices,
        transition_vertices,
        centerline,
        faces: refined.output_roles["faces"].clone(),
        provenance: refined.provenance,
    })
}
fn finish(
    source: &PolyMesh,
    params: &Params,
    data: &Graph,
    domain: &Domain,
    sampled: Sampled,
) -> Result<OperationPlan, ModelError> {
    let Graph { graph, .. } = data;
    let normal = domain.normal;
    let Sampled {
        mut mesh,
        targets,
        affected,
        junction_vertices,
        transition_vertices,
        centerline,
        faces,
        provenance,
    } = sampled;
    let mut detail = vec![];
    let mut junctions = vec![];
    let mut transitions = vec![];
    for &id in &faces {
        let f = mesh.faces.get_mut(&id).unwrap();
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        if f.vertices.iter().any(|v| affected.contains(v)) {
            detail.push(id);
        }
        if f.vertices.iter().any(|v| junction_vertices.contains(v)) {
            junctions.push(id);
        }
        if f.vertices.iter().any(|v| transition_vertices.contains(v)) {
            transitions.push(id);
        }
        if quad_chain_bevel::audit_face(&mesh, id, &targets, normal).is_err() {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
        }
        quad_chain_bevel::audit_face(&mesh, id, &targets, normal)?;
    }
    boundary_resample::audit(&mesh, &targets, &faces)?;
    let mut result = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), faces.clone()),
            ("detail".into(), detail),
            ("junctions".into(), junctions),
            ("transitions".into(), transitions),
        ]),
        provenance,
    )?;
    result.vertex_roles.insert(
        "nodes".into(),
        params.nodes.iter().map(|n| n.vertex).collect(),
    );
    result.vertex_roles.insert(
        "junctions".into(),
        graph
            .iter()
            .filter(|(_, v)| v.len() >= 3)
            .map(|(v, _)| *v)
            .collect(),
    );
    for (i, n) in params.nodes.iter().enumerate() {
        result
            .vertex_roles
            .insert(format!("node_{i}"), vec![n.vertex]);
    }
    let mut all = BTreeSet::new();
    for (i, pairs) in centerline.iter().enumerate() {
        let ids = result
            .topology
            .edges
            .iter()
            .filter(|(_, e)| pairs.contains(&key(e.vertices)))
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        all.extend(&ids);
        result.edge_roles.insert(format!("graph_{i}"), ids);
    }
    result
        .edge_roles
        .insert("graph".into(), all.into_iter().collect());
    Ok(result)
}
