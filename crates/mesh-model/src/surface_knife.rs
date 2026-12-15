//! Opt-in cuts on represented physical surfaces. Explicit quads are expanded
//! privately along their declared diagonal, and the final plan refers only to
//! the caller's source. Ordinary polygons retain the affine knife contract.
use super::*;

pub(crate) fn build_path(
    source: &PolyMesh,
    faces: &[FaceId],
    points: &[[f32; 3]],
) -> Result<OperationPlan, ModelError> {
    build(source, faces, points, false)
}

pub(crate) fn build_loop(
    source: &PolyMesh,
    faces: &[FaceId],
    points: &[[f32; 3]],
) -> Result<OperationPlan, ModelError> {
    if points.len() < 4 || points.first() != points.last() {
        return Err(invalid(
            "cut_surface_loop requires at least three segments and an explicitly repeated first point",
        ));
    }
    build(source, faces, points, true)
}

fn incidence(
    mesh: &PolyMesh,
    faces: &BTreeSet<FaceId>,
) -> Result<BTreeMap<[VertexId; 2], Vec<FaceId>>, ModelError> {
    let mut result = BTreeMap::<_, Vec<_>>::new();
    for &id in faces {
        let face = &mesh.faces[&id];
        for (i, j) in face.boundary_corner_pairs()? {
            result
                .entry(key([face.vertices[i], face.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    Ok(result)
}

fn components(
    faces: &BTreeSet<FaceId>,
    incidence: &BTreeMap<[VertexId; 2], Vec<FaceId>>,
    barriers: &BTreeSet<[VertexId; 2]>,
) -> Vec<BTreeSet<FaceId>> {
    let mut neighbors = faces
        .iter()
        .map(|&id| (id, Vec::new()))
        .collect::<BTreeMap<_, _>>();
    for (edge, incident) in incidence {
        if incident.len() == 2 && !barriers.contains(edge) {
            neighbors.get_mut(&incident[0]).unwrap().push(incident[1]);
            neighbors.get_mut(&incident[1]).unwrap().push(incident[0]);
        }
    }
    let mut remaining = faces.clone();
    let mut result = vec![];
    while let Some(&start) = remaining.first() {
        remaining.remove(&start);
        let mut found = BTreeSet::from([start]);
        let mut pending = vec![start];
        while let Some(face) = pending.pop() {
            for &next in &neighbors[&face] {
                if remaining.remove(&next) {
                    found.insert(next);
                    pending.push(next);
                }
            }
        }
        result.push(found);
    }
    result
}

fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    points: &[[f32; 3]],
    closed_region: bool,
) -> Result<OperationPlan, ModelError> {
    if faces.is_empty()
        || faces.len() > 128
        || points.len() < 2
        || points.len() > 65
        || points.iter().flatten().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "surface knife requires 1..128 faces and 2..65 finite points",
        ));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != faces.len() || selected.iter().any(|id| !source.faces.contains_key(id)) {
        return Err(invalid("surface knife requires unique live faces"));
    }
    // Apply source budgets before adding any private physical faces. The knife
    // below checks its normal result/piece/precision bounds on that view.
    dissolve::preflight(source)?;
    let selected_edges = incidence(source, &selected)?;
    if closed_region
        && (!selected_edges.values().any(|f| f.len() == 1)
            || components(&selected, &selected_edges, &BTreeSet::new()).len() != 1)
    {
        return Err(unsupported(
            "cut_surface_loop requires one connected selected domain with a perimeter",
        ));
    }

    // An intersection on the selected perimeter must conform the physical
    // triangle on its other side, including an unselected explicit quad.
    let converted = source
        .faces
        .iter()
        .filter_map(|(&id, face)| {
            face.quad_diagonal?;
            let touching = selected.contains(&id)
                || face.boundary_corner_pairs().ok()?.iter().any(|&(i, j)| {
                    selected_edges.contains_key(&key([face.vertices[i], face.vertices[j]]))
                });
            touching.then_some(id)
        })
        .collect::<Vec<_>>();
    let mut physical = source.clone();
    let mut ancestry = source
        .faces
        .keys()
        .map(|&id| (id, id))
        .collect::<BTreeMap<_, _>>();
    let mut physical_selected = selected.clone();
    let mut converted_children = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for &id in &converted {
        let parent = &source.faces[&id];
        physical.faces.remove(&id);
        physical.game_attributes.uv1.remove(&id);
        physical.game_attributes.colors.remove(&id);
        physical_selected.remove(&id);
        for triangle in face_triangles(source, parent)? {
            let child = add_face(
                &mut physical,
                triangle.map(|i| parent.vertices[i]).to_vec(),
                triangle.map(|i| parent.corner_uvs[i]).to_vec(),
                parent.material,
            )?;
            physical.faces.get_mut(&child).unwrap().shading = parent.shading;
            attribute_transfer::corners(
                source,
                &mut physical,
                id,
                child,
                &triangle.map(|i| vec![(i, 1.)]),
            );
            ancestry.insert(child, id);
            converted_children.entry(id).or_default().push(child);
            if selected.contains(&id) {
                physical_selected.insert(child);
            }
        }
    }
    rebuild_edges(&mut physical)?;
    let cut = knife_path::build_surface(
        &physical,
        &physical_selected.iter().copied().collect::<Vec<_>>(),
        points,
    )?;
    let mut mesh = cut.topology.clone();
    let mut roles = cut.output_roles.clone();
    let mut converted_affected = BTreeSet::new();
    for (&parent, children) in &converted_children {
        let untouched = children.iter().all(|child| {
            mesh.faces.get(child) == physical.faces.get(child)
                && mesh.game_attributes.uv1.get(child) == physical.game_attributes.uv1.get(child)
                && mesh.game_attributes.colors.get(child)
                    == physical.game_attributes.colors.get(child)
        });
        if untouched {
            for child in children {
                mesh.faces.remove(child);
                mesh.game_attributes.uv1.remove(child);
                mesh.game_attributes.colors.remove(child);
            }
            mesh.faces.insert(parent, source.faces[&parent].clone());
            if let Some(values) = source.game_attributes.uv1.get(&parent) {
                mesh.game_attributes.uv1.insert(parent, values.clone());
            }
            if let Some(values) = source.game_attributes.colors.get(&parent) {
                mesh.game_attributes.colors.insert(parent, values.clone());
            }
        } else {
            converted_affected.insert(parent);
        }
    }
    rebuild_edges(&mut mesh)?;
    let mut provenance = BTreeMap::new();
    for &id in mesh.faces.keys() {
        let parents = if let Some(parents) = cut.provenance.get(&id) {
            parents
                .iter()
                .map(|parent| ancestry[parent])
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect::<Vec<_>>()
        } else {
            vec![ancestry.get(&id).copied().unwrap_or(id)]
        };
        if parents.len() != 1 || !source.faces.contains_key(&parents[0]) {
            return Err(unsupported("surface knife lost its source face ancestry"));
        }
        provenance.insert(id, parents);
    }
    for ids in roles.values_mut() {
        ids.retain(|id| mesh.faces.contains_key(id));
    }
    let changed = roles.entry("faces".into()).or_default();
    changed.extend(
        provenance
            .iter()
            .filter_map(|(&id, parents)| converted_affected.contains(&parents[0]).then_some(id)),
    );
    changed.sort();
    changed.dedup();

    let mut edge_roles = cut.edge_roles;
    // The final faces role includes untouched physical siblings of an affected
    // quad. Recompute generic border roles against that complete final focus.
    edge_roles.remove("boundary");
    for ids in edge_roles.values_mut() {
        ids.retain(|id| mesh.edges.contains_key(id));
    }
    if closed_region {
        classify_loop(&mesh, &selected, &provenance, &mut roles, &mut edge_roles)?;
    }
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    plan.edge_roles.extend(edge_roles);
    let mut vertex_roles = cut.vertex_roles;
    vertex_roles.remove("border");
    plan.vertex_roles.extend(vertex_roles);
    Ok(plan)
}

fn classify_loop(
    mesh: &PolyMesh,
    selected: &BTreeSet<FaceId>,
    provenance: &BTreeMap<FaceId, Vec<FaceId>>,
    roles: &mut BTreeMap<String, Vec<FaceId>>,
    edge_roles: &mut BTreeMap<String, Vec<EdgeId>>,
) -> Result<(), ModelError> {
    let domain = mesh
        .faces
        .keys()
        .filter(|id| selected.contains(&provenance[*id][0]))
        .copied()
        .collect::<BTreeSet<_>>();
    let incidence = incidence(mesh, &domain)?;
    let cut = edge_roles
        .get("cut")
        .ok_or_else(|| unsupported("cut_surface_loop produced no boundary"))?;
    let barriers = cut
        .iter()
        .map(|id| key(mesh.edges[id].vertices))
        .collect::<BTreeSet<_>>();
    let perimeter_vertices = incidence
        .iter()
        .filter(|(_, faces)| faces.len() == 1)
        .flat_map(|(edge, _)| *edge)
        .collect::<BTreeSet<_>>();
    if barriers.is_empty()
        || barriers.iter().any(|edge| {
            incidence.get(edge).is_none_or(|f| f.len() != 2)
                || edge.iter().any(|v| perimeter_vertices.contains(v))
        })
    {
        return Err(unsupported(
            "cut_surface_loop boundary must remain strictly inside the selected domain",
        ));
    }
    let regions = components(&domain, &incidence, &barriers);
    let perimeter_seeds = incidence
        .values()
        .filter(|faces| faces.len() == 1)
        .map(|faces| faces[0])
        .collect::<BTreeSet<_>>();
    if regions.len() != 2 {
        return Err(unsupported(
            "cut_surface_loop must separate exactly one inside and one outside region",
        ));
    }
    let outside = regions
        .iter()
        .enumerate()
        .filter(|(_, region)| !region.is_disjoint(&perimeter_seeds))
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    if outside.len() != 1 {
        return Err(unsupported(
            "cut_surface_loop selected perimeter does not identify a unique outside",
        ));
    }
    let outside = outside[0];
    let inside = 1 - outside;
    if barriers.iter().any(|edge| {
        let adjacent = &incidence[edge];
        regions[inside].contains(&adjacent[0]) == regions[inside].contains(&adjacent[1])
    }) {
        return Err(unsupported(
            "cut_surface_loop boundary has an ambiguous region adjacency",
        ));
    }
    roles.insert("inside".into(), regions[inside].iter().copied().collect());
    roles.insert("outside".into(), regions[outside].iter().copied().collect());
    edge_roles.insert("boundary".into(), cut.clone());
    Ok(())
}
