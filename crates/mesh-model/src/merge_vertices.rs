//! Bounded polygon welds with explicit survivor and corner policies.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    Vertex { vertex: VertexId },
    Position { position: [f32; 3] },
}

// A manifold vertex has one connected incident face fan and zero or two boundary
// edges. Checking only edge multiplicity would admit pinched/bow-tie welds.
pub(crate) fn manifold(mesh: &PolyMesh) -> Result<(), ModelError> {
    let mut edges = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId)>>::new();
    let mut faces = BTreeMap::<VertexId, BTreeSet<FaceId>>::new();
    for (&id, f) in &mesh.faces {
        for &v in &f.vertices {
            faces.entry(v).or_default().insert(id);
        }
        for (i, j) in f.boundary_corner_pairs()? {
            let a = f.vertices[i];
            let b = f.vertices[j];
            edges.entry(key([a, b])).or_default().push((id, a));
        }
    }
    let mut adjacency = BTreeMap::<VertexId, Vec<(FaceId, FaceId)>>::new();
    let mut boundary = BTreeMap::<VertexId, usize>::new();
    for (pair, incident) in edges {
        match incident.as_slice() {
            [_] => {
                for v in pair {
                    *boundary.entry(v).or_default() += 1;
                }
            }
            [a, b] if a.1 != b.1 => {
                for v in pair {
                    adjacency.entry(v).or_default().push((a.0, b.0));
                }
            }
            _ => {
                return Err(unsupported(
                    "merge_vertices requires oriented manifold edges",
                ));
            }
        }
    }
    for (v, incident) in faces {
        let degree = boundary.get(&v).copied().unwrap_or(0);
        if degree != 0 && degree != 2 {
            return Err(unsupported(
                "merge_vertices would create a nonmanifold boundary vertex",
            ));
        }
        let mut reached = BTreeSet::from([*incident.first().unwrap()]);
        loop {
            let before = reached.len();
            for &(a, b) in adjacency.get(&v).into_iter().flatten() {
                if reached.contains(&a) || reached.contains(&b) {
                    reached.extend([a, b]);
                }
            }
            if reached.len() == before {
                break;
            }
        }
        if reached != incident {
            return Err(unsupported(
                "merge_vertices requires a connected manifold vertex fan",
            ));
        }
    }
    Ok(())
}

fn normal(mesh: &PolyMesh, f: &PolyFace) -> Result<[f64; 3], ModelError> {
    let mut n = [0.; 3];
    for t in face_triangles(mesh, f)? {
        let [a, b, c] = t.map(|i| mesh.vertices[&f.vertices[i]]);
        let q = cross(sub(b, a), sub(c, a));
        for k in 0..3 {
            n[k] += q[k];
        }
    }
    Ok(n)
}

pub(crate) fn build(
    source: &PolyMesh,
    vertices: &[VertexId],
    target: &Target,
) -> Result<OperationPlan, ModelError> {
    if vertices.is_empty()
        || vertices.len() > 64
        || vertices.iter().copied().collect::<BTreeSet<_>>().len() != vertices.len()
    {
        return Err(invalid(
            "merge_vertices needs 1..64 distinct selected vertices",
        ));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 {
        return Err(unsupported(
            "merge_vertices source exceeds 4096 faces or 16384 vertices",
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
        return Err(unsupported("merge_vertices source exceeds 16384 triangles"));
    }
    validate(source)?;
    manifold(source)?;
    let mut selected = vertices.iter().copied().collect::<BTreeSet<_>>();
    let (survivor, position) = match *target {
        Target::Vertex { vertex } => {
            selected.insert(vertex);
            (
                vertex,
                *source
                    .vertices
                    .get(&vertex)
                    .ok_or_else(|| invalid("missing merge target vertex"))?,
            )
        }
        Target::Position { position } => (*selected.first().unwrap(), position),
    };
    if !(2..=64).contains(&selected.len())
        || selected.iter().any(|v| !source.vertices.contains_key(v))
        || position.iter().any(|v| !v.is_finite())
    {
        return Err(invalid(
            "merge_vertices needs 2..64 existing vertices including its finite target",
        ));
    }
    let mut connected = BTreeSet::from([*selected.first().unwrap()]);
    loop {
        let before = connected.len();
        for e in source.edges.values() {
            if e.vertices.iter().all(|v| selected.contains(v))
                && e.vertices.iter().any(|v| connected.contains(v))
            {
                connected.extend(e.vertices);
            }
        }
        if connected.len() == before {
            break;
        }
    }
    if connected != selected {
        return Err(unsupported(
            "merge_vertices weld set must be edge-connected",
        ));
    }
    let mapped = |v: VertexId| if selected.contains(&v) { survivor } else { v };
    let mut policies = BTreeMap::new();
    for e in source.edges.values() {
        let pair = e.vertices.map(mapped);
        if pair[0] == pair[1] {
            if e.seam || e.crease != 0. {
                return Err(unsupported(
                    "merge_vertices cannot remove a seam or creased edge",
                ));
            }
            continue;
        }
        let policy = (e.seam, e.crease);
        if policies
            .insert(key(pair), policy)
            .is_some_and(|old| old != policy)
        {
            return Err(unsupported("merge_vertices rewired edge policies conflict"));
        }
    }
    let mut mesh = source.clone();
    mesh.vertices.insert(survivor, position);
    for &v in &selected {
        if v != survivor {
            mesh.vertices.remove(&v);
        }
    }
    let mut affected = vec![];
    for (&id, f) in &source.faces {
        if !f.vertices.iter().any(|v| selected.contains(v)) {
            continue;
        }
        if f.quad_diagonal.is_some() {
            return Err(unsupported(
                "merge_vertices requires ordinary planar incident faces; explicit warped quads are unsupported",
            ));
        }
        let mut kept = vec![];
        let mut starts = vec![];
        for (ri, ring) in f.ring_ranges()?.into_iter().enumerate() {
            if ri != 0 {
                starts.push(kept.len() as u32);
            }
            let mut groups: Vec<Vec<usize>> = vec![];
            for i in ring {
                if groups
                    .last()
                    .is_some_and(|g| mapped(f.vertices[g[0]]) == mapped(f.vertices[i]))
                {
                    groups.last_mut().unwrap().push(i);
                } else {
                    groups.push(vec![i]);
                }
            }
            if groups.len() > 1
                && mapped(f.vertices[groups[0][0]]) == mapped(f.vertices[groups.last().unwrap()[0]])
            {
                let tail = groups.pop().unwrap();
                groups[0].extend(tail);
            }
            if groups.len() < 3 {
                return Err(unsupported(
                    "merge_vertices preserves every face and hole: a collapsed ring would have fewer than three corners",
                ));
            }
            for group in groups {
                let i = group
                    .iter()
                    .copied()
                    .find(|&i| f.vertices[i] == survivor)
                    .unwrap_or_else(|| *group.iter().min_by_key(|&&i| f.vertices[i]).unwrap());
                kept.push(i);
            }
        }
        let out = mesh.faces.get_mut(&id).unwrap();
        out.vertices = kept.iter().map(|&i| mapped(f.vertices[i])).collect();
        if out.vertices.iter().copied().collect::<BTreeSet<_>>().len() != out.vertices.len() {
            return Err(unsupported(
                "merge_vertices creates repeated nonadjacent face vertices or joins separate rings",
            ));
        }
        out.hole_starts = starts;
        out.corner_uvs = kept.iter().map(|&i| f.corner_uvs[i]).collect();
        let weights = kept.iter().map(|&i| vec![(i, 1.)]).collect::<Vec<_>>();
        attribute_transfer::corners(source, &mut mesh, id, id, &weights);
        let a = normal(source, f)?;
        let b = normal(&mesh, &mesh.faces[&id])?;
        if dot(a, b) <= dot(a, a).sqrt() * dot(b, b).sqrt() * 1e-6 {
            return Err(unsupported(
                "merge_vertices inverts or degenerates an incident face",
            ));
        }
        // Target positions already arrive as f32. Audit their local resolution
        // against every surviving incident segment instead of an absolute epsilon.
        let out = &mesh.faces[&id];
        let scale = out
            .boundary_corner_pairs()?
            .into_iter()
            .map(|(i, j)| {
                let d = sub(
                    mesh.vertices[&out.vertices[i]],
                    mesh.vertices[&out.vertices[j]],
                );
                dot(d, d).sqrt()
            })
            .fold(f64::INFINITY, f64::min);
        if scale <= 0.
            || position
                .iter()
                .any(|&p| f64::from(p).abs() * f64::from(f32::EPSILON) > scale * 2e-6)
        {
            return Err(unsupported(
                "merge_vertices dimension-relative f32 target resolution audit failed",
            ));
        }
        affected.push(id);
    }
    rebuild_edges(&mut mesh)?;
    for e in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(e.vertices)) {
            e.seam = seam;
            e.crease = crease;
        }
    }
    manifold(&mesh)?;
    let provenance = affected.iter().map(|&id| (id, vec![id])).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected)]),
        provenance,
    )?;
    plan.vertex_roles.insert("merged".into(), vec![survivor]);
    Ok(plan)
}
