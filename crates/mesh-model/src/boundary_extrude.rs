//! Segmented translation of one oriented boundary chain or loop.
use super::*;

pub(crate) fn source_budget(source: &PolyMesh) -> Result<(), ModelError> {
    if source.faces.len() > 4096 || source.vertices.len() > 16384 {
        return Err(unsupported(
            "extrusion source exceeds 4096 faces or 16384 vertices",
        ));
    }
    let triangles = source.faces.values().fold(0usize, |sum, face| {
        sum.saturating_add(
            face.vertices
                .len()
                .saturating_add(face.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    });
    if triangles > 16384 {
        return Err(unsupported("extrusion source exceeds 16384 triangles"));
    }
    validate(source)?;
    Ok(())
}

pub(crate) fn represented(p: [f64; 3], scale: f64) -> Result<[f32; 3], ModelError> {
    represented_or_else(p, scale, |_, _, _| {
        unsupported("extrusion exceeds dimension-relative f32 placement bound")
    })
}

pub(crate) fn represented_or_else(
    p: [f64; 3],
    scale: f64,
    failure: impl FnOnce(usize, f64, f32) -> ModelError,
) -> Result<[f32; 3], ModelError> {
    let q = p.map(|v| v as f32);
    for axis in 0..3 {
        let (a, b) = (p[axis], q[axis]);
        if !b.is_finite() || a.abs() > scale * 1e8 || (a - f64::from(b)).abs() > scale * 2e-6 {
            return Err(failure(axis, a, b));
        }
    }
    Ok(q)
}

/// Each side owns a deterministic unit UV0 chart and, when its owner has UV1,
/// a matching UV1 chart. Colors sample the incident source edge exactly.
pub(crate) fn side(
    source: &PolyMesh,
    out: &mut PolyMesh,
    owner: FaceId,
    endpoints: [VertexId; 2],
    vertices: [VertexId; 4],
) -> Result<FaceId, ModelError> {
    let parent = &source.faces[&owner];
    let id = add_face(
        out,
        vertices.to_vec(),
        vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        parent.material,
    )?;
    let f = out.faces.get_mut(&id).unwrap();
    f.shading = parent.shading;
    f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    // Concave but valid ruled quads may require the other stored diagonal.
    if face_triangles(out, &out.faces[&id]).is_err() {
        out.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
        face_triangles(out, &out.faces[&id])?;
    }
    if source.game_attributes.uv1.contains_key(&owner) {
        out.game_attributes
            .uv1
            .insert(id, out.faces[&id].corner_uvs.clone());
    }
    if let Some(colors) = source.game_attributes.colors.get(&owner) {
        let sample = |v| colors[parent.vertices.iter().position(|&p| p == v).unwrap()];
        out.game_attributes.colors.insert(
            id,
            vec![
                sample(endpoints[0]),
                sample(endpoints[1]),
                sample(endpoints[1]),
                sample(endpoints[0]),
            ],
        );
    }
    Ok(id)
}

pub(crate) fn mark_side_seams(out: &mut PolyMesh, sides: &[FaceId]) -> Result<(), ModelError> {
    rebuild_edges(out)?;
    let mut pairs = BTreeSet::new();
    for id in sides {
        let f = &out.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            pairs.insert(key([f.vertices[i], f.vertices[j]]));
        }
    }
    for e in out.edges.values_mut() {
        if pairs.contains(&key(e.vertices)) {
            e.seam = true;
        }
    }
    Ok(())
}

pub(crate) fn install_edge_role(
    plan: &mut OperationPlan,
    name: &str,
    pairs: &BTreeSet<[VertexId; 2]>,
) {
    plan.edge_roles.insert(
        name.into(),
        plan.topology
            .edges
            .iter()
            .filter_map(|(&id, e)| pairs.contains(&key(e.vertices)).then_some(id))
            .collect(),
    );
}

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    offset: [f32; 3],
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    if offset.iter().any(|v| !v.is_finite()) || offset == [0.; 3] || !(1..=64).contains(&segments) {
        return Err(invalid(
            "boundary extrusion requires finite nonzero offset and 1..64 segments",
        ));
    }
    if edges.is_empty()
        || edges.len() > 1024
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid(
            "boundary extrusion requires 1..1024 distinct edges",
        ));
    }
    source_budget(source)?;
    if edges.len() * segments as usize > 16384 {
        return Err(unsupported(
            "boundary extrusion exceeds 16384 generated faces",
        ));
    }
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("missing boundary extrusion edge"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            let [a, b] = [f.vertices[i], f.vertices[j]];
            if selected.contains(&key([a, b])) {
                incidence.entry(key([a, b])).or_default().push((id, a, b));
            }
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for pair in &selected {
        let incident = &incidence[pair];
        if incident.len() != 1 {
            return Err(unsupported(
                "edge extrusion requires one incident face per selected boundary edge",
            ));
        }
        let (owner, a, b) = incident[0];
        if next.insert(a, b).is_some() || previous.insert(b, a).is_some() {
            return Err(unsupported(
                "boundary extrusion branches or has mixed winding",
            ));
        }
        owners.insert(key([a, b]), owner);
    }
    let starts = next
        .keys()
        .filter(|v| !previous.contains_key(v))
        .copied()
        .collect::<Vec<_>>();
    if starts.len() > 1 {
        return Err(unsupported(
            "boundary extrusion requires one connected chain or loop",
        ));
    }
    let start = starts
        .first()
        .copied()
        .unwrap_or(*next.first_key_value().unwrap().0);
    let mut ordered = vec![];
    let mut cursor = start;
    while let Some(b) = next.remove(&cursor) {
        ordered.push((cursor, b, owners[&key([cursor, b])]));
        cursor = b;
    }
    if !next.is_empty() || (starts.is_empty() && cursor != start) {
        return Err(unsupported(
            "boundary extrusion requires one simple chain or loop",
        ));
    }
    let vertices = ordered
        .iter()
        .flat_map(|&(a, b, _)| [a, b])
        .collect::<BTreeSet<_>>();
    if vertices.len() * segments as usize > 65536 {
        return Err(unsupported(
            "boundary extrusion exceeds 65536 generated vertices",
        ));
    }
    let length = dot(offset.map(f64::from), offset.map(f64::from)).sqrt();
    let min_edge = ordered
        .iter()
        .map(|&(a, b, _)| {
            let d = sub(source.vertices[&b], source.vertices[&a]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    let scale = min_edge.min(length / f64::from(segments));
    let mut mesh = source.clone();
    let mut rings = vec![vertices.iter().map(|&v| (v, v)).collect::<BTreeMap<_, _>>()];
    let mut sides = vec![];
    let mut provenance = BTreeMap::new();
    for segment in 1..=segments {
        let t = f64::from(segment) / f64::from(segments);
        let mut ring = BTreeMap::new();
        for &v in &vertices {
            let p = std::array::from_fn(|k| {
                f64::from(source.vertices[&v][k]) + t * f64::from(offset[k])
            });
            ring.insert(v, add_vertex(&mut mesh, represented(p, scale)?)?);
        }
        let previous = &rings[(segment - 1) as usize];
        for &(a, b, owner) in &ordered {
            let id = side(
                source,
                &mut mesh,
                owner,
                [b, a],
                [previous[&b], previous[&a], ring[&a], ring[&b]],
            )?;
            sides.push(id);
            provenance.insert(id, vec![owner]);
        }
        rings.push(ring);
    }
    mark_side_seams(&mut mesh, &sides)?;
    let inherited = rings
        .iter()
        .skip(1)
        .flat_map(|ring| {
            source.edges.values().filter_map(|edge| {
                Some((
                    key([*ring.get(&edge.vertices[0])?, *ring.get(&edge.vertices[1])?]),
                    edge.crease,
                ))
            })
        })
        .collect::<BTreeMap<_, _>>();
    for edge in mesh.edges.values_mut() {
        if let Some(&crease) = inherited.get(&key(edge.vertices)) {
            edge.crease = crease;
        }
    }
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("sides".into(), sides.clone()),
            ("side_faces".into(), sides),
        ]),
        provenance,
    )?;
    let top = rings.last().unwrap();
    let top_pairs = ordered
        .iter()
        .map(|&(a, b, _)| key([top[&a], top[&b]]))
        .collect();
    install_edge_role(&mut plan, "top", &top_pairs);
    install_edge_role(&mut plan, "root", &selected);
    plan.vertex_roles
        .insert("top".into(), vertices.iter().map(|v| top[v]).collect());
    for (i, ring) in rings.iter().enumerate().skip(1) {
        plan.vertex_roles.insert(
            format!("ring_{i}"),
            vertices.iter().map(|v| ring[v]).collect(),
        );
    }
    Ok(plan)
}
