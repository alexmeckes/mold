//! Physical parallel support loops inside an explicitly selected planar quad collar.
use super::*;

type Incidence = BTreeMap<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>;

fn interpolate<const N: usize>(
    values: &[[f32; N]],
    weights: &[(usize, usize, f64)],
) -> Result<Vec<[f32; N]>, ModelError> {
    let scale = values
        .iter()
        .flatten()
        .map(|v| f64::from(v.abs()))
        .fold(1., f64::max);
    weights
        .iter()
        .map(|&(a, b, t)| {
            let p: [f64; N] = std::array::from_fn(|k| {
                f64::from(values[a][k]) * (1. - t) + f64::from(values[b][k]) * t
            });
            let q = p.map(|v| v as f32);
            if p.iter()
                .zip(q)
                .any(|(p, q)| !q.is_finite() || (p - f64::from(q)).abs() > scale * 2e-6)
            {
                return Err(unsupported(
                    "internal edge offset attribute samples exceed channel-relative precision",
                ));
            }
            Ok(q)
        })
        .collect()
}

fn face(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    owner: FaceId,
    vertices: Vec<VertexId>,
    weights: &[(usize, usize, f64)],
) -> Result<FaceId, ModelError> {
    let parent = &source.faces[&owner];
    let id = add_face(
        mesh,
        vertices,
        interpolate(&parent.corner_uvs, weights)?,
        parent.material,
    )?;
    mesh.faces.get_mut(&id).unwrap().shading = parent.shading;
    if let Some(values) = source.game_attributes.uv1.get(&owner) {
        mesh.game_attributes
            .uv1
            .insert(id, interpolate(values, weights)?);
    }
    if let Some(values) = source.game_attributes.colors.get(&owner) {
        mesh.game_attributes
            .colors
            .insert(id, interpolate(values, weights)?);
    }
    Ok(id)
}

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    side_faces: &[FaceId],
    distance: f32,
    miter_limit: f32,
) -> Result<OperationPlan, ModelError> {
    if !distance.is_finite()
        || distance <= 0.
        || !miter_limit.is_finite()
        || !(1.0..=64.0).contains(&miter_limit)
    {
        return Err(invalid(
            "internal edge offset requires positive finite distance and miter limit in [1,64]",
        ));
    }
    if !(3..=256).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || side_faces.len() != edges.len()
        || side_faces.iter().collect::<BTreeSet<_>>().len() != side_faces.len()
    {
        return Err(invalid(
            "internal edge offset requires 3..256 distinct edges and equally many distinct side faces",
        ));
    }
    if source.faces.len().saturating_add(edges.len()) > 4096
        || source.vertices.len().saturating_add(edges.len()) > 16384
        || source.edges.len().saturating_add(2 * edges.len()) > 32768
    {
        return Err(unsupported(
            "internal edge offset source plus candidate exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let triangles = source.faces.values().fold(0usize, |n, f| {
        n.saturating_add(
            f.vertices
                .len()
                .saturating_add(f.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    });
    if triangles.saturating_add(edges.len() * 2) > 16384 {
        return Err(unsupported(
            "internal edge offset source plus candidate exceeds 16384 triangles",
        ));
    }
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("internal edge offset requires live edges"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let sides = select_faces(source, side_faces)?;
    let mut incidence = Incidence::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            let [a, b] = [f.vertices[i], f.vertices[j]];
            incidence.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut used = BTreeSet::new();
    for pair in &selected {
        let entries = incidence
            .get(pair)
            .ok_or_else(|| invalid("internal edge offset edge has no incident face"))?;
        if entries.len() != 2 || entries[0].1 != entries[1].2 || entries[0].2 != entries[1].1 {
            return Err(unsupported(
                "internal edge offset requires internal oriented manifold loop edges",
            ));
        }
        let side = entries
            .iter()
            .filter(|(f, _, _)| sides.contains(f))
            .collect::<Vec<_>>();
        if side.len() != 1 || !used.insert(side[0].0) {
            return Err(unsupported(
                "internal edge offset requires exactly one distinct side face per loop edge",
            ));
        }
        let &(owner, a, b) = side[0];
        if next.insert(a, b).is_some() || previous.insert(b, a).is_some() {
            return Err(unsupported(
                "internal edge offset loop branches or has mixed side winding",
            ));
        }
        owners.insert(*pair, owner);
    }
    if used != sides || next.keys().any(|v| !previous.contains_key(v)) {
        return Err(unsupported(
            "internal edge offset requires a closed loop with exactly its incident side faces",
        ));
    }
    let start = *next.first_key_value().unwrap().0;
    let mut ordered = vec![];
    let mut cursor = start;
    while let Some(b) = next.remove(&cursor) {
        ordered.push((cursor, b, owners[&key([cursor, b])]));
        cursor = b;
    }
    if !next.is_empty() || cursor != start {
        return Err(unsupported(
            "internal edge offset requires one simple connected loop",
        ));
    }
    let roots = ordered.iter().map(|v| v.0).collect::<BTreeSet<_>>();
    let mut outer = BTreeMap::new();
    for &(a, b, owner) in &ordered {
        let f = &source.faces[&owner];
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() || f.quad_diagonal.is_some() {
            return Err(unsupported(
                "internal edge offset side faces require ordinary unholed planar quads",
            ));
        }
        let i = f.vertices.iter().position(|&v| v == a).unwrap();
        if f.vertices[(i + 1) % 4] != b {
            return Err(unsupported(
                "internal edge offset side face winding is inconsistent",
            ));
        }
        for (root, far) in [(a, f.vertices[(i + 3) % 4]), (b, f.vertices[(i + 2) % 4])] {
            if roots.contains(&far) || outer.insert(root, far).is_some_and(|old| old != far) {
                return Err(unsupported(
                    "internal edge offset side faces must form one conforming quad collar",
                ));
            }
        }
    }
    if outer.values().collect::<BTreeSet<_>>().len() != outer.len() {
        return Err(unsupported(
            "internal edge offset collar outer loop must be simple",
        ));
    }
    for (&a, &b) in &outer {
        let entries = &incidence[&key([a, b])];
        if entries.len() != 2 || entries.iter().any(|v| !sides.contains(&v.0)) {
            return Err(unsupported(
                "internal edge offset collar rails must have exactly two selected side faces",
            ));
        }
    }
    boundary_extrude::source_budget(source)?;
    let f = &source.faces[&ordered[0].2];
    let triangle = face_triangles(source, f)?[0].map(|i| source.vertices[&f.vertices[i]]);
    let n = cross(sub(triangle[1], triangle[0]), sub(triangle[2], triangle[0]));
    let n = n.map(|v| v / dot(n, n).sqrt());
    let origin = source.vertices[&start];
    let mut feature = f64::from(distance);
    let mut inward = vec![];
    for &(a, b, owner) in &ordered {
        let tangent = sub(source.vertices[&b], source.vertices[&a]);
        let length = dot(tangent, tangent).sqrt();
        feature = feature.min(length);
        inward.push(cross(n, tangent.map(|v| v / length)));
        for t in face_triangles(source, &source.faces[&owner])? {
            let p = t.map(|i| source.vertices[&source.faces[&owner].vertices[i]]);
            if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), n) <= 0. {
                return Err(unsupported(
                    "internal edge offset requires consistently oriented collar faces",
                ));
            }
        }
    }
    let mut positions = vec![];
    let mut fractions = BTreeMap::new();
    let mut operand_magnitudes = vec![];
    for (i, &(a, _, _)) in ordered.iter().enumerate() {
        let u = inward[(i + ordered.len() - 1) % ordered.len()];
        let v = inward[i];
        let denominator = 1. + dot(u, v);
        if denominator <= 1e-12 {
            return Err(unsupported(
                "internal edge offset has unstable reversing miter",
            ));
        }
        let miter: [f64; 3] = std::array::from_fn(|k| (u[k] + v[k]) / denominator);
        if dot(miter, miter).sqrt() > f64::from(miter_limit) * (1. + 1e-12) {
            return Err(unsupported(
                "internal edge offset exceeds explicit miter limit",
            ));
        }
        let old = source.vertices[&a].map(f64::from);
        let delta = miter.map(|v| v * f64::from(distance));
        let target = std::array::from_fn(|k| old[k] + delta[k]);
        operand_magnitudes.push(
            old.into_iter()
                .chain(delta)
                .map(f64::abs)
                .fold(0., f64::max),
        );
        let rail = sub(source.vertices[&outer[&a]], source.vertices[&a]);
        let t = dot(delta, rail) / dot(rail, rail);
        if !t.is_finite() || t <= 0. || t >= 1. {
            return Err(unsupported(
                "internal edge offset reaches or leaves the selected collar",
            ));
        }
        let residual: [f64; 3] = std::array::from_fn(|k| delta[k] - rail[k] * t);
        if dot(residual, residual).sqrt() > feature * 2e-6 {
            return Err(unsupported(
                "internal edge offset physical miter must lie on the existing collar rail",
            ));
        }
        feature = feature.min(dot(rail, rail).sqrt() * (1. - t));
        fractions.insert(a, t);
        positions.push(target);
    }
    for i in 0..positions.len() {
        let d: [f64; 3] =
            std::array::from_fn(|k| positions[(i + 1) % positions.len()][k] - positions[i][k]);
        feature = feature.min(dot(d, d).sqrt());
        let original = sub(
            source.vertices[&ordered[i].1],
            source.vertices[&ordered[i].0],
        );
        if dot(original, d) <= 0. {
            return Err(unsupported(
                "internal edge offset collapses or reverses its parallel loop",
            ));
        }
    }
    if !feature.is_finite()
        || feature <= 0.
        || operand_magnitudes.iter().any(|&v| v > feature * 1e8)
    {
        return Err(unsupported(
            "internal edge offset exceeds final feature-relative operand conditioning bound",
        ));
    }
    let mut mesh = source.clone();
    let mut ring = BTreeMap::new();
    for (i, &(a, _, _)) in ordered.iter().enumerate() {
        let point = boundary_extrude::represented(positions[i], feature)?;
        ring.insert(a, add_vertex(&mut mesh, point)?);
    }
    // All geometric promises are audited at the smallest final feature, before publication.
    for (i, &(a, b, owner)) in ordered.iter().enumerate() {
        if source.faces[&owner]
            .vertices
            .iter()
            .any(|v| dot(sub(source.vertices[v], origin), n).abs() > feature * 2e-6)
        {
            return Err(unsupported(
                "internal edge offset collar must be coplanar at final feature precision",
            ));
        }
        for (j, root) in [(i, a), ((i + 1) % ordered.len(), b)] {
            let precise: [f64; 3] =
                std::array::from_fn(|k| positions[j][k] - f64::from(source.vertices[&root][k]));
            let represented = sub(mesh.vertices[&ring[&root]], source.vertices[&root]);
            for delta in [precise, represented] {
                if (dot(delta, inward[i]) - f64::from(distance)).abs() > feature * 2e-6
                    || dot(delta, n).abs() > feature * 2e-6
                {
                    return Err(unsupported(
                        "internal edge offset exceeds final feature-relative physical distance residual",
                    ));
                }
                let rail = sub(source.vertices[&outer[&root]], source.vertices[&root]);
                let error: [f64; 3] =
                    std::array::from_fn(|k| delta[k] - rail[k] * fractions[&root]);
                if dot(error, error).sqrt() > feature * 2e-6 {
                    return Err(unsupported(
                        "internal edge offset exceeds final feature-relative collar rail residual",
                    ));
                }
            }
        }
    }
    let mut strips = vec![];
    let mut modified = vec![];
    let mut provenance = BTreeMap::new();
    for &(a, b, owner) in &ordered {
        let f = &source.faces[&owner];
        let i = f.vertices.iter().position(|&v| v == a).unwrap();
        let [ia, ib, ic, id] = [i, (i + 1) % 4, (i + 2) % 4, (i + 3) % 4];
        let ta = fractions[&a];
        let tb = fractions[&b];
        mesh.faces.remove(&owner);
        mesh.game_attributes.uv1.remove(&owner);
        mesh.game_attributes.colors.remove(&owner);
        let strip = face(
            source,
            &mut mesh,
            owner,
            vec![a, b, ring[&b], ring[&a]],
            &[(ia, ia, 0.), (ib, ib, 0.), (ib, ic, tb), (ia, id, ta)],
        )?;
        let remainder = face(
            source,
            &mut mesh,
            owner,
            vec![ring[&a], ring[&b], outer[&b], outer[&a]],
            &[(ia, id, ta), (ib, ic, tb), (ic, ic, 0.), (id, id, 0.)],
        )?;
        for child in [strip, remainder] {
            for triangle in face_triangles(&mesh, &mesh.faces[&child])? {
                let p = triangle.map(|i| mesh.vertices[&mesh.faces[&child].vertices[i]]);
                if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), n) <= 0. {
                    return Err(unsupported(
                        "internal edge offset inverts or collapses collar faces",
                    ));
                }
            }
            provenance.insert(child, vec![owner]);
        }
        strips.push(strip);
        modified.push(remainder);
    }
    rebuild_edges(&mut mesh)?;
    let mut policies = BTreeMap::new();
    for (&a, &b) in &outer {
        let edge = source
            .edges
            .values()
            .find(|e| key(e.vertices) == key([a, b]))
            .unwrap();
        policies.insert(key([a, ring[&a]]), (edge.seam, edge.crease));
        policies.insert(key([ring[&a], b]), (edge.seam, edge.crease));
    }
    for edge in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(edge.vertices)) {
            edge.seam = seam;
            edge.crease = crease;
        }
    }
    let mut result = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("strip".into(), strips), ("modified".into(), modified)]),
        provenance,
    )?;
    boundary_extrude::install_edge_role(&mut result, "root", &selected);
    let pairs = ordered
        .iter()
        .map(|&(a, b, _)| key([ring[&a], ring[&b]]))
        .collect();
    boundary_extrude::install_edge_role(&mut result, "loop", &pairs);
    result
        .vertex_roles
        .insert("loop".into(), ring.values().copied().collect());
    Ok(result)
}
