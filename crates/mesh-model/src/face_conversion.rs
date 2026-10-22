//! Explicit conversion between polygons, triangles and paired diagonal quads.
use super::*;

fn bounded(source: &PolyMesh) -> Result<usize, ModelError> {
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "face conversion source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let mut triangles = 0usize;
    for face in source.faces.values() {
        face.ring_ranges()?;
        triangles += face.vertices.len() + 2 * face.hole_starts.len() - 2;
    }
    if triangles > 16384 {
        return Err(unsupported(
            "face conversion source exceeds 16384 derived triangles",
        ));
    }
    Ok(triangles)
}

/// Publish the existing deterministic surface triangulation, including an
/// explicit quad's stored diagonal. Existing triangles retain their identities.
pub(crate) fn triangulate(
    source: &PolyMesh,
    faces: &[FaceId],
) -> Result<OperationPlan, ModelError> {
    if faces.is_empty() || faces.len() > 256 {
        return Err(invalid("triangulate_faces requires 1..256 faces"));
    }
    bounded(source)?;
    let selected = select_faces(source, faces)?;
    let mut face_count = source.faces.len();
    let mut edge_count = source.edges.len();
    for &id in &selected {
        let face = &source.faces[&id];
        let count = face.vertices.len() + 2 * face.hole_starts.len() - 2;
        face_count += count - 1;
        edge_count += count + face.hole_starts.len() - 1;
    }
    if face_count > 16384 || edge_count > 49152 {
        return Err(unsupported(
            "face conversion result exceeds 16384 faces or 49152 edges",
        ));
    }
    validate(source)?;
    let mut mesh = source.clone();
    let mut output = vec![];
    let mut provenance = BTreeMap::new();
    let old_edges = source
        .edges
        .iter()
        .map(|(&id, edge)| (key(edge.vertices), id))
        .collect::<BTreeMap<_, _>>();
    let mut holes = BTreeMap::<String, BTreeSet<EdgeId>>::new();
    for &id in &selected {
        let parent = &source.faces[&id];
        for (name, ring) in parent
            .hole_names
            .iter()
            .zip(parent.ring_ranges()?.into_iter().skip(1))
        {
            for i in ring.clone() {
                let j = if i + 1 == ring.end { ring.start } else { i + 1 };
                holes
                    .entry(format!("hole.{name}"))
                    .or_default()
                    .insert(old_edges[&key([parent.vertices[i], parent.vertices[j]])]);
            }
        }
        if parent.vertices.len() == 3 && parent.hole_starts.is_empty() {
            output.push(id);
            provenance.insert(id, vec![id]);
            continue;
        }
        let triangles = face_triangles(source, parent)?;
        mesh.faces.remove(&id);
        mesh.game_attributes.uv1.remove(&id);
        mesh.game_attributes.colors.remove(&id);
        for triangle in triangles {
            let vertices = triangle.map(|i| parent.vertices[i]).to_vec();
            let uv = triangle.map(|i| parent.corner_uvs[i]).to_vec();
            let child = add_face(&mut mesh, vertices, uv, parent.material)?;
            mesh.faces.get_mut(&child).unwrap().shading = parent.shading;
            copy_channel(
                &source.game_attributes.uv1,
                &mut mesh.game_attributes.uv1,
                id,
                child,
                &triangle,
            );
            copy_channel(
                &source.game_attributes.colors,
                &mut mesh.game_attributes.colors,
                id,
                child,
                &triangle,
            );
            output.push(child);
            provenance.insert(child, vec![id]);
        }
    }
    rebuild_edges(&mut mesh)?;
    let diagonals = mesh
        .edges
        .keys()
        .filter(|id| !source.edges.contains_key(id))
        .copied()
        .collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), output.clone()),
            ("triangles".into(), output),
        ]),
        provenance,
    )?;
    plan.edge_roles.insert("diagonals".into(), diagonals);
    for (role, ids) in holes {
        plan.edge_roles.insert(role, ids.into_iter().collect());
    }
    Ok(plan)
}

fn copy_channel<const N: usize>(
    input: &BTreeMap<FaceId, Vec<[f32; N]>>,
    output: &mut BTreeMap<FaceId, Vec<[f32; N]>>,
    parent: FaceId,
    child: FaceId,
    corners: &[usize],
) {
    if let Some(values) = input.get(&parent) {
        output.insert(child, corners.iter().map(|&i| values[i]).collect());
    }
}

fn join_channel<const N: usize>(
    input: &BTreeMap<FaceId, Vec<[f32; N]>>,
    source: &PolyMesh,
    parents: [FaceId; 2],
    ring: &[VertexId; 4],
) -> Result<Option<Vec<[f32; N]>>, ModelError> {
    match (input.get(&parents[0]), input.get(&parents[1])) {
        (None, None) => Ok(None),
        (Some(first), Some(second)) => Ok(Some(join_values(
            &source.faces[&parents[0]],
            first,
            &source.faces[&parents[1]],
            second,
            ring,
        )?)),
        _ => Err(unsupported(
            "triangles_to_quads requires matching optional corner channel presence",
        )),
    }
}

/// Copy values exactly. Only shared endpoint continuity is needed because the
/// published quad retains these two exact source triangles as its diagonal.
fn join_values<const N: usize>(
    first: &PolyFace,
    first_values: &[[f32; N]],
    second: &PolyFace,
    second_values: &[[f32; N]],
    ring: &[VertexId; 4],
) -> Result<Vec<[f32; N]>, ModelError> {
    let mut result = vec![];
    for vertex in ring {
        let a = first.vertices.iter().position(|v| v == vertex);
        let b = second.vertices.iter().position(|v| v == vertex);
        if let (Some(a), Some(b)) = (a, b)
            && first_values[a] != second_values[b]
        {
            return Err(unsupported(
                "triangles_to_quads cannot merge discontinuous corner fields",
            ));
        }
        result.push(if let Some(i) = a {
            first_values[i]
        } else {
            second_values[b.unwrap()]
        });
    }
    Ok(result)
}

/// Join only explicitly selected disjoint triangle pairs. The removed logical
/// edge remains the quad's stored ZeroTwo diagonal, even on planar input.
pub(crate) fn join(source: &PolyMesh, edges: &[EdgeId]) -> Result<OperationPlan, ModelError> {
    if edges.is_empty() || edges.len() > 256 {
        return Err(invalid("triangles_to_quads requires 1..256 edges"));
    }
    bounded(source)?;
    let selected = edges.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != edges.len() || selected.iter().any(|id| !source.edges.contains_key(id)) {
        return Err(invalid(
            "triangles_to_quads requires distinct existing edges",
        ));
    }
    validate(source)?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&id, face) in &source.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            incidence
                .entry(key([face.vertices[i], face.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    let mut used = BTreeSet::new();
    let mut pairs = vec![];
    for edge in selected {
        let edge = &source.edges[&edge];
        if edge.seam || edge.crease != 0. {
            return Err(unsupported(
                "triangles_to_quads cannot remove a protected seam or creased edge",
            ));
        }
        let incident = &incidence[&key(edge.vertices)];
        if incident.len() != 2 {
            return Err(unsupported(
                "triangles_to_quads requires an interior edge with two incident triangles",
            ));
        }
        let parents = [incident[0], incident[1]];
        for &id in &parents {
            let face = &source.faces[&id];
            if face.vertices.len() != 3 || !face.hole_starts.is_empty() {
                return Err(unsupported(
                    "triangles_to_quads requires two ordinary triangles per edge",
                ));
            }
            if !used.insert(id) {
                return Err(unsupported(
                    "triangles_to_quads selected pairs must be disjoint in faces",
                ));
            }
        }
        let first = &source.faces[&parents[0]];
        let second = &source.faces[&parents[1]];
        if first.material != second.material || first.shading != second.shading {
            return Err(unsupported(
                "triangles_to_quads requires matching material and shading",
            ));
        }
        let i = (0..3)
            .find(|&i| key([first.vertices[i], first.vertices[(i + 1) % 3]]) == key(edge.vertices))
            .unwrap();
        let [a, b, c] = [
            first.vertices[i],
            first.vertices[(i + 1) % 3],
            first.vertices[(i + 2) % 3],
        ];
        if !(0..3).any(|j| second.vertices[j] == b && second.vertices[(j + 1) % 3] == a) {
            return Err(invalid(
                "triangles_to_quads requires opposite shared edge winding",
            ));
        }
        let d = *second.vertices.iter().find(|&&v| v != a && v != b).unwrap();
        let ring = [a, d, b, c];
        if ring.into_iter().collect::<BTreeSet<_>>().len() != 4 {
            return Err(unsupported(
                "triangles_to_quads pair must have four distinct boundary vertices",
            ));
        }
        let uv = join_values(first, &first.corner_uvs, second, &second.corner_uvs, &ring)?;
        let uv1 = join_channel(&source.game_attributes.uv1, source, parents, &ring)?;
        let colors = join_channel(&source.game_attributes.colors, source, parents, &ring)?;
        let face = PolyFace {
            vertices: ring.to_vec(),
            corner_uvs: uv,
            material: first.material,
            shading: first.shading,
            quad_diagonal: Some(QuadDiagonal::ZeroTwo),
            hole_starts: vec![],
            hole_names: vec![],
        };
        // This checks the exact existing bounded-fold contract against the
        // original shared diagonal; never retry with the other diagonal.
        quad::triangles(source, &face, QuadDiagonal::ZeroTwo)?;
        pairs.push((parents, face, uv1, colors));
    }
    let mut mesh = source.clone();
    let mut output = vec![];
    let mut provenance = BTreeMap::new();
    for (parents, face, uv1, colors) in pairs {
        let id = FaceId(alloc(&mut mesh)?);
        for parent in parents {
            mesh.faces.remove(&parent);
            mesh.game_attributes.uv1.remove(&parent);
            mesh.game_attributes.colors.remove(&parent);
        }
        mesh.faces.insert(id, face);
        if let Some(values) = uv1 {
            mesh.game_attributes.uv1.insert(id, values);
        }
        if let Some(values) = colors {
            mesh.game_attributes.colors.insert(id, values);
        }
        output.push(id);
        provenance.insert(id, parents.to_vec());
    }
    rebuild_edges(&mut mesh)?;
    detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), output.clone()), ("quads".into(), output)]),
        provenance,
    )
}
