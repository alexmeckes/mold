//! Local vertex-fan separation with an explicitly displaced side.
use super::*;
type Pair = [VertexId; 2];
type Incidence = BTreeMap<Pair, Vec<(FaceId, VertexId)>>;
struct Topology {
    edges: Incidence,
    faces: BTreeMap<VertexId, BTreeSet<FaceId>>,
    links: BTreeMap<VertexId, Vec<(FaceId, FaceId)>>,
    boundary: BTreeSet<VertexId>,
}
impl Topology {
    fn new(mesh: &PolyMesh) -> Result<Self, ModelError> {
        let mut edges = Incidence::new();
        let mut faces = BTreeMap::<VertexId, BTreeSet<FaceId>>::new();
        for (&id, f) in &mesh.faces {
            for &v in &f.vertices {
                faces.entry(v).or_default().insert(id);
            }
            for (i, j) in f.boundary_corner_pairs()? {
                edges
                    .entry(key([f.vertices[i], f.vertices[j]]))
                    .or_default()
                    .push((id, f.vertices[i]));
            }
        }
        let mut links = BTreeMap::<VertexId, Vec<(FaceId, FaceId)>>::new();
        let mut degree = BTreeMap::<VertexId, usize>::new();
        for (pair, incident) in &edges {
            match incident.as_slice() {
                [_] => {
                    for &v in pair {
                        *degree.entry(v).or_default() += 1;
                    }
                }
                [a, b] if a.1 != b.1 => {
                    for &v in pair {
                        links.entry(v).or_default().push((a.0, b.0));
                    }
                }
                _ => {
                    return Err(unsupported(
                        "rip requires consistently oriented manifold edges",
                    ));
                }
            }
        }
        let topology = Self {
            edges,
            faces,
            links,
            boundary: degree.keys().copied().collect(),
        };
        if degree.values().any(|&n| n != 2)
            || topology
                .faces
                .iter()
                .any(|(&v, faces)| !topology.connected(v, faces))
        {
            return Err(unsupported(
                "rip requires connected manifold vertex fans with zero or two boundary edges",
            ));
        }
        Ok(topology)
    }
    fn connected(&self, vertex: VertexId, faces: &BTreeSet<FaceId>) -> bool {
        let Some(&first) = faces.first() else {
            return false;
        };
        let mut reached = BTreeSet::from([first]);
        loop {
            let before = reached.len();
            for &(a, b) in self.links.get(&vertex).into_iter().flatten() {
                if faces.contains(&a)
                    && faces.contains(&b)
                    && (reached.contains(&a) || reached.contains(&b))
                {
                    reached.extend([a, b]);
                }
            }
            if reached.len() == before {
                return reached == *faces;
            }
        }
    }
}
fn unique<T: Copy + Ord>(
    ids: &[T],
    maximum: usize,
    label: &str,
) -> Result<BTreeSet<T>, ModelError> {
    let set = ids.iter().copied().collect::<BTreeSet<_>>();
    if ids.is_empty() || ids.len() > maximum || set.len() != ids.len() {
        return Err(invalid(format!(
            "rip {label} requires 1..{maximum} unique IDs"
        )));
    }
    Ok(set)
}
fn preflight(
    source: &PolyMesh,
    side_faces: &[FaceId],
    offset: [f32; 3],
) -> Result<(Topology, BTreeSet<FaceId>), ModelError> {
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "rip source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let triangles = source.faces.values().fold(0usize, |n, f| {
        n.saturating_add(
            f.vertices
                .len()
                .saturating_add(2 * f.hole_starts.len())
                .saturating_sub(2),
        )
    });
    if triangles > 16384 {
        return Err(unsupported("rip source exceeds 16384 derived triangles"));
    }
    let side = unique(side_faces, 256, "side faces")?;
    if side.iter().any(|f| !source.faces.contains_key(f)) {
        return Err(invalid("missing rip side face"));
    }
    if offset.iter().any(|v| !v.is_finite()) || offset == [0.; 3] {
        return Err(invalid("rip requires a finite nonzero offset"));
    }
    validate(source)?;
    let topology = Topology::new(source)?;
    let mut reached = BTreeSet::from([*side.first().unwrap()]);
    loop {
        let before = reached.len();
        for incident in topology.edges.values() {
            if let [a, b] = incident.as_slice()
                && side.contains(&a.0)
                && side.contains(&b.0)
                && (reached.contains(&a.0) || reached.contains(&b.0))
            {
                reached.extend([a.0, b.0]);
            }
        }
        if reached.len() == before {
            break;
        }
    }
    if reached != side {
        return Err(unsupported(
            "rip side faces must form one edge-connected patch",
        ));
    }
    Ok((topology, side))
}

pub(crate) fn edges(
    source: &PolyMesh,
    edges: &[EdgeId],
    side_faces: &[FaceId],
    offset: [f32; 3],
) -> Result<OperationPlan, ModelError> {
    let edges = unique(edges, 256, "edges")?;
    let (topology, side) = preflight(source, side_faces, offset)?;
    let mut selected = BTreeSet::new();
    let mut neighbors = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
    for id in edges {
        let e = source
            .edges
            .get(&id)
            .ok_or_else(|| invalid("missing rip edge"))?;
        let pair = key(e.vertices);
        if topology.edges[&pair].len() != 2 {
            return Err(unsupported("rip_edges requires interior edges"));
        }
        selected.insert(pair);
        neighbors.entry(pair[0]).or_default().insert(pair[1]);
        neighbors.entry(pair[1]).or_default().insert(pair[0]);
    }
    let ends = neighbors.values().filter(|n| n.len() == 1).count();
    if neighbors.values().any(|n| n.len() > 2) || !matches!(ends, 0 | 2) {
        return Err(unsupported("rip_edges requires one simple chain or loop"));
    }
    let mut reached = BTreeSet::from([*neighbors.keys().next().unwrap()]);
    loop {
        let before = reached.len();
        for (&a, bs) in &neighbors {
            if reached.contains(&a) {
                reached.extend(bs);
            }
        }
        if reached.len() == before {
            break;
        }
    }
    if reached.len() != neighbors.len() {
        return Err(unsupported("rip_edges selected chain is disconnected"));
    }
    // Interior endpoints stay welded: a slit may terminate without splitting its tip.
    let split = neighbors
        .iter()
        .filter(|(v, n)| n.len() == 2 || topology.boundary.contains(v))
        .map(|(&v, _)| v)
        .collect::<BTreeSet<_>>();
    if split.is_empty() {
        return Err(unsupported(
            "rip_edges needs a chain interior vertex or a boundary endpoint to displace",
        ));
    }
    build(source, &topology, &side, &split, Some(&selected), offset)
}
pub(crate) fn vertices(
    source: &PolyMesh,
    vertices: &[VertexId],
    side_faces: &[FaceId],
    offset: [f32; 3],
) -> Result<OperationPlan, ModelError> {
    let split = unique(vertices, 256, "vertices")?;
    let (topology, side) = preflight(source, side_faces, offset)?;
    build(source, &topology, &side, &split, None, offset)
}
fn build(
    source: &PolyMesh,
    topology: &Topology,
    side: &BTreeSet<FaceId>,
    split: &BTreeSet<VertexId>,
    requested: Option<&BTreeSet<Pair>>,
    offset: [f32; 3],
) -> Result<OperationPlan, ModelError> {
    for &v in split {
        let incident = topology
            .faces
            .get(&v)
            .ok_or_else(|| invalid("rip vertices must be live polygon corners"))?;
        let moved = incident
            .intersection(side)
            .copied()
            .collect::<BTreeSet<_>>();
        let retained = incident.difference(side).copied().collect::<BTreeSet<_>>();
        if !topology.connected(v, &moved) || !topology.connected(v, &retained) {
            return Err(unsupported(
                "rip requires nonempty proper connected moved and retained fans at every split vertex",
            ));
        }
    }
    let frontier = topology
        .edges
        .iter()
        .filter(|(pair, incident)| {
            pair.iter().any(|v| split.contains(v))
                && incident.len() == 2
                && side.contains(&incident[0].0) != side.contains(&incident[1].0)
        })
        .map(|(&pair, _)| pair)
        .collect::<BTreeSet<_>>();
    if requested.is_some_and(|selected| *selected != frontier) {
        return Err(unsupported(
            "rip_edges side fan must tear exactly the requested edges without additional boundaries",
        ));
    }
    if frontier.is_empty() {
        return Err(unsupported(
            "rip needs at least one shared fan boundary to separate",
        ));
    }
    source
        .next_id
        .checked_add((split.len() + source.edges.len()) as u64)
        .ok_or_else(|| invalid("rip ID capacity exhausted"))?;
    let displacement = dot(offset.map(f64::from), offset.map(f64::from)).sqrt();
    let mut mesh = source.clone();
    let mut mapping = BTreeMap::new();
    let mut targets = BTreeMap::new();
    for &v in split {
        let feature = source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .map(|e| {
                let d = sub(
                    source.vertices[&e.vertices[1]],
                    source.vertices[&e.vertices[0]],
                );
                dot(d, d).sqrt()
            })
            .fold(displacement, f64::min);
        let precise =
            std::array::from_fn(|k| f64::from(source.vertices[&v][k]) + f64::from(offset[k]));
        let represented = boundary_extrude::represented(precise, feature)
            .map_err(|e| unsupported(format!("rip placement audit: {e}")))?;
        if represented == source.vertices[&v] {
            return Err(unsupported("rip offset collapses after f32 representation"));
        }
        let child = add_vertex(&mut mesh, represented)?;
        mapping.insert(v, child);
        targets.insert(child, (precise, feature));
    }
    let mut affected = vec![];
    for &id in side {
        let f = mesh.faces.get_mut(&id).unwrap();
        let mut changed = false;
        for v in &mut f.vertices {
            if let Some(&child) = mapping.get(v) {
                *v = child;
                changed = true;
            }
        }
        if changed {
            affected.push(id);
        }
    }
    let mapped = |v: VertexId| mapping.get(&v).copied().unwrap_or(v);
    let mut policies = BTreeMap::new();
    let mut descendants = BTreeSet::new();
    for e in source.edges.values() {
        let pair = key(e.vertices);
        policies.insert(pair, (e.seam, e.crease));
        if e.vertices.iter().any(|v| split.contains(v))
            && topology.edges[&pair]
                .iter()
                .any(|&(id, _)| side.contains(&id))
        {
            let moved = key(e.vertices.map(mapped));
            policies.insert(moved, (e.seam, e.crease));
            descendants.extend([pair, moved]);
        }
    }
    rebuild_edges(&mut mesh)?;
    for e in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(e.vertices)) {
            e.seam = seam;
            e.crease = crease;
        }
    }
    // Audit represented targets against surviving incident lengths as well as source scale.
    for (&v, &(precise, feature)) in &targets {
        let scale = mesh
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .map(|e| {
                let d = sub(mesh.vertices[&e.vertices[1]], mesh.vertices[&e.vertices[0]]);
                dot(d, d).sqrt()
            })
            .fold(feature, f64::min);
        if scale <= 0. || boundary_extrude::represented(precise, scale)? != mesh.vertices[&v] {
            return Err(unsupported(
                "rip candidate placement loses local feature resolution",
            ));
        }
    }
    // Keep every source triangle's orientation; ordinary polygons must remain planar,
    // and explicitly triangulated quads retain their authored diagonal.
    for &id in &affected {
        let before = &source.faces[&id];
        let after = &mesh.faces[&id];
        face_triangles(&mesh, after)?;
        for triangle in face_triangles(source, before)? {
            let a = triangle.map(|i| source.vertices[&before.vertices[i]]);
            let b = triangle.map(|i| mesh.vertices[&after.vertices[i]]);
            let na = cross(sub(a[1], a[0]), sub(a[2], a[0]));
            let nb = cross(sub(b[1], b[0]), sub(b[2], b[0]));
            if dot(na, nb) <= dot(na, na).sqrt() * dot(nb, nb).sqrt() * 1e-8 {
                return Err(unsupported(
                    "rip collapses or inverts an affected source triangle",
                ));
            }
        }
    }
    Topology::new(&mesh)?;
    let ripped_pairs = frontier
        .iter()
        .map(|pair| key(pair.map(mapped)))
        .collect::<BTreeSet<_>>();
    let roles = |pairs: &BTreeSet<Pair>| {
        mesh.edges
            .iter()
            .filter_map(|(&id, e)| pairs.contains(&key(e.vertices)).then_some(id))
            .collect::<Vec<_>>()
    };
    let ripped = roles(&ripped_pairs);
    let retained = roles(&frontier);
    let descendants = roles(&descendants);
    let provenance = affected.iter().map(|&id| (id, vec![id])).collect();
    let mut p = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected)]),
        provenance,
    )?;
    p.vertex_roles
        .insert("duplicated".into(), mapping.values().copied().collect());
    p.vertex_roles
        .insert("retained".into(), mapping.keys().copied().collect());
    p.edge_roles.insert("ripped".into(), ripped);
    p.edge_roles.insert("retained".into(), retained);
    p.edge_roles.insert("descendants".into(), descendants);
    Ok(p)
}
