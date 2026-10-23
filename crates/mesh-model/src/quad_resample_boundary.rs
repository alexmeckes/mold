//! Pinned mouth resampling with an all-quad collar and fixed opposite ring.
use super::*;

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    seed: VertexId,
    pins: &[VertexId],
    count: u32,
) -> Result<OperationPlan, ModelError> {
    let n = edges.len();
    if !quad_transition_bridge::supported(n, count as usize)
        || pins.is_empty()
        || pins.len() > count as usize
        || pins.len() > 64
    {
        return Err(unsupported(
            "quad resample requires 4..64 source/output edges, equal counts or an even coarse 2:1 ratio, and 1..count pins",
        ));
    }
    if source.edges.len() > 32768
        || source.faces.len() + 7 * n.max(count as usize) / 2 > 16384
        || source.vertices.len() + count as usize + n.max(count as usize) > 65536
    {
        return Err(unsupported(
            "quad resample exceeds source or generated topology budgets",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let ring = quad_transition_bridge::boundary(source, edges, seed)?;
    let top = &ring.vertices;
    let parents = ring.owners.values().copied().collect::<BTreeSet<_>>();
    if parents.len() != n {
        return Err(unsupported(
            "quad resample requires one distinct collar quad per selected edge",
        ));
    }
    let mut bottom = vec![];
    let mut corners = vec![];
    let mut ordered_parents = vec![];
    for i in 0..n {
        let id = ring.owners[&key([top[i], top[(i + 1) % n]])];
        let face = &source.faces[&id];
        if face.vertices.len() != 4 || !face.hole_starts.is_empty() {
            return Err(unsupported(
                "quad resample requires one regular quad collar; transitioned collars are unsupported",
            ));
        }
        let j = face.vertices.iter().position(|v| *v == top[i]).unwrap();
        if face.vertices[(j + 1) % 4] != top[(i + 1) % n] {
            return Err(unsupported("quad resample requires oriented collar faces"));
        }
        bottom.push(face.vertices[(j + 3) % 4]);
        corners.push(j);
        ordered_parents.push(id);
    }
    if top.iter().chain(&bottom).collect::<BTreeSet<_>>().len() != 2 * n
        || (0..n).any(|i| {
            source.faces[&ordered_parents[i]].vertices[(corners[i] + 2) % 4] != bottom[(i + 1) % n]
        })
    {
        return Err(unsupported(
            "quad resample requires disjoint simple mouth/opposite rings with connected rails",
        ));
    }
    let top_set = top.iter().copied().collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !parents.contains(id) && f.vertices.iter().any(|v| top_set.contains(v)))
    {
        return Err(unsupported(
            "quad resample mouth vertices cannot attach outside the selected collar",
        ));
    }
    // The sampler checks ordinary cap planarity and interpolates all boundary
    // fields/policies in private scratch, retaining exact pin identities.
    let mut metadata = quad_transition_bridge::fields(source, &parents)?;
    let first = ordered_parents[0];
    let parent = &source.faces[&first];
    let mut cap = PolyMesh {
        next_id: source.next_id,
        ..PolyMesh::default()
    };
    cap.vertices = top.iter().map(|&v| (v, source.vertices[&v])).collect();
    cap.edges = edges
        .iter()
        .map(|&e| (e, source.edges[&e].clone()))
        .collect();
    cap.faces.insert(
        first,
        PolyFace {
            vertices: top.clone(),
            corner_uvs: ordered_parents
                .iter()
                .zip(&corners)
                .map(|(&id, &j)| source.faces[&id].corner_uvs[j])
                .collect(),
            material: parent.material,
            shading: parent.shading,
            quad_diagonal: None,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    if source.game_attributes.uv1.contains_key(&first) {
        cap.game_attributes.uv1.insert(
            first,
            ordered_parents
                .iter()
                .zip(&corners)
                .map(|(&id, &j)| source.game_attributes.uv1[&id][j])
                .collect(),
        );
    }
    if source.game_attributes.colors.contains_key(&first) {
        cap.game_attributes
            .colors
            .insert(first, top.iter().map(|v| metadata.colors[v]).collect());
    }
    let (sampled, mut precise) = boundary_resample::detailed(&cap, edges, seed, pins, count)?;
    let new_top = &sampled.vertex_roles["loop"];
    if let Some(colors) = sampled.topology.game_attributes.colors.get(&first) {
        metadata
            .colors
            .extend(new_top.iter().copied().zip(colors.iter().copied()));
    }
    let mut mesh = source.clone();
    for id in &parents {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    for v in top {
        mesh.vertices.remove(v);
    }
    mesh.vertices
        .extend(sampled.topology.vertices.iter().map(|(&v, &p)| (v, p)));
    mesh.next_id = sampled.topology.next_id;
    let (quads, transition) =
        quad_transition_bridge::transition(&mut mesh, &bottom, new_top, &mut precise)?;
    quad_transition_bridge::interpolate_colors(&bottom, new_top, &transition, &mut metadata)?;
    let faces = quad_transition_bridge::append(&mut mesh, quads, &metadata)?;
    // Include original mouth operands in the final-feature audit too: they
    // participated in interpolation even when reconstruction removed them.
    audit_operands(source, &mesh, &precise, &faces, top)?;
    quad_transition_bridge::generated_seams(source, &mut mesh)?;
    let policies = sampled
        .topology
        .edges
        .values()
        .map(|e| (key(e.vertices), (e.seam, e.crease)))
        .collect::<BTreeMap<_, _>>();
    for edge in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(edge.vertices)) {
            edge.seam = seam;
            edge.crease = crease;
        }
    }
    let provenance = faces
        .iter()
        .map(|&id| (id, parents.iter().copied().collect()))
        .collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), faces.clone()),
            ("resampled_faces".into(), faces),
        ]),
        provenance,
    )?;
    plan.vertex_roles = sampled.vertex_roles;
    plan.vertex_roles
        .get_mut("inserted")
        .unwrap()
        .extend(transition.iter().copied());
    plan.vertex_roles.insert("transition".into(), transition);
    plan.vertex_roles.insert("opposite".into(), bottom.clone());
    boundary_extrude::install_edge_role(&mut plan, "loop", &policies.keys().copied().collect());
    boundary_extrude::install_edge_role(
        &mut plan,
        "opposite",
        &(0..n)
            .map(|i| key([bottom[i], bottom[(i + 1) % n]]))
            .collect(),
    );
    Ok(plan)
}

fn audit_operands(
    source: &PolyMesh,
    mesh: &PolyMesh,
    precise: &boundary_resample::PreciseTargets,
    faces: &[FaceId],
    operands: &[VertexId],
) -> Result<(), ModelError> {
    quad_transition_bridge::audit(mesh, precise, faces)?;
    let position = |v: VertexId| {
        precise
            .get(&v)
            .copied()
            .unwrap_or(mesh.vertices[&v].map(f64::from))
    };
    let difference = |p: [f64; 3], q: [f64; 3]| std::array::from_fn(|k| p[k] - q[k]);
    let mut feature = f64::INFINITY;
    for id in faces {
        let face = &mesh.faces[id];
        for triangle in face_triangles(mesh, face)? {
            let p = triangle.map(|i| position(face.vertices[i]));
            let normal = cross(difference(p[1], p[0]), difference(p[2], p[0]));
            let area = dot(normal, normal).sqrt();
            for i in 0..3 {
                let d = difference(p[i], p[(i + 1) % 3]);
                feature = feature.min(area / dot(d, d).sqrt());
            }
        }
    }
    for v in operands {
        boundary_extrude::represented(source.vertices[v].map(f64::from), feature)?;
    }
    Ok(())
}
