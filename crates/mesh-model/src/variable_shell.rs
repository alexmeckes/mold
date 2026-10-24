//! Sampled variable-thickness shells with deterministic triangle skins.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShellPlacement {
    Inward,
    Outward,
    Centered,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VertexThicknessWeight {
    pub vertex: VertexId,
    pub weight: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VariableShellParams {
    pub thickness: f32,
    pub placement: ShellPlacement,
    #[serde(default)]
    pub weights: Vec<VertexThicknessWeight>,
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn normal(p: [[f64; 3]; 3]) -> [f64; 3] {
    cross(sub(p[1], p[0]), sub(p[2], p[0]))
}
fn feature(p: [[f64; 3]; 3]) -> f64 {
    let longest = length(sub(p[1], p[0]))
        .max(length(sub(p[2], p[0])))
        .max(length(sub(p[2], p[1])));
    length(normal(p)) / longest
}
fn source_bound(source: &PolyMesh) -> Result<(), ModelError> {
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "variable shell source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let mut triangles = 0usize;
    for face in source.faces.values() {
        face.ring_ranges()?;
        triangles = triangles.saturating_add(face.vertices.len() + 2 * face.hole_starts.len() - 2);
    }
    if triangles > 16384 {
        return Err(unsupported(
            "variable shell source exceeds 16384 derived triangles",
        ));
    }
    Ok(())
}

/// Build privately; both skins publish the source's deterministic triangles,
/// including hole bridges and explicit quad diagonals, without adding samples.
pub(crate) fn plan(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &VariableShellParams,
) -> Result<OperationPlan, ModelError> {
    plan_with_direction(
        source,
        faces,
        f64::from(params.thickness),
        params.placement,
        &params.weights,
        None,
    )
}

// A separate public operation opts into uniform authored-direction separation.
// The legacy entry point above always retains its area-normal construction.
pub(crate) fn plan_directional(
    source: &PolyMesh,
    faces: &[FaceId],
    thickness: f64,
    placement: ShellPlacement,
    direction: [f64; 3],
) -> Result<OperationPlan, ModelError> {
    plan_with_direction(source, faces, thickness, placement, &[], Some(direction))
}

fn plan_with_direction(
    source: &PolyMesh,
    faces: &[FaceId],
    thickness_value: f64,
    placement: ShellPlacement,
    weights: &[VertexThicknessWeight],
    direction: Option<[f64; 3]>,
) -> Result<OperationPlan, ModelError> {
    source_bound(source)?;
    if faces.is_empty() || faces.len() > 1024 || weights.len() > 16384 {
        return Err(invalid(
            "variable shell requires 1..1024 faces and at most 16384 weight entries",
        ));
    }
    if !thickness_value.is_finite() || thickness_value <= 0. {
        return Err(invalid(
            "variable shell thickness must be positive and finite",
        ));
    }
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != faces.len() || selected.iter().any(|f| !source.faces.contains_key(f)) {
        return Err(invalid("variable shell requires distinct existing faces"));
    }
    let vertices = selected
        .iter()
        .flat_map(|f| source.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| vertices.contains(v)))
    {
        return Err(unsupported(
            "variable shell requires complete selected components",
        ));
    }
    let mut thickness = vertices
        .iter()
        .map(|&v| (v, thickness_value))
        .collect::<BTreeMap<_, _>>();
    let mut weighted = BTreeSet::new();
    for entry in weights {
        if !entry.weight.is_finite()
            || entry.weight <= 0.
            || !vertices.contains(&entry.vertex)
            || !weighted.insert(entry.vertex)
        {
            return Err(invalid(
                "variable shell weights must be positive finite, distinct, and belong to selected vertices",
            ));
        }
        thickness.insert(entry.vertex, thickness_value * f64::from(entry.weight));
    }
    let skin_estimate = selected
        .iter()
        .map(|f| {
            let face = &source.faces[f];
            face.vertices.len() + 2 * face.hole_starts.len() - 2
        })
        .sum::<usize>();
    let mut edge_estimate = BTreeMap::<[VertexId; 2], usize>::new();
    for f in &selected {
        let face = &source.faces[f];
        for (i, j) in face.boundary_corner_pairs()? {
            *edge_estimate
                .entry(key([face.vertices[i], face.vertices[j]]))
                .or_default() += 1;
        }
    }
    let boundary_estimate = edge_estimate.values().filter(|&&n| n == 1).count();
    let output_estimate =
        source.faces.len() - selected.len() + 2 * skin_estimate + 2 * boundary_estimate;
    if output_estimate > 32768
        || source.vertices.len() + vertices.len() > 32768
        || output_estimate.saturating_mul(3) > 98304
    {
        return Err(unsupported(
            "variable shell output exceeds 32768 faces/vertices or 98304 edge incidences",
        ));
    }
    // Bounds and scalar/selection errors precede expensive triangulation/contact checks.
    validate(source)?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, usize, usize)>>::new();
    let mut triangles = BTreeMap::new();
    let mut sums = vertices
        .iter()
        .map(|&v| (v, ([0.; 3], 0., 0u32)))
        .collect::<BTreeMap<_, _>>();
    let mut source_feature = BTreeMap::<VertexId, f64>::new();
    for &id in &selected {
        let f = &source.faces[&id];
        let tris = face_triangles(source, f)?;
        for &tri in &tris {
            let ids = tri.map(|i| f.vertices[i]);
            let p = ids.map(|v| source.vertices[&v].map(f64::from));
            let n = normal(p);
            let area = length(n);
            let local = feature(p);
            if !local.is_finite() || local <= 0. {
                return Err(unsupported("variable shell source triangle collapses"));
            }
            for v in ids {
                let (sum, total, count) = sums.get_mut(&v).unwrap();
                for k in 0..3 {
                    sum[k] += n[k];
                }
                *total += area;
                *count += 1;
                source_feature
                    .entry(v)
                    .and_modify(|x| *x = x.min(local))
                    .or_insert(local);
            }
        }
        triangles.insert(id, tris);
        for (i, j) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push((id, i, j));
        }
    }
    let mut adjacency = selected
        .iter()
        .map(|&f| (f, Vec::new()))
        .collect::<BTreeMap<_, _>>();
    let mut boundary = Vec::new();
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    for entries in incidence.values() {
        match *entries.as_slice() {
            [(f, i, j)] => {
                let sf = &source.faces[&f];
                if next.insert(sf.vertices[i], sf.vertices[j]).is_some()
                    || previous.insert(sf.vertices[j], sf.vertices[i]).is_some()
                {
                    return Err(unsupported("variable shell boundary branches"));
                }
                boundary.push((f, i, j));
            }
            [(a, i, j), (b, k, l)] => {
                if source.faces[&a].vertices[i] != source.faces[&b].vertices[l]
                    || source.faces[&a].vertices[j] != source.faces[&b].vertices[k]
                {
                    return Err(unsupported("variable shell source winding is inconsistent"));
                }
                adjacency.get_mut(&a).unwrap().push(b);
                adjacency.get_mut(&b).unwrap().push(a);
            }
            _ => return Err(unsupported("variable shell source is nonmanifold")),
        }
    }
    if next.keys().any(|v| !previous.contains_key(v)) {
        return Err(unsupported("variable shell requires closed boundary loops"));
    }
    let open = boundary.iter().map(|&(f, _, _)| f).collect::<BTreeSet<_>>();
    let mut seen = BTreeSet::new();
    for &start in &selected {
        if seen.contains(&start) {
            continue;
        }
        let mut stack = vec![start];
        let mut has_boundary = false;
        while let Some(f) = stack.pop() {
            if !seen.insert(f) {
                continue;
            }
            has_boundary |= open.contains(&f);
            stack.extend(adjacency[&f].iter().copied());
        }
        if !has_boundary {
            return Err(unsupported("every variable shell component must be open"));
        }
    }
    // Vertex links use only incident edges; reject pinched/disconnected fans.
    let mut vertex_faces = BTreeMap::<VertexId, BTreeSet<FaceId>>::new();
    let mut vertex_links = BTreeMap::<VertexId, BTreeMap<FaceId, Vec<FaceId>>>::new();
    for &id in &selected {
        for &v in &source.faces[&id].vertices {
            vertex_faces.entry(v).or_default().insert(id);
            vertex_links.entry(v).or_default().entry(id).or_default();
        }
    }
    for (&pair, entries) in &incidence {
        if let &[(a, _, _), (b, _, _)] = entries.as_slice() {
            for v in pair {
                let links = vertex_links.get_mut(&v).unwrap();
                links.get_mut(&a).unwrap().push(b);
                links.get_mut(&b).unwrap().push(a);
            }
        }
    }
    for (&v, incident) in &vertex_faces {
        let mut link_seen = BTreeSet::new();
        let mut stack = vec![*incident.first().unwrap()];
        while let Some(f) = stack.pop() {
            if !link_seen.insert(f) {
                continue;
            }
            stack.extend(vertex_links[&v][&f].iter().copied());
        }
        if &link_seen != incident {
            return Err(unsupported(
                "variable shell source has a disconnected vertex fan",
            ));
        }
    }
    let skin_count = triangles.values().map(Vec::len).sum::<usize>();
    let output_faces = source.faces.len() - selected.len() + 2 * skin_count + 2 * boundary.len();
    if output_faces > 32768
        || source.vertices.len() + vertices.len() > 32768
        || output_faces.saturating_mul(3) > 98304
    {
        return Err(unsupported(
            "variable shell output exceeds 32768 faces/vertices or 98304 edge incidences",
        ));
    }
    let mut normals = BTreeMap::new();
    for (&v, &(sum, total, count)) in &sums {
        let norm = length(sum);
        let cancellation = (64. * f64::EPSILON * (f64::from(count) + 1.) / 1e-6).max(1e-8);
        if !norm.is_finite() || norm <= total * cancellation || total == 0. {
            return Err(unsupported(
                "variable shell incident normal exceeds conditioning bound",
            ));
        }
        normals.insert(v, direction.unwrap_or_else(|| sum.map(|x| x / norm)));
    }
    for (&id, tris) in &triangles {
        let f = &source.faces[&id];
        for &tri in tris {
            let ids = tri.map(|i| f.vertices[i]);
            let n = normal(ids.map(|v| source.vertices[&v].map(f64::from)));
            if ids.iter().any(|v| dot(n, normals[v]) <= length(n) * 1e-8) {
                return Err(unsupported(
                    "variable shell normal is tangent or opposed to an incident triangle",
                ));
            }
        }
    }
    let mut positions = BTreeMap::new();
    let mut local = source_feature;
    let factors = match placement {
        ShellPlacement::Inward => [0., -1.],
        ShellPlacement::Outward => [1., 0.],
        ShellPlacement::Centered => [0.5, -0.5],
    };
    for &v in &vertices {
        let p = source.vertices[&v].map(f64::from);
        positions.insert(
            v,
            factors.map(|factor| {
                std::array::from_fn(|k| p[k] + normals[&v][k] * thickness[&v] * factor)
            }),
        );
        *local.get_mut(&v).unwrap() = local[&v].min(thickness[&v]);
    }
    for (&id, tris) in &triangles {
        let f = &source.faces[&id];
        for &tri in tris {
            let ids = tri.map(|i| f.vertices[i]);
            let old = normal(ids.map(|v| source.vertices[&v].map(f64::from)));
            for side in [0, 1] {
                let p = ids.map(|v| positions[&v][side]);
                let n = normal(p);
                if dot(old, n) <= length(old) * length(n) * 1e-8 {
                    return Err(unsupported("variable shell reverses a source triangle"));
                }
                let cell = feature(p);
                for v in ids {
                    *local.get_mut(&v).unwrap() = local[&v].min(cell);
                }
            }
        }
    }
    for &(parent, i, j) in &boundary {
        let f = &source.faces[&parent];
        let [a, b] = [f.vertices[i], f.vertices[j]];
        let p = [
            positions[&b][0],
            positions[&a][0],
            positions[&a][1],
            positions[&b][1],
        ];
        let cell = feature([p[0], p[1], p[2]]).min(feature([p[0], p[2], p[3]]));
        for v in [a, b] {
            *local.get_mut(&v).unwrap() = local[&v].min(cell);
        }
    }
    let mut represented = BTreeMap::new();
    for &v in &vertices {
        let cell = local[&v];
        // Audit original operands as well as post-cancellation targets. Bounds
        // use final skin/rim altitudes, rather than only source edge lengths.
        if !cell.is_finite()
            || cell <= 0.
            || thickness_value.max(thickness[&v]) > cell * 1e8
            || source.vertices[&v]
                .iter()
                .any(|x| f64::from(*x).abs() > cell * 1e8)
        {
            return Err(unsupported(
                "variable shell source/operands exceed final local triangle conditioning bound",
            ));
        }
        let q = positions[&v]
            .map(|p| {
                boundary_extrude::represented(p, cell).map_err(|e| {
                    unsupported(format!(
                        "variable shell vertex {} feature {cell} position {p:?}: {e}",
                        v.0
                    ))
                })
            })
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        if q[0] == q[1]
            || (factors[0] != 0. && q[0] == source.vertices[&v])
            || (factors[1] != 0. && q[1] == source.vertices[&v])
        {
            return Err(unsupported(
                "variable shell thickness collapses at represented f32 precision",
            ));
        }
        let actual = length(sub(q[0].map(f64::from), q[1].map(f64::from)));
        if (actual - thickness[&v]).abs() > cell * 8e-6 {
            return Err(unsupported(
                "variable shell represented thickness residual exceeds local feature bound",
            ));
        }
        represented.insert(v, [q[0], q[1]]);
    }
    let mut mesh = source.clone();
    let mut back = BTreeMap::new();
    for &v in &vertices {
        mesh.vertices.insert(v, represented[&v][0]);
        back.insert(v, add_vertex(&mut mesh, represented[&v][1])?);
    }
    let mut roles = BTreeMap::<String, Vec<FaceId>>::new();
    for role in ["front", "back", "rim", "faces"] {
        roles.insert(role.into(), Vec::new());
    }
    let mut provenance = BTreeMap::new();
    let mut hole_edges = BTreeMap::<String, BTreeSet<[VertexId; 2]>>::new();
    for (index, &parent) in selected.iter().enumerate() {
        mesh.faces.remove(&parent);
        mesh.game_attributes.uv1.remove(&parent);
        mesh.game_attributes.colors.remove(&parent);
        let sf = &source.faces[&parent];
        for role in ["front", "back", "rim", "faces"] {
            roles.insert(format!("source.{index}.{role}"), Vec::new());
        }
        for &tri in &triangles[&parent] {
            for side in 0..2 {
                let corners = if side == 0 {
                    tri
                } else {
                    [tri[2], tri[1], tri[0]]
                };
                let vs = corners.map(|i| {
                    if side == 0 {
                        sf.vertices[i]
                    } else {
                        back[&sf.vertices[i]]
                    }
                });
                let id = add_face(
                    &mut mesh,
                    vs.to_vec(),
                    corners.map(|i| sf.corner_uvs[i]).to_vec(),
                    sf.material,
                )?;
                mesh.faces.get_mut(&id).unwrap().shading = sf.shading;
                attribute_transfer::corners(
                    source,
                    &mut mesh,
                    parent,
                    id,
                    &corners.map(|i| vec![(i, 1.)]),
                );
                let role = if side == 0 { "front" } else { "back" };
                publish(&mut roles, &mut provenance, parent, index, role, id);
                let old = normal(tri.map(|i| source.vertices[&sf.vertices[i]].map(f64::from)));
                let new = normal(tri.map(|i| {
                    mesh.vertices[&if side == 0 {
                        sf.vertices[i]
                    } else {
                        back[&sf.vertices[i]]
                    }]
                        .map(f64::from)
                }));
                if dot(old, new) <= length(old) * length(new) * 1e-8 {
                    return Err(unsupported(
                        "variable shell represented skin reverses a triangle",
                    ));
                }
            }
        }
        for &(_, i, j) in boundary.iter().filter(|&&(f, _, _)| f == parent) {
            let [a, b] = [sf.vertices[i], sf.vertices[j]];
            let vs = [b, a, back[&a], back[&b]];
            let len = length(sub(
                source.vertices[&b].map(f64::from),
                source.vertices[&a].map(f64::from),
            )) as f32;
            let uv = [
                [len, 0.],
                [0., 0.],
                [0., thickness[&a] as f32],
                [len, thickness[&b] as f32],
            ];
            let corners = [j, i, i, j];
            for tri in [[0, 1, 2], [0, 2, 3]] {
                let id = add_face(
                    &mut mesh,
                    tri.map(|k| vs[k]).to_vec(),
                    tri.map(|k| uv[k]).to_vec(),
                    sf.material,
                )?;
                attribute_transfer::corners(
                    source,
                    &mut mesh,
                    parent,
                    id,
                    &tri.map(|k| vec![(corners[k], 1.)]),
                );
                if source.game_attributes.uv1.contains_key(&parent) {
                    mesh.game_attributes
                        .uv1
                        .insert(id, mesh.faces[&id].corner_uvs.clone());
                }
                publish(&mut roles, &mut provenance, parent, index, "rim", id);
                for (name, ring) in sf
                    .hole_names
                    .iter()
                    .zip(sf.ring_ranges()?.into_iter().skip(1))
                {
                    if ring.contains(&i) {
                        roles
                            .entry(format!("hole.{name}.rim"))
                            .or_default()
                            .push(id);
                        hole_edges
                            .entry(format!("hole.{name}.front"))
                            .or_default()
                            .insert(key([a, b]));
                        hole_edges
                            .entry(format!("hole.{name}.back"))
                            .or_default()
                            .insert(key([back[&a], back[&b]]));
                    }
                }
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    let rim_edges = roles["rim"]
        .iter()
        .flat_map(|id| {
            let f = &mesh.faces[id];
            [(0, 1), (1, 2), (2, 0)].map(|(i, j)| key([f.vertices[i], f.vertices[j]]))
        })
        .collect::<BTreeSet<_>>();
    let old_edges = source
        .edges
        .values()
        .map(|e| (key(e.vertices), (e.seam, e.crease)))
        .collect::<BTreeMap<_, _>>();
    let back_source = back
        .iter()
        .map(|(&a, &b)| (b, a))
        .collect::<BTreeMap<_, _>>();
    for edge in mesh.edges.values_mut() {
        let original = if edge.vertices.iter().all(|v| back_source.contains_key(v)) {
            key(edge.vertices.map(|v| back_source[&v]))
        } else {
            key(edge.vertices)
        };
        if let Some(&(seam, crease)) = old_edges.get(&original) {
            edge.seam = seam;
            edge.crease = crease;
        }
        if rim_edges.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
    }
    // Recheck every final represented skin AND rim triangle against its own
    // original f64 construction, including signed normal and minimum altitude.
    for id in &roles["faces"] {
        let f = &mesh.faces[id];
        let precise = std::array::from_fn::<_, 3, _>(|i| {
            let v = f.vertices[i];
            if let Some(root) = back_source.get(&v) {
                positions[root][1]
            } else {
                positions[&v][0]
            }
        });
        let actual =
            std::array::from_fn::<_, 3, _>(|i| mesh.vertices[&f.vertices[i]].map(f64::from));
        let expected_normal = normal(precise);
        let actual_normal = normal(actual);
        let expected_feature = feature(precise);
        let actual_feature = feature(actual);
        if !actual_feature.is_finite()
            || actual_feature <= 0.
            || dot(expected_normal, actual_normal)
                <= length(expected_normal) * length(actual_normal) * 1e-8
            || (actual_feature - expected_feature).abs() > expected_feature * 1e-4
        {
            return Err(unsupported(
                "variable shell final represented triangle fails orientation/altitude audit",
            ));
        }
    }
    let mut counts = BTreeMap::<[VertexId; 2], (usize, i32)>::new();
    for id in &roles["faces"] {
        let f = &mesh.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = [f.vertices[i], f.vertices[j]];
            let value = counts.entry(key(pair)).or_default();
            value.0 += 1;
            value.1 += if pair[0] < pair[1] { 1 } else { -1 };
        }
    }
    if counts.values().any(|&x| x != (2, 0)) {
        return Err(invalid(
            "variable shell failed closed oriented incidence verification",
        ));
    }
    let mut result = detail_plan::finish(source, mesh, roles, provenance)?;
    result
        .vertex_roles
        .insert("front".into(), vertices.into_iter().collect());
    result
        .vertex_roles
        .insert("back".into(), back.values().copied().collect());
    let edge_ids = result
        .topology
        .edges
        .iter()
        .map(|(&id, edge)| (key(edge.vertices), id))
        .collect::<BTreeMap<_, _>>();
    for (role, pairs) in hole_edges {
        result.edge_roles.insert(
            role,
            pairs.into_iter().map(|pair| edge_ids[&pair]).collect(),
        );
    }
    Ok(result)
}
fn publish(
    roles: &mut BTreeMap<String, Vec<FaceId>>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
    parent: FaceId,
    index: usize,
    role: &str,
    id: FaceId,
) {
    for key in [
        role.to_owned(),
        "faces".into(),
        format!("source.{index}.{role}"),
        format!("source.{index}.faces"),
    ] {
        roles.get_mut(&key).unwrap().push(id);
    }
    provenance.insert(id, vec![parent]);
}
