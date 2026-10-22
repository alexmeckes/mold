//! Equal-edge-distance planar truncation of bounded convex closed vertex fans.
//! A nonplanar cut ring is rejected rather than silently choosing a cap surface.
use super::*;

fn delta(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn unit(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let length = dot(v, v).sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(unsupported("vertex bevel has a degenerate direction"));
    }
    Ok(v.map(|x| x / length))
}
fn normal(mesh: &PolyMesh, face: &PolyFace) -> Result<[f64; 3], ModelError> {
    face_projection(mesh, face)?;
    let outer = face.ring_ranges()?[0].clone();
    let origin = mesh.vertices[&face.vertices[0]];
    let mut sum = [0.; 3];
    for pair in face.vertices[outer][1..].windows(2) {
        let n = cross(
            sub(mesh.vertices[&pair[0]], origin),
            sub(mesh.vertices[&pair[1]], origin),
        );
        for k in 0..3 {
            sum[k] += n[k];
        }
    }
    unit(sum)
}
fn lerp<const N: usize>(a: [f32; N], b: [f32; N], t: f64) -> [f32; N] {
    if a == b {
        return a;
    }
    std::array::from_fn(|k| (f64::from(a[k]) + (f64::from(b[k]) - f64::from(a[k])) * t) as f32)
}

pub(crate) fn build(
    source: &PolyMesh,
    vertices: &[VertexId],
    width: f32,
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    if vertices.is_empty()
        || vertices.len() > 32
        || vertices.iter().collect::<BTreeSet<_>>().len() != vertices.len()
        || !width.is_finite()
        || width <= 0.
        || !(1..=8).contains(&segments)
    {
        return Err(invalid(
            "vertex bevel requires 1..32 unique vertices, positive finite width and 1..8 segments",
        ));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 {
        return Err(unsupported(
            "vertex bevel source exceeds 4096 faces or 16384 vertices",
        ));
    }
    // Count a conservative triangulation budget before exact geometric audits.
    let source_triangles = source.faces.values().try_fold(0usize, |total, face| {
        let holes = face.ring_ranges()?.len() - 1;
        Ok::<_, ModelError>(total + face.vertices.len() + 2 * holes - 2)
    })?;
    if source_triangles > 16384 {
        return Err(unsupported("vertex bevel source exceeds 16384 triangles"));
    }
    validate(source)?;
    solid_orientation::certify(source)?;
    let selected = vertices.iter().copied().collect::<BTreeSet<_>>();
    if selected.iter().any(|v| !source.vertices.contains_key(v)) {
        return Err(invalid("vertex bevel selection contains an unknown vertex"));
    }
    if source
        .faces
        .values()
        .any(|f| f.vertices.iter().filter(|v| selected.contains(v)).count() > 1)
    {
        return Err(unsupported(
            "vertex bevel selected corners must have disjoint source-face neighborhoods",
        ));
    }
    let mut mesh = source.clone();
    let mut provenance = BTreeMap::new();
    let mut bevel_faces = vec![];
    let mut modified_faces = BTreeSet::new();
    let mut cut_vertices = vec![];
    let mut cap_edges = BTreeSet::new();
    let mut trimmed_edges = BTreeSet::new();
    let mut policies = BTreeMap::new();
    let w = f64::from(width);
    for &vertex in &selected {
        let origin = source.vertices[&vertex].map(f64::from);
        let parents = source
            .faces
            .iter()
            .filter(|(_, f)| f.vertices.contains(&vertex))
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        if !(3..=16).contains(&parents.len()) {
            return Err(unsupported(
                "vertex bevel requires a closed fan of 3..16 incident faces",
            ));
        }
        let has_colors = parents
            .iter()
            .filter(|id| source.game_attributes.colors.contains_key(id))
            .count();
        if has_colors != 0 && has_colors != parents.len() {
            return Err(unsupported(
                "vertex bevel requires colors on every incident face or none",
            ));
        }
        let has_uv1 = parents
            .iter()
            .any(|id| source.game_attributes.uv1.contains_key(id));
        let mut next = BTreeMap::new();
        let mut neighbors = BTreeSet::new();
        let mut normals = vec![];
        for &id in &parents {
            let face = &source.faces[&id];
            let outer = face.ring_ranges()?[0].clone();
            let i = face.vertices.iter().position(|v| *v == vertex).unwrap();
            if !outer.contains(&i) {
                return Err(unsupported(
                    "vertex bevel does not cut hole-boundary vertices",
                ));
            }
            let previous = face.vertices[if i == 0 { outer.end - 1 } else { i - 1 }];
            let following = face.vertices[if i + 1 == outer.end { 0 } else { i + 1 }];
            // The cap traverses the reverse of each retained face's new cut edge.
            if next.insert(following, previous).is_some() {
                return Err(unsupported(
                    "vertex bevel fan branches or has inconsistent winding",
                ));
            }
            neighbors.extend([previous, following]);
            normals.push(normal(source, face)?);
        }
        if neighbors.len() != parents.len() || next.len() != parents.len() {
            return Err(unsupported("vertex bevel requires one manifold closed fan"));
        }
        let mut ring = vec![];
        let start = *neighbors.first().unwrap();
        let mut current = start;
        loop {
            ring.push(current);
            current = next
                .remove(&current)
                .ok_or_else(|| unsupported("vertex bevel fan is open"))?;
            if current == start {
                break;
            }
            if ring.len() >= parents.len() {
                return Err(unsupported("vertex bevel fan does not close"));
            }
        }
        if !next.is_empty() {
            return Err(unsupported("vertex bevel has disconnected vertex fans"));
        }
        let mut split = BTreeMap::new();
        let mut points = BTreeMap::new();
        let mut parameters = BTreeMap::new();
        for &neighbor in &ring {
            let d = delta(source.vertices[&neighbor].map(f64::from), origin);
            let length = dot(d, d).sqrt();
            if !length.is_finite() || w >= length * 0.5 {
                return Err(unsupported(
                    "vertex bevel width must be less than half every incident edge length",
                ));
            }
            let t = w / length;
            let expected = std::array::from_fn(|k| origin[k] + d[k] * t);
            let point = expected.map(|x| x as f32);
            if (0..3).any(|k| {
                !point[k].is_finite() || (f64::from(point[k]) - expected[k]).abs() > w * 1e-5
            }) {
                return Err(unsupported(
                    "vertex bevel exceeds width-relative f32 rounding audit 1e-5",
                ));
            }
            let id = add_vertex(&mut mesh, point)?;
            split.insert(neighbor, id);
            points.insert(neighbor, expected);
            parameters.insert(neighbor, t);
            cut_vertices.push(id);
            let old = source
                .edges
                .values()
                .find(|e| key(e.vertices) == key([vertex, neighbor]))
                .ok_or_else(|| invalid("vertex bevel fan edge is absent"))?;
            let pair = key([id, neighbor]);
            policies.insert(pair, (old.seam, old.crease));
            trimmed_edges.insert(pair);
        }
        let a = points[&ring[0]];
        let mut area = [0.; 3];
        for pair in ring[1..].windows(2) {
            let n = cross(delta(points[&pair[0]], a), delta(points[&pair[1]], a));
            for k in 0..3 {
                area[k] += n[k];
            }
        }
        let cap_normal = unit(area)?;
        if dot(delta(origin, a), cap_normal) <= w * 1e-7 {
            return Err(unsupported(
                "vertex bevel requires an outward convex corner",
            ));
        }
        if points
            .values()
            .any(|p| dot(delta(*p, a), cap_normal).abs() > w * 1e-7)
        {
            return Err(unsupported(
                "equal-distance vertex bevel cut ring is nonplanar",
            ));
        }
        // Every incident source face must lie behind the cut, except the corner.
        // This also proves remote hole boundaries on these faces survive unchanged.
        for &id in &parents {
            if source.faces[&id]
                .vertices
                .iter()
                .filter(|v| **v != vertex)
                .any(|v| dot(delta(source.vertices[v].map(f64::from), a), cap_normal) >= -w * 1e-7)
            {
                return Err(unsupported(
                    "vertex bevel cut reaches a nonlocal source-face corner",
                ));
            }
        }
        // Certify local convexity independently of cap orientation.
        if normals.iter().any(|n| {
            neighbors
                .iter()
                .any(|v| dot(delta(source.vertices[v].map(f64::from), origin), *n) > w * 1e-7)
        }) {
            return Err(unsupported("vertex bevel requires a convex incident fan"));
        }
        let tangent = unit(delta(points[&ring[1]], a))?;
        let bitangent = cross(cap_normal, tangent);
        let generated_uv = ring
            .iter()
            .map(|v| {
                let d = delta(points[v], a);
                [dot(d, tangent) as f32, dot(d, bitangent) as f32]
            })
            .collect::<Vec<_>>();
        let generated_colors = if has_colors != 0 {
            Some(
                ring.iter()
                    .map(|neighbor| {
                        let id = parents
                            .iter()
                            .find(|id| source.faces[id].vertices.contains(neighbor))
                            .unwrap();
                        let f = &source.faces[id];
                        let c = &source.game_attributes.colors[id];
                        let i = f.vertices.iter().position(|v| *v == vertex).unwrap();
                        let j = f.vertices.iter().position(|v| v == neighbor).unwrap();
                        lerp(c[i], c[j], parameters[neighbor])
                    })
                    .collect::<Vec<_>>(),
            )
        } else {
            None
        };
        for &id in &parents {
            let old = &source.faces[&id];
            let ranges = old.ring_ranges()?;
            let outer = &ranges[0];
            let mut face = old.clone();
            face.vertices.clear();
            face.corner_uvs.clear();
            let mut uv1 = source.game_attributes.uv1.get(&id).map(|_| Vec::new());
            let mut colors = source.game_attributes.colors.get(&id).map(|_| Vec::new());
            for i in 0..old.vertices.len() {
                if old.vertices[i] == vertex {
                    let previous = if i == 0 { outer.end - 1 } else { i - 1 };
                    let following = if i + 1 == outer.end { 0 } else { i + 1 };
                    for j in [previous, following] {
                        let neighbor = old.vertices[j];
                        let t = parameters[&neighbor];
                        face.vertices.push(split[&neighbor]);
                        face.corner_uvs
                            .push(lerp(old.corner_uvs[i], old.corner_uvs[j], t));
                        if let Some(values) = &mut uv1 {
                            let src = &source.game_attributes.uv1[&id];
                            values.push(lerp(src[i], src[j], t));
                        }
                        if let Some(values) = &mut colors {
                            let src = &source.game_attributes.colors[&id];
                            values.push(lerp(src[i], src[j], t));
                        }
                    }
                } else {
                    face.vertices.push(old.vertices[i]);
                    face.corner_uvs.push(old.corner_uvs[i]);
                    if let Some(values) = &mut uv1 {
                        values.push(source.game_attributes.uv1[&id][i]);
                    }
                    if let Some(values) = &mut colors {
                        values.push(source.game_attributes.colors[&id][i]);
                    }
                }
            }
            face.hole_starts.iter_mut().for_each(|s| *s += 1);
            face.quad_diagonal = None;
            mesh.faces.insert(id, face);
            if let Some(values) = uv1 {
                mesh.game_attributes.uv1.insert(id, values);
            }
            if let Some(values) = colors {
                mesh.game_attributes.colors.insert(id, values);
            }
            provenance.insert(id, vec![id]);
            modified_faces.insert(id);
        }
        // Convexity makes homothetic planar rings an unambiguous cap surface.
        for i in 0..ring.len() {
            let prev = points[&ring[(i + ring.len() - 1) % ring.len()]];
            let cur = points[&ring[i]];
            let next = points[&ring[(i + 1) % ring.len()]];
            if dot(cross(delta(cur, prev), delta(next, cur)), cap_normal) <= w * w * 1e-9 {
                return Err(unsupported("vertex bevel cut ring must be strictly convex"));
            }
        }
        let count = ring.len();
        let center: [f64; 3] =
            std::array::from_fn(|k| points.values().map(|p| p[k]).sum::<f64>() / count as f64);
        let center_uv: [f32; 2] = std::array::from_fn(|k| {
            (generated_uv.iter().map(|p| f64::from(p[k])).sum::<f64>() / count as f64) as f32
        });
        let center_color: Option<[f32; 4]> = generated_colors.as_ref().map(|values| {
            std::array::from_fn(|k| {
                (values.iter().map(|p| f64::from(p[k])).sum::<f64>() / count as f64) as f32
            })
        });
        let mut outer = ring.iter().map(|v| split[v]).collect::<Vec<_>>();
        let mut outer_uv = generated_uv.clone();
        let mut outer_colors = generated_colors.clone();
        let mut patches = vec![];
        for level in 1..segments {
            let t = f64::from(level) / f64::from(segments);
            let mut inner = vec![];
            for v in &ring {
                let expected: [f64; 3] =
                    std::array::from_fn(|k| points[v][k] + (center[k] - points[v][k]) * t);
                let p = expected.map(|x| x as f32);
                if (0..3)
                    .any(|k| !p[k].is_finite() || (f64::from(p[k]) - expected[k]).abs() > w * 1e-5)
                {
                    return Err(unsupported(
                        "vertex bevel cap refinement exceeds width-relative f32 rounding audit 1e-5",
                    ));
                }
                let id = add_vertex(&mut mesh, p)?;
                cut_vertices.push(id);
                inner.push(id);
            }
            let inner_uv = generated_uv
                .iter()
                .map(|uv| lerp(*uv, center_uv, t))
                .collect::<Vec<_>>();
            let inner_colors = generated_colors.as_ref().map(|values| {
                values
                    .iter()
                    .map(|c| lerp(*c, center_color.unwrap(), t))
                    .collect::<Vec<_>>()
            });
            for i in 0..count {
                let j = (i + 1) % count;
                patches.push((
                    vec![outer[i], outer[j], inner[j], inner[i]],
                    vec![outer_uv[i], outer_uv[j], inner_uv[j], inner_uv[i]],
                    outer_colors.as_ref().map(|c| {
                        vec![
                            c[i],
                            c[j],
                            inner_colors.as_ref().unwrap()[j],
                            inner_colors.as_ref().unwrap()[i],
                        ]
                    }),
                ));
            }
            outer = inner;
            outer_uv = inner_uv;
            outer_colors = inner_colors;
        }
        patches.push((outer, outer_uv, outer_colors));
        for (vertices, uv, colors) in patches {
            let cap = add_face(
                &mut mesh,
                vertices,
                uv.clone(),
                source.faces[&parents[0]].material,
            )?;
            if has_uv1 {
                mesh.game_attributes.uv1.insert(cap, uv);
            }
            if let Some(values) = colors {
                mesh.game_attributes.colors.insert(cap, values);
            }
            provenance.insert(cap, parents.clone());
            bevel_faces.push(cap);
        }
        for i in 0..ring.len() {
            let pair = key([split[&ring[i]], split[&ring[(i + 1) % ring.len()]]]);
            cap_edges.insert(pair);
            policies.insert(pair, (true, 1.));
        }
    }
    for vertex in &selected {
        mesh.vertices.remove(vertex);
    }
    rebuild_edges(&mut mesh)?;
    for edge in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(edge.vertices)) {
            edge.seam = seam;
            edge.crease = crease;
        }
    }
    if mesh.faces.len() > 8192 || mesh.vertices.len() > 32768 {
        return Err(unsupported(
            "vertex bevel output exceeds 8192 faces or 32768 vertices",
        ));
    }
    validate(&mesh)?;
    if triangulate(&mesh)?.mesh.triangles.len() > 32768 {
        return Err(unsupported("vertex bevel output exceeds 32768 triangles"));
    }
    solid_orientation::certify(&mesh)?;
    let modified_faces = modified_faces.into_iter().collect::<Vec<_>>();
    let mut all = modified_faces.clone();
    all.extend(&bevel_faces);
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), all),
            ("modified_faces".into(), modified_faces),
            ("bevel_faces".into(), bevel_faces),
        ]),
        provenance,
    )?;
    plan.vertex_roles
        .insert("cut_vertices".into(), cut_vertices);
    for (name, pairs) in [
        ("bevel_boundary", cap_edges),
        ("trimmed_edges", trimmed_edges),
    ] {
        plan.edge_roles.insert(
            name.into(),
            plan.topology
                .edges
                .iter()
                .filter(|(_, e)| pairs.contains(&key(e.vertices)))
                .map(|(&id, _)| id)
                .collect(),
        );
    }
    Ok(plan)
}
