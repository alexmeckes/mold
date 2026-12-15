//! Explicit-target edge contraction on a bounded mixed polygon surface.
//!
//! Position targets retain the lowest-ID endpoint; vertex targets retain that
//! endpoint. Every surviving merged corner takes the exact survivor's UV0,
//! UV1 and RGBA sample. Other corners retain their own source samples. Existing
//! chart discontinuities in the endpoint stars reject, rather than being averaged.
use super::*;
use num_bigint::BigInt;

// Common dyadic units of 2^-149 make the endpoint motion bound exact for the
// authored f32 values, including equality and values near the bound.
fn dyadic(value: f32) -> BigInt {
    let bits = value.to_bits();
    let exponent = (bits >> 23) & 255;
    let mantissa = bits & 0x7fffff;
    let n = if exponent == 0 {
        BigInt::from(mantissa)
    } else {
        BigInt::from(mantissa | 0x800000) << ((exponent - 1) as usize)
    };
    if bits >> 31 == 0 { n } else { -n }
}

/// Check the complete oriented vertex fans, including the boundary degree.
fn manifold(mesh: &PolyMesh) -> Result<BTreeSet<VertexId>, ModelError> {
    let mut edges = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId)>>::new();
    let mut stars = BTreeMap::<VertexId, BTreeSet<FaceId>>::new();
    for (&id, f) in &mesh.faces {
        for &v in &f.vertices {
            stars.entry(v).or_default().insert(id);
        }
        for (i, j) in f.boundary_corner_pairs()? {
            edges
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push((id, f.vertices[i]));
        }
    }
    let mut adjacent = BTreeMap::<VertexId, Vec<(FaceId, FaceId)>>::new();
    let mut boundary = BTreeMap::<VertexId, usize>::new();
    for (pair, owners) in edges {
        match owners.as_slice() {
            [_] => {
                for v in pair {
                    *boundary.entry(v).or_default() += 1;
                }
            }
            [a, b] if a.1 != b.1 => {
                for v in pair {
                    adjacent.entry(v).or_default().push((a.0, b.0));
                }
            }
            _ => {
                return Err(unsupported(
                    "collapse_edge_to requires oriented manifold edges",
                ));
            }
        }
    }
    for (v, star) in stars {
        if !matches!(boundary.get(&v).copied().unwrap_or(0), 0 | 2) {
            return Err(unsupported(
                "collapse_edge_to requires manifold boundary vertices",
            ));
        }
        let mut reached = BTreeSet::from([*star.first().unwrap()]);
        loop {
            let before = reached.len();
            for &(a, b) in adjacent.get(&v).into_iter().flatten() {
                if reached.contains(&a) || reached.contains(&b) {
                    reached.extend([a, b]);
                }
            }
            if reached.len() == before {
                break;
            }
        }
        if reached != star {
            return Err(unsupported(
                "collapse_edge_to requires connected manifold vertex fans",
            ));
        }
    }
    Ok(boundary.into_keys().collect())
}

/// The complete simplicial link condition includes edges of each vertex link.
/// Vertex-neighbor intersection alone would admit contraction of a tetrahedron.
fn link_condition(source: &PolyMesh, pair: [VertexId; 2]) -> Result<(), ModelError> {
    let mut vertices = [BTreeSet::new(), BTreeSet::new()];
    let mut edges = [BTreeSet::new(), BTreeSet::new()];
    let mut opposite = BTreeSet::new();
    for face in source.faces.values() {
        for t in face_triangles(source, face)? {
            let t = t.map(|i| face.vertices[i]);
            for k in 0..2 {
                if t.contains(&pair[k]) {
                    let other = t.into_iter().filter(|&v| v != pair[k]).collect::<Vec<_>>();
                    vertices[k].extend(other.iter().copied());
                    edges[k].insert(key([other[0], other[1]]));
                }
            }
            if pair.iter().all(|v| t.contains(v)) {
                opposite.extend(t.into_iter().filter(|v| !pair.contains(v)));
            }
        }
    }
    if opposite.is_empty()
        || opposite.len() > 2
        || vertices[0]
            .intersection(&vertices[1])
            .copied()
            .collect::<BTreeSet<_>>()
            != opposite
        || edges[0].intersection(&edges[1]).next().is_some()
    {
        return Err(unsupported(
            "collapse_edge_to violates the physical triangle link condition",
        ));
    }
    Ok(())
}

fn endpoint_sample<const N: usize>(
    source: &PolyMesh,
    channel: &BTreeMap<FaceId, Vec<[f32; N]>>,
    vertex: VertexId,
) -> Result<Option<[f32; N]>, ModelError> {
    let mut sample = None;
    let mut presence = None;
    for (&id, face) in &source.faces {
        let Some(i) = face.vertices.iter().position(|&v| v == vertex) else {
            continue;
        };
        let value = channel.get(&id).map(|values| values[i]);
        if presence.is_some_and(|old| old != value.is_some())
            || sample
                .zip(value)
                .is_some_and(|(a, b): ([f32; N], [f32; N])| {
                    a.map(f32::to_bits) != b.map(f32::to_bits)
                })
        {
            return Err(unsupported(
                "collapse_edge_to protects endpoint corner chart boundaries",
            ));
        }
        presence = Some(value.is_some());
        sample = value;
    }
    Ok(sample)
}

fn normal(points: [[f32; 3]; 3]) -> [f64; 3] {
    cross(sub(points[1], points[0]), sub(points[2], points[0]))
}

fn orientation(old: [[f32; 3]; 3], new: [[f32; 3]; 3]) -> Result<(), ModelError> {
    let a = normal(old);
    let b = normal(new);
    let area = dot(b, b).sqrt();
    let scale2 = (0..3)
        .map(|i| {
            let d = sub(new[i], new[(i + 1) % 3]);
            dot(d, d)
        })
        .fold(0., f64::max);
    if !area.is_finite() || area <= scale2 * 1e-7 || dot(a, b) <= dot(a, a).sqrt() * area * 1e-6 {
        return Err(unsupported(
            "collapse_edge_to inverts or degenerates a surviving physical triangle",
        ));
    }
    Ok(())
}

pub(crate) fn plan(
    source: &PolyMesh,
    edge: EdgeId,
    target: &merge_vertices::Target,
    max_displacement: f32,
) -> Result<OperationPlan, ModelError> {
    if !max_displacement.is_finite() || max_displacement < 0. {
        return Err(invalid(
            "collapse_edge_to max_displacement must be finite and nonnegative",
        ));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "collapse_edge_to source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let count = source.faces.values().try_fold(0usize, |n, face| {
        face.ring_ranges()?;
        Ok::<_, ModelError>(n.saturating_add(face.vertices.len() + 2 * face.hole_starts.len() - 2))
    })?;
    if count > 16384 {
        return Err(unsupported(
            "collapse_edge_to source exceeds 16384 triangles",
        ));
    }
    validate(source)?;
    let boundary = manifold(source)?;
    let pair = source
        .edges
        .get(&edge)
        .ok_or_else(|| invalid("missing collapse edge"))?
        .vertices;
    let (survivor, position) = match *target {
        merge_vertices::Target::Vertex { vertex } if pair.contains(&vertex) => {
            (vertex, source.vertices[&vertex])
        }
        merge_vertices::Target::Vertex { .. } => {
            return Err(invalid(
                "collapse_edge_to vertex target must be an endpoint",
            ));
        }
        merge_vertices::Target::Position { position } => (*pair.iter().min().unwrap(), position),
    };
    if position.iter().any(|p| !p.is_finite()) {
        return Err(invalid(
            "collapse_edge_to requires a finite target position",
        ));
    }
    for v in pair {
        let distance2 = (0..3)
            .map(|k| {
                let d = dyadic(position[k]) - dyadic(source.vertices[&v][k]);
                &d * &d
            })
            .sum::<BigInt>();
        let bound = dyadic(max_displacement);
        if distance2 > &bound * &bound {
            return Err(unsupported(
                "collapse_edge_to target exceeds an endpoint max_displacement bound",
            ));
        }
    }
    let affected = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().any(|v| pair.contains(v)))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    let owners = affected
        .iter()
        .filter(|id| pair.iter().all(|v| source.faces[*id].vertices.contains(v)))
        .count();
    if boundary.contains(&pair[0]) && boundary.contains(&pair[1]) && owners != 1 {
        return Err(unsupported(
            "collapse_edge_to cannot join boundary vertices across an interior edge",
        ));
    }
    if source
        .edges
        .values()
        .any(|e| e.vertices.iter().any(|v| pair.contains(v)) && (e.seam || e.crease != 0.))
    {
        return Err(unsupported(
            "collapse_edge_to endpoint star contains protected seam or crease metadata",
        ));
    }
    let first = &source.faces[affected
        .first()
        .ok_or_else(|| invalid("collapse edge has no incident faces"))?];
    if affected.iter().any(|id| {
        let f = &source.faces[id];
        !f.hole_starts.is_empty() || f.material != first.material || f.shading != first.shading
    }) {
        return Err(unsupported(
            "collapse_edge_to protects material/shading boundaries and excludes holed incident faces",
        ));
    }
    link_condition(source, pair)?;
    let uv0 = source
        .faces
        .iter()
        .map(|(&id, f)| (id, f.corner_uvs.clone()))
        .collect::<BTreeMap<_, _>>();
    for v in pair {
        endpoint_sample(source, &uv0, v)?;
        endpoint_sample(source, &source.game_attributes.uv1, v)?;
        endpoint_sample(source, &source.game_attributes.colors, v)?;
    }
    let survivor_uv = endpoint_sample(source, &uv0, survivor)?.unwrap();
    let survivor_uv1 = endpoint_sample(source, &source.game_attributes.uv1, survivor)?;
    let survivor_color = endpoint_sample(source, &source.game_attributes.colors, survivor)?;
    // A disappearing triangle must not erase an optional-channel boundary
    // between the two endpoint stars.
    let removed = *pair.iter().find(|&&v| v != survivor).unwrap();
    if survivor_uv1.is_some()
        != endpoint_sample(source, &source.game_attributes.uv1, removed)?.is_some()
        || survivor_color.is_some()
            != endpoint_sample(source, &source.game_attributes.colors, removed)?.is_some()
    {
        return Err(unsupported(
            "collapse_edge_to protects optional corner channel boundaries",
        ));
    }
    let mapped = |v| if pair.contains(&v) { survivor } else { v };
    let mut mesh = source.clone();
    mesh.vertices.remove(&removed);
    mesh.vertices.insert(survivor, position);
    let mut live = vec![];
    for id in affected {
        let old = &source.faces[&id];
        let mut kept: Vec<usize> = vec![];
        // Adjacent merged corners retain the survivor corner when present.
        for i in 0..old.vertices.len() {
            if let Some(&j) = kept.last()
                && mapped(old.vertices[j]) == mapped(old.vertices[i])
            {
                if old.vertices[i] == survivor {
                    *kept.last_mut().unwrap() = i;
                }
            } else {
                kept.push(i);
            }
        }
        if kept.len() > 1
            && mapped(old.vertices[kept[0]]) == mapped(old.vertices[*kept.last().unwrap()])
        {
            let last = kept.pop().unwrap();
            if old.vertices[last] == survivor {
                kept[0] = last;
            }
        }
        if kept.len() < 3 {
            if old.vertices.len() != 3 {
                return Err(unsupported(
                    "collapse_edge_to would erase a nontriangle face",
                ));
            }
            mesh.faces.remove(&id);
            mesh.game_attributes.uv1.remove(&id);
            mesh.game_attributes.colors.remove(&id);
            continue;
        }
        let face = mesh.faces.get_mut(&id).unwrap();
        face.vertices = kept.iter().map(|&i| mapped(old.vertices[i])).collect();
        if face.vertices.iter().copied().collect::<BTreeSet<_>>().len() != face.vertices.len() {
            return Err(unsupported(
                "collapse_edge_to creates nonadjacent repeated polygon corners",
            ));
        }
        if face.vertices.len() != 4 {
            face.quad_diagonal = None;
        }
        face.corner_uvs = kept
            .iter()
            .map(|&i| {
                if pair.contains(&old.vertices[i]) {
                    survivor_uv
                } else {
                    old.corner_uvs[i]
                }
            })
            .collect();
        if let Some(values) = source.game_attributes.uv1.get(&id) {
            mesh.game_attributes.uv1.insert(
                id,
                kept.iter()
                    .map(|&i| {
                        if pair.contains(&old.vertices[i]) {
                            survivor_uv1.unwrap()
                        } else {
                            values[i]
                        }
                    })
                    .collect(),
            );
        }
        if let Some(values) = source.game_attributes.colors.get(&id) {
            mesh.game_attributes.colors.insert(
                id,
                kept.iter()
                    .map(|&i| {
                        if pair.contains(&old.vertices[i]) {
                            survivor_color.unwrap()
                        } else {
                            values[i]
                        }
                    })
                    .collect(),
            );
        }
        // Audit the actual stored source triangles independently of a changed
        // polygon triangulation. Only triangles containing both endpoints retire.
        let mut old_normal = [0.; 3];
        for t in face_triangles(source, old)? {
            let ids = t.map(|i| old.vertices[i]);
            let before = ids.map(|v| source.vertices[&v]);
            let n = normal(before);
            for k in 0..3 {
                old_normal[k] += n[k];
            }
            if pair.iter().all(|v| ids.contains(v)) {
                continue;
            }
            orientation(before, ids.map(|v| mesh.vertices[&mapped(v)]))?;
        }
        for t in face_triangles(&mesh, &mesh.faces[&id])? {
            let p = t.map(|i| mesh.vertices[&mesh.faces[&id].vertices[i]]);
            let n = normal(p);
            if dot(old_normal, n) <= dot(old_normal, old_normal).sqrt() * dot(n, n).sqrt() * 1e-6 {
                return Err(unsupported(
                    "collapse_edge_to reverses a candidate physical triangle",
                ));
            }
            let scale2 = (0..3)
                .map(|i| {
                    let d = sub(p[i], p[(i + 1) % 3]);
                    dot(d, d)
                })
                .fold(0., f64::max);
            if dot(n, n).sqrt() <= scale2 * 1e-7 {
                return Err(unsupported(
                    "collapse_edge_to degenerates a candidate physical triangle",
                ));
            }
        }
        live.push(id);
    }
    if !mesh.faces.values().any(|f| f.vertices.contains(&survivor)) {
        return Err(unsupported(
            "collapse_edge_to cannot erase the complete endpoint surface",
        ));
    }
    rebuild_edges(&mut mesh)?;
    manifold(&mesh)?;
    // A represented target must have useful local f32 resolution. This relative
    // guard does not snap the authored position or relax geometric validation.
    let scale = mesh
        .edges
        .values()
        .filter(|e| e.vertices.contains(&survivor))
        .map(|e| {
            let d = sub(mesh.vertices[&e.vertices[0]], mesh.vertices[&e.vertices[1]]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if scale <= 0.
        || position
            .iter()
            .any(|&p| f64::from(p).abs() * f64::from(f32::EPSILON) > scale * 2e-6)
    {
        return Err(unsupported(
            "collapse_edge_to dimension-relative f32 target resolution audit failed",
        ));
    }
    let descendants = mesh
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&survivor))
        .map(|(&id, _)| id)
        .collect();
    let provenance = live.iter().map(|&id| (id, vec![id])).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), live)]),
        provenance,
    )?;
    plan.vertex_roles.insert("survivor".into(), vec![survivor]);
    plan.edge_roles.insert("descendants".into(), descendants);
    Ok(plan)
}
