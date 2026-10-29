//! Source-anchored binary64 area-normal quad shells.
use super::*;
use crate::variable_shell::ShellPlacement;
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreciseVertexThicknessWeight {
    pub vertex: VertexId,
    pub weight: f64,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreciseQuadShellParams {
    pub thickness: f64,
    pub placement: ShellPlacement,
    #[serde(default)]
    pub weights: Vec<PreciseVertexThicknessWeight>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShellCheck {
    pub pairs: Vec<(VertexId, VertexId, f64, f64)>,
    pub triangles: Vec<([VertexId; 3], [f64; 3], f64)>,
}
pub(super) fn check(mesh: &PreciseMeshV1, check: &ShellCheck) -> Result<(), ModelError> {
    if check.pairs.is_empty() || check.pairs.len() > 16384 || check.triangles.len() > 32768 {
        return Err(invalid("precise shell publication check budget"));
    }
    for &(a, b, thickness, feature) in &check.pairs {
        if !thickness.is_finite()
            || thickness <= 0.
            || !feature.is_finite()
            || feature <= 0.
            || !mesh.vertices.contains_key(&a)
            || !mesh.vertices.contains_key(&b)
            || (length(sub(mesh.vertices[&a], mesh.vertices[&b])) - thickness).abs()
                > feature * 8e-6
        {
            return Err(unsupported(
                "precise shell decoded thickness residual exceeds local feature bound",
            ));
        }
    }
    for &(ids, expected_normal, expected_feature) in &check.triangles {
        if ids.iter().any(|v| !mesh.vertices.contains_key(v))
            || expected_normal.iter().any(|x| !x.is_finite())
            || !expected_feature.is_finite()
            || expected_feature <= 0.
        {
            return Err(invalid("invalid precise shell triangle audit"));
        }
        let p = ids.map(|v| mesh.vertices[&v]);
        let n = normal(p);
        let f = feature(p);
        if !f.is_finite()
            || f <= 0.
            || dot(n, expected_normal) <= length(n) * length(expected_normal) * 1e-8
            || (f - expected_feature).abs() > expected_feature * 1e-4
        {
            return Err(unsupported(
                "precise shell decoded triangle fails orientation/altitude audit",
            ));
        }
    }
    Ok(())
}

pub fn plan_quad_shell(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    params: &PreciseQuadShellParams,
) -> Result<PreciseOperationPlanV1, ModelError> {
    if faces.is_empty() || faces.len() > 1024 {
        return Err(invalid("quad shell requires 1..1024 faces"));
    }
    source_bound(source)?;
    validate(source)?;
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    for id in faces {
        let f = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing quad shell face"))?;
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(unsupported("quad shell requires simple quads"));
        }
    }
    let mut seen = BTreeSet::new();
    let mut stack = faces.first().copied().into_iter().collect::<Vec<_>>();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        let f = &source.faces[&id];
        for other in &selected {
            if seen.contains(other) {
                continue;
            }
            if f.boundary_corner_pairs()?.iter().any(|&(a, b)| {
                source.faces[other]
                    .boundary_corner_pairs()
                    .unwrap()
                    .iter()
                    .any(|&(c, d)| {
                        key([f.vertices[a], f.vertices[b]])
                            == key([
                                source.faces[other].vertices[c],
                                source.faces[other].vertices[d],
                            ])
                    })
            }) {
                stack.push(*other);
            }
        }
    }
    if seen != selected {
        return Err(unsupported("quad shell requires one connected sheet"));
    }
    let mut plan = construct(
        source,
        faces,
        params.thickness,
        params.placement,
        &params.weights,
    )?;
    let mut replacements = BTreeMap::new();
    let mut provenance = BTreeMap::new();
    for index in 0..selected.len() {
        for role in ["front", "back", "rim"] {
            let ids = plan.output_roles[&format!("source.{index}.{role}")].clone();
            for pair in ids.as_chunks::<2>().0 {
                let id = merge_pair(&mut plan.topology, pair[0], pair[1])?;
                replacements.insert(pair[0], id);
                replacements.insert(pair[1], id);
                provenance.insert(id, plan.provenance[&pair[0]].clone());
            }
        }
    }
    for ids in plan.output_roles.values_mut() {
        let mut unique = BTreeSet::new();
        *ids = ids
            .iter()
            .map(|id| replacements[id])
            .filter(|id| unique.insert(*id))
            .collect();
    }
    for id in plan.topology.faces.keys() {
        if source.faces.contains_key(id) {
            provenance.insert(*id, vec![*id]);
        }
    }
    plan.provenance = provenance;
    plan.vertex_roles.insert(
        "created".into(),
        plan.topology
            .vertices
            .keys()
            .filter(|v| !source.vertices.contains_key(v))
            .copied()
            .collect(),
    );
    // The constructed shell is closed; unrelated component boundaries do not
    // belong to the output focus and therefore do not enter these roles.
    plan.vertex_roles.insert("border".into(), vec![]);
    plan.edge_roles.insert("boundary".into(), vec![]);
    rebuild_edges(&mut plan.topology)?;
    let pairs = plan.vertex_roles["front"]
        .iter()
        .copied()
        .zip(plan.vertex_roles["back"].iter().copied())
        .map(|(a, b)| {
            let weight = params
                .weights
                .iter()
                .find(|w| w.vertex == a)
                .map_or(1., |w| w.weight);
            let feature = plan
                .positions
                .iter()
                .filter(|r| r.vertex == a || r.vertex == b)
                .map(|r| r.max_error / 2e-6)
                .fold(params.thickness * weight, f64::min);
            (a, b, params.thickness * weight, feature)
        })
        .collect();
    let roots = plan.vertex_roles["back"]
        .iter()
        .copied()
        .zip(plan.vertex_roles["front"].iter().copied())
        .collect::<BTreeMap<_, _>>();
    let mut triangles = vec![];
    for (id, ids, p) in super::triangles(&plan.topology)? {
        if !plan.output_roles["faces"].contains(&id) {
            continue;
        }
        triangles.push((ids, normal(p), feature(p)));
        // Preserve the original source-orientation guard after decoding, as well
        // as the target-relative final skin/rim audit above.
        if plan.output_roles["front"].contains(&id) || plan.output_roles["back"].contains(&id) {
            let original = ids.map(|v| source.vertices[&roots.get(&v).copied().unwrap_or(v)]);
            triangles.push((ids, normal(original), feature(p)));
        }
    }
    plan.geometry_checks
        .push(PreciseGeometryCheckV1::QuadShell {
            check: ShellCheck { pairs, triangles },
        });
    validate_plan(&plan)?;
    super::publish(
        &plan,
        &plan
            .positions
            .iter()
            .map(evaluate_residual_pair)
            .collect::<Vec<_>>(),
    )?;
    Ok(plan)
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
fn source_bound(source: &PreciseMeshV1) -> Result<(), ModelError> {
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

fn construct(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    thickness_value: f64,
    placement: ShellPlacement,
    weights: &[PreciseVertexThicknessWeight],
) -> Result<PreciseOperationPlanV1, ModelError> {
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
        thickness.insert(entry.vertex, thickness_value * entry.weight);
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
        let tris = if f.quad_diagonal.is_some() {
            face_indices(source, f)?
        } else {
            // Match the ordinary quad's first valid ear (corner zero), using
            // exact binary64 predicates rather than lowering source geometry.
            face_indices(source, f)?;
            quad::triangles(source, f, QuadDiagonal::OneThree)
                .map(|_| vec![[3, 0, 1], [1, 2, 3]])
                .or_else(|_| quad::triangles(source, f, QuadDiagonal::ZeroTwo))?
        };
        for &tri in &tris {
            let ids = tri.map(|i| f.vertices[i]);
            let p = ids.map(|v| source.vertices[&v]);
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
        normals.insert(v, sum.map(|x| x / norm));
    }
    for (&id, tris) in &triangles {
        let f = &source.faces[&id];
        for &tri in tris {
            let ids = tri.map(|i| f.vertices[i]);
            let n = normal(ids.map(|v| source.vertices[&v]));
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
        let p = source.vertices[&v];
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
            let old = normal(ids.map(|v| source.vertices[&v]));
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
            || source.vertices[&v].iter().any(|x| x.abs() > cell * 1e8)
        {
            return Err(unsupported(
                "variable shell source/operands exceed final local triangle conditioning bound",
            ));
        }
        let q = positions[&v];
        if q[0] == q[1]
            || (factors[0] != 0. && q[0] == source.vertices[&v])
            || (factors[1] != 0. && q[1] == source.vertices[&v])
        {
            return Err(unsupported(
                "variable shell thickness collapses at represented f32 precision",
            ));
        }
        let actual = length(sub(q[0], q[1]));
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
                transfer(
                    source,
                    &mut mesh,
                    parent,
                    id,
                    &corners.map(|i| vec![(i, 1.)]),
                );
                let role = if side == 0 { "front" } else { "back" };
                publish(&mut roles, &mut provenance, parent, index, role, id);
                let old = normal(tri.map(|i| source.vertices[&sf.vertices[i]]));
                let new = normal(tri.map(|i| {
                    mesh.vertices[&if side == 0 {
                        sf.vertices[i]
                    } else {
                        back[&sf.vertices[i]]
                    }]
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
            let len = length(sub(source.vertices[&b], source.vertices[&a])) as f32;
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
                transfer(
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
        let actual = std::array::from_fn::<_, 3, _>(|i| mesh.vertices[&f.vertices[i]]);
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
    let mut result = PreciseOperationPlanV1 {
        authored_anchors: BTreeMap::new(),
        geometry_checks: vec![],
        audit: None,
        source: source.clone(),
        topology: mesh,
        positions: vec![],
        output_roles: roles,
        vertex_roles: BTreeMap::new(),
        edge_roles: BTreeMap::new(),
        provenance,
    };
    let scale = dimensional::feature(
        &result.topology,
        &result.topology.faces.keys().copied().collect::<Vec<_>>(),
    )?;
    for (&v, &target) in &result.topology.vertices {
        if source.vertices.get(&v) == Some(&target) {
            continue;
        }
        let root = back_source.get(&v).copied().unwrap_or(v);
        let anchor = source.vertices[&root];
        let delta = sub(target, anchor);
        let residual = delta.map(|x| x as f32);
        let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
        result.positions.push(PrecisePositionRecipeV1 {
            vertex: v,
            anchor_vertex: root,
            anchor,
            residual,
            offset,
            target,
            max_error: (local[&root] * 2e-6).min(scale * 2e-6),
        });
    }
    result
        .vertex_roles
        .insert("front".into(), vertices.into_iter().collect());
    result
        .vertex_roles
        .insert("back".into(), back.values().copied().collect());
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
fn merge_pair(mesh: &mut PreciseMeshV1, a: FaceId, b: FaceId) -> Result<FaceId, ModelError> {
    let parents = [mesh.faces[&a].clone(), mesh.faces[&b].clone()];
    let common = parents[0]
        .vertices
        .iter()
        .copied()
        .filter(|v| parents[1].vertices.contains(v))
        .collect::<BTreeSet<_>>();
    if common.len() != 2 {
        return Err(invalid(
            "quad shell paired triangles lack a shared diagonal",
        ));
    }
    let mut next = BTreeMap::new();
    let mut corners = BTreeMap::new();
    for (side, f) in parents.iter().enumerate() {
        for i in 0..3 {
            let j = (i + 1) % 3;
            corners.entry(f.vertices[i]).or_insert((side, i));
            if !(common.contains(&f.vertices[i]) && common.contains(&f.vertices[j])) {
                next.insert(f.vertices[i], f.vertices[j]);
            }
        }
    }
    let mut cursor = parents[0].vertices[0];
    let mut vertices = Vec::new();
    for _ in 0..4 {
        vertices.push(cursor);
        cursor = *next
            .get(&cursor)
            .ok_or_else(|| invalid("quad shell paired boundary is incomplete"))?;
    }
    if cursor != vertices[0] || vertices.iter().copied().collect::<BTreeSet<_>>().len() != 4 {
        return Err(invalid("quad shell paired boundary does not form a quad"));
    }
    let uvs = vertices
        .iter()
        .map(|v| {
            let (side, i) = corners[v];
            parents[side].corner_uvs[i]
        })
        .collect();
    let id = add_face(mesh, vertices.clone(), uvs, parents[0].material)?;
    let diagonal = if common.contains(&vertices[0]) && common.contains(&vertices[2]) {
        QuadDiagonal::ZeroTwo
    } else {
        QuadDiagonal::OneThree
    };
    let f = mesh.faces.get_mut(&id).unwrap();
    f.quad_diagonal = Some(diagonal);
    f.shading = parents[0].shading;
    // A quad may be invalid even though its two triangles individually survived.
    // Preserve their exact construction diagonal and reject; never choose another.
    face_indices(mesh, &mesh.faces[&id])?;
    for channel in 0..2 {
        if channel == 0 {
            if mesh.game_attributes.uv1.contains_key(&a) {
                let values = vertices
                    .iter()
                    .map(|v| {
                        let (side, i) = corners[v];
                        mesh.game_attributes.uv1[&[a, b][side]][i]
                    })
                    .collect();
                mesh.game_attributes.uv1.insert(id, values);
            }
        } else if mesh.game_attributes.colors.contains_key(&a) {
            let values = vertices
                .iter()
                .map(|v| {
                    let (side, i) = corners[v];
                    mesh.game_attributes.colors[&[a, b][side]][i]
                })
                .collect();
            mesh.game_attributes.colors.insert(id, values);
        }
    }
    for old in [a, b] {
        mesh.faces.remove(&old);
        mesh.game_attributes.uv1.remove(&old);
        mesh.game_attributes.colors.remove(&old);
    }
    Ok(id)
}

fn alloc(m: &mut PreciseMeshV1) -> Result<u64, ModelError> {
    let id = m.next_id;
    m.next_id = m
        .next_id
        .checked_add(1)
        .ok_or_else(|| invalid("ID space exhausted"))?;
    Ok(id)
}
fn add_vertex(m: &mut PreciseMeshV1, p: [f64; 3]) -> Result<VertexId, ModelError> {
    let id = VertexId(alloc(m)?);
    m.vertices.insert(id, p);
    Ok(id)
}
fn add_face(
    m: &mut PreciseMeshV1,
    vertices: Vec<VertexId>,
    corner_uvs: Vec<[f32; 2]>,
    material: u32,
) -> Result<FaceId, ModelError> {
    let id = FaceId(alloc(m)?);
    m.faces.insert(
        id,
        PolyFace {
            vertices,
            corner_uvs,
            material,
            shading: Default::default(),
            hole_starts: vec![],
            hole_names: vec![],
            quad_diagonal: None,
        },
    );
    Ok(id)
}
fn rebuild_edges(m: &mut PreciseMeshV1) -> Result<(), ModelError> {
    let old = m
        .edges
        .values()
        .map(|e| (key(e.vertices), (e.seam, e.crease)))
        .collect();
    subdivision::rebuild_edges(m, &old)
}
fn transfer(
    source: &PreciseMeshV1,
    mesh: &mut PreciseMeshV1,
    parent: FaceId,
    id: FaceId,
    weights: &[Vec<(usize, f64)>],
) {
    if let Some(v) = source.game_attributes.uv1.get(&parent) {
        mesh.game_attributes
            .uv1
            .insert(id, weights.iter().map(|w| v[w[0].0]).collect());
    }
    if let Some(v) = source.game_attributes.colors.get(&parent) {
        mesh.game_attributes
            .colors
            .insert(id, weights.iter().map(|w| v[w[0].0]).collect());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plane() -> PreciseMeshV1 {
        PreciseMeshV1::from(
            &crate::evaluate_reference(
                &crate::plan(
                    &PolyMesh::default(),
                    &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
                )
                .unwrap(),
            )
            .unwrap(),
        )
    }
    fn params(thickness: f64, placement: ShellPlacement) -> PreciseQuadShellParams {
        PreciseQuadShellParams {
            thickness,
            placement,
            weights: vec![],
        }
    }
    #[test]
    fn precise_shell_independent_thickness_closure_and_source_anchors() {
        for thickness in [0.1, 0.12] {
            for placement in [
                ShellPlacement::Inward,
                ShellPlacement::Outward,
                ShellPlacement::Centered,
            ] {
                let mut source = plane();
                for p in source.vertices.values_mut() {
                    p[0] += 3.123456789;
                    p[1] += 4.44551924711307;
                }
                let faces = source.faces.keys().copied().collect::<Vec<_>>();
                let plan = plan_quad_shell(&source, &faces, &params(thickness, placement)).unwrap();
                let out = execute_reference(&plan).unwrap();
                assert_eq!(
                    (out.vertices.len(), out.faces.len(), out.edges.len()),
                    (8, 6, 12)
                );
                assert!(out.faces.values().all(|f| f.vertices.len() == 4));
                for (&front, &back) in plan.vertex_roles["front"]
                    .iter()
                    .zip(&plan.vertex_roles["back"])
                {
                    assert!(
                        (norm(sub(out.vertices[&front], out.vertices[&back])) - thickness).abs()
                            < 1e-12
                    );
                }
                let mut counts = BTreeMap::<_, (usize, i32)>::new();
                for f in out.faces.values() {
                    for (a, b) in f.boundary_corner_pairs().unwrap() {
                        let pair = [f.vertices[a], f.vertices[b]];
                        let c = counts.entry(key(pair)).or_default();
                        c.0 += 1;
                        c.1 += if pair[0] < pair[1] { 1 } else { -1 };
                    }
                }
                assert!(counts.values().all(|c| *c == (2, 0)));
                for recipe in &plan.positions {
                    assert_eq!(recipe.anchor, source.vertices[&recipe.anchor_vertex]);
                }
            }
        }
    }
    #[test]
    fn precise_shell_rejects_bad_selections_weights_and_collapsed_motion() {
        let source = plane();
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        for t in [0., -0.1, f64::NAN, f64::INFINITY, 1e-30] {
            assert!(
                plan_quad_shell(&source, &faces, &params(t, ShellPlacement::Centered)).is_err()
            );
        }
        assert!(
            plan_quad_shell(
                &source,
                &[faces[0], faces[0]],
                &params(0.1, ShellPlacement::Outward)
            )
            .is_err()
        );
        let mut p = params(0.1, ShellPlacement::Outward);
        p.weights.push(PreciseVertexThicknessWeight {
            vertex: VertexId(u64::MAX),
            weight: 1.,
        });
        assert!(plan_quad_shell(&source, &faces, &p).is_err());
        let cube = PreciseMeshV1::from(
            &crate::evaluate_reference(
                &crate::plan(
                    &PolyMesh::default(),
                    &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
                )
                .unwrap(),
            )
            .unwrap(),
        );
        assert!(
            plan_quad_shell(
                &cube,
                &cube.faces.keys().copied().collect::<Vec<_>>(),
                &params(0.1, ShellPlacement::Outward)
            )
            .is_err()
        );
    }
    #[test]
    fn precise_shell_preserves_unrelated_component_and_ordinary_topology_contract() {
        let legacy = crate::evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
            )
            .unwrap(),
        )
        .unwrap();
        let source = PreciseMeshV1::from(&legacy);
        let faces = source.faces.keys().copied().collect::<Vec<_>>();
        let ordinary = crate::plan(
            &legacy,
            &Operation::QuadShell {
                faces: faces.clone(),
                params: crate::quad_shell::QuadShellParams {
                    thickness: 0.125,
                    placement: ShellPlacement::Centered,
                    weights: vec![],
                },
            },
        )
        .unwrap();
        let precise =
            plan_quad_shell(&source, &faces, &params(0.125, ShellPlacement::Centered)).unwrap();
        assert_eq!(precise.topology.faces, ordinary.topology.faces);
        assert_eq!(precise.topology.edges, ordinary.topology.edges);
        assert_eq!(precise.output_roles, ordinary.output_roles);
        assert_eq!(precise.vertex_roles, ordinary.vertex_roles);
        assert_eq!(precise.provenance, ordinary.provenance);
        let mut source = source;
        let extra = [
            add_vertex(&mut source, [10., 1., 0.]).unwrap(),
            add_vertex(&mut source, [12., 1., 0.]).unwrap(),
            add_vertex(&mut source, [12., 1., 2.]).unwrap(),
            add_vertex(&mut source, [10., 1., 2.]).unwrap(),
        ];
        let id = add_face(&mut source, extra.to_vec(), vec![[0.5, 0.25]; 4], 42).unwrap();
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.1, 0.2, 0.3, 1.]; 4]);
        rebuild_edges(&mut source).unwrap();
        for e in source
            .edges
            .values_mut()
            .filter(|e| extra.contains(&e.vertices[0]))
        {
            e.crease = 0.75;
            e.seam = true;
        }
        let out = execute_reference(
            &plan_quad_shell(&source, &faces, &params(0.1, ShellPlacement::Centered)).unwrap(),
        )
        .unwrap();
        assert_eq!(out.faces[&id], source.faces[&id]);
        assert_eq!(
            out.game_attributes.colors[&id],
            source.game_attributes.colors[&id]
        );
        for v in extra {
            assert_eq!(out.vertices[&v], source.vertices[&v]);
        }
        for (id, e) in &source.edges {
            if extra.contains(&e.vertices[0]) {
                assert_eq!(&out.edges[id], e);
            }
        }
    }
    #[test]
    fn precise_shell_fields_and_weighted_thickness() {
        let mut source = plane();
        let face = *source.faces.keys().next().unwrap();
        source.faces.get_mut(&face).unwrap().material = 13;
        source.faces.get_mut(&face).unwrap().shading = FaceShading::Smooth;
        source
            .game_attributes
            .uv1
            .insert(face, vec![[0.25, 0.75]; 4]);
        source
            .game_attributes
            .colors
            .insert(face, vec![[0.2, 0.3, 0.4, 1.]; 4]);
        for edge in source.edges.values_mut() {
            edge.crease = 1.;
        }
        let v = *source.vertices.keys().next().unwrap();
        let mut p = params(0.1, ShellPlacement::Outward);
        p.weights.push(PreciseVertexThicknessWeight {
            vertex: v,
            weight: 1.25,
        });
        let plan = plan_quad_shell(&source, &[face], &p).unwrap();
        let out = execute_reference(&plan).unwrap();
        for f in out.faces.values() {
            assert_eq!(f.material, 13);
        }
        for id in plan.output_roles["front"]
            .iter()
            .chain(&plan.output_roles["back"])
        {
            assert_eq!(out.faces[id].shading, FaceShading::Smooth);
            assert_eq!(out.game_attributes.uv1[id], vec![[0.25, 0.75]; 4]);
        }
        assert!(
            out.game_attributes
                .colors
                .values()
                .flatten()
                .all(|p| *p == [0.2, 0.3, 0.4, 1.])
        );
        let back = plan.vertex_roles["back"][0];
        assert!((norm(sub(out.vertices[&v], out.vertices[&back])) - 0.125).abs() < 1e-12);
    }
}
