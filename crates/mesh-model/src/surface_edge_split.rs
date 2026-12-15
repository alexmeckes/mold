//! Opt-in conforming boundary cuts that retain declared physical quad surfaces.
use super::*;

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    fractions: &[f32],
) -> Result<OperationPlan, ModelError> {
    // Validate the public request before allocating the private conversion.
    if edges.is_empty() || edges.len() > 256 || fractions.is_empty() || fractions.len() > 32 {
        return Err(unsupported(
            "split_surface_edges needs 1..256 edges and 1..32 fractions",
        ));
    }
    if edges.iter().copied().collect::<BTreeSet<_>>().len() != edges.len()
        || fractions
            .iter()
            .any(|t| !t.is_finite() || *t <= 0. || *t >= 1.)
        || fractions.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(invalid(
            "split_surface_edges needs distinct edges and strictly ordered finite 0 < fractions < 1",
        ));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "split_surface_edges source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    if derived_count(source)? > 16384 {
        return Err(unsupported(
            "split_surface_edges source exceeds 16384 triangles",
        ));
    }
    validate(source)?;
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("missing split surface edge"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut explicit = vec![];
    for (&id, face) in &source.faces {
        if face.quad_diagonal.is_some()
            && face
                .boundary_corner_pairs()?
                .iter()
                .any(|&(i, j)| selected.contains(&key([face.vertices[i], face.vertices[j]])))
        {
            explicit.push(id);
        }
    }

    // Only affected explicit faces are published as their stored triangles.
    // Keep ancestry separate from the intermediate planner's identity mapping.
    let mut intermediate = source.clone();
    let mut original = BTreeMap::new();
    for id in explicit {
        for child in publish_triangles(source, &mut intermediate, id)? {
            original.insert(child, id);
        }
    }
    rebuild_edges(&mut intermediate)?;
    // A converted quad adds just one face. The private allowance is bounded by
    // the original 4096-face budget plus at most all 4096 declared source faces;
    // all other split placement, topology and resource guards stay unchanged.
    let split = edge_split::build_surface_intermediate(&intermediate, edges, fractions)?;
    let mut mesh = split.topology;
    let mut faces = split.output_roles["faces"]
        .iter()
        .copied()
        .filter(|id| !original.contains_key(id))
        .collect::<Vec<_>>();
    let mut provenance = faces
        .iter()
        .map(|&id| (id, vec![id]))
        .collect::<BTreeMap<_, _>>();
    let mut physical = vec![];
    // A split triangle can now be a planar polygon with collinear boundary
    // samples. Triangulate it within its own immutable source triangle, so a
    // non-affine quad channel can never be interpolated across the other fold.
    let split_mesh = mesh.clone();
    for (id, parent) in original {
        for child in publish_triangles(&split_mesh, &mut mesh, id)? {
            physical.push(child);
            faces.push(child);
            provenance.insert(child, vec![parent]);
        }
    }
    rebuild_edges(&mut mesh)?;
    if mesh.faces.len() > 16384 || mesh.vertices.len() > 32768 || mesh.edges.len() > 49152 {
        return Err(unsupported(
            "split_surface_edges result exceeds 16384 faces, 32768 vertices or 49152 edges",
        ));
    }
    if derived_count(&mesh)? > 32768 {
        return Err(unsupported(
            "split_surface_edges result exceeds 32768 triangles",
        ));
    }
    let descendants = split.edge_roles["descendants"].clone();
    let descendants_set = descendants.iter().copied().collect::<BTreeSet<_>>();
    let diagonals = mesh
        .edges
        .keys()
        .filter(|id| !source.edges.contains_key(id) && !descendants_set.contains(id))
        .copied()
        .collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), faces),
            ("physical_triangles".into(), physical),
        ]),
        provenance,
    )?;
    plan.vertex_roles
        .insert("inserted".into(), split.vertex_roles["inserted"].clone());
    plan.edge_roles.insert("descendants".into(), descendants);
    plan.edge_roles.insert("diagonals".into(), diagonals);
    Ok(plan)
}

fn derived_count(mesh: &PolyMesh) -> Result<usize, ModelError> {
    mesh.faces.values().try_fold(0usize, |count, face| {
        face.ring_ranges()?;
        Ok(count.saturating_add(
            face.vertices
                .len()
                .saturating_add(face.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        ))
    })
}

/// Local topology-only conversion using the same stored triangulation as the
/// public conversion operation. Source and output are separate so field reads
/// always refer to the exact originating corner domain.
fn publish_triangles(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    id: FaceId,
) -> Result<Vec<FaceId>, ModelError> {
    let face = &source.faces[&id];
    if face.vertices.len() == 3 && face.hole_starts.is_empty() {
        return Ok(vec![id]);
    }
    let triangles = face_triangles(source, face)?;
    mesh.faces.remove(&id);
    mesh.game_attributes.uv1.remove(&id);
    mesh.game_attributes.colors.remove(&id);
    let mut children = vec![];
    for corners in triangles {
        let child = add_face(
            mesh,
            corners.map(|i| face.vertices[i]).to_vec(),
            corners.map(|i| face.corner_uvs[i]).to_vec(),
            face.material,
        )?;
        mesh.faces.get_mut(&child).unwrap().shading = face.shading;
        let weights = corners.map(|i| vec![(i, 1.)]);
        attribute_transfer::corners(source, mesh, id, child, &weights);
        children.push(child);
    }
    Ok(children)
}
