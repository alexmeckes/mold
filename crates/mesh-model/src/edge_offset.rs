//! Mitered physical-distance offset of one closed planar boundary, with attached quads.
use super::*;

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    distance: f32,
    miter_limit: f32,
) -> Result<OperationPlan, ModelError> {
    if !distance.is_finite()
        || distance <= 0.
        || !miter_limit.is_finite()
        || !(1.0..=64.0).contains(&miter_limit)
    {
        return Err(invalid(
            "offset edge loop requires positive finite distance and explicit miter limit in [1,64]",
        ));
    }
    if !(3..=256).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid("offset edge loop requires 3..256 distinct edges"));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "offset edge loop source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let triangles = source.faces.values().fold(0usize, |sum, f| {
        sum.saturating_add(
            f.vertices
                .len()
                .saturating_add(f.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    });
    if triangles > 16384 {
        return Err(unsupported(
            "offset edge loop source exceeds 16384 triangles",
        ));
    }
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("offset edge loop requires live edges"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    for (&id, face) in &source.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            let [a, b] = [face.vertices[i], face.vertices[j]];
            if selected.contains(&key([a, b])) {
                incidence.entry(key([a, b])).or_default().push((id, a, b));
            }
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for pair in &selected {
        let incident = incidence
            .get(pair)
            .ok_or_else(|| invalid("offset edge loop edge has no incident face"))?;
        if incident.len() != 1 {
            return Err(unsupported(
                "offset edge loop requires boundary edges with one incident face",
            ));
        }
        let (owner, a, b) = incident[0];
        if next.insert(a, b).is_some() || previous.insert(b, a).is_some() {
            return Err(unsupported(
                "offset edge loop branches or has mixed winding",
            ));
        }
        owners.insert(*pair, owner);
    }
    if next.keys().any(|v| !previous.contains_key(v)) {
        return Err(unsupported("offset edge loop requires a closed loop"));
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
            "offset edge loop requires one simple connected loop",
        ));
    }
    // Bound selected incident polygons before the expensive geometry audit.
    if ordered.iter().any(|&(_, _, owner)| {
        let f = &source.faces[&owner];
        !f.hole_starts.is_empty() || !(3..=64).contains(&f.vertices.len())
    }) {
        return Err(unsupported(
            "offset edge loop incident faces require 3..64 corners and no holes",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let first = &source.faces[&ordered[0].2];
    let tri = face_triangles(source, first)?[0];
    let p = tri.map(|i| source.vertices[&first.vertices[i]]);
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let n = n.map(|v| v / dot(n, n).sqrt());
    let origin = source.vertices[&start];
    let mut right = vec![];
    let mut scale = ordered
        .iter()
        .map(|&(a, b, _)| {
            let d = sub(source.vertices[&b], source.vertices[&a]);
            dot(d, d).sqrt()
        })
        .fold(f64::from(distance), f64::min);
    for &(a, b, owner) in &ordered {
        let face = &source.faces[&owner];
        if !face.hole_starts.is_empty() || face.vertices.len() > 64 {
            return Err(unsupported(
                "offset edge loop incident faces require at most 64 corners and no holes",
            ));
        }
        if face
            .vertices
            .iter()
            .any(|v| dot(sub(source.vertices[v], origin), n).abs() > scale * 2e-6)
        {
            return Err(unsupported(
                "offset edge loop and incident faces must be coplanar",
            ));
        }
        for t in face_triangles(source, face)? {
            let q = t.map(|i| source.vertices[&face.vertices[i]]);
            if dot(cross(sub(q[1], q[0]), sub(q[2], q[0])), n) <= 0. {
                return Err(unsupported(
                    "offset edge loop incident faces require consistent normals",
                ));
            }
        }
        let tangent = sub(source.vertices[&b], source.vertices[&a]);
        let length = dot(tangent, tangent).sqrt();
        let outward = cross(tangent.map(|v| v / length), n);
        let outward_length = dot(outward, outward).sqrt();
        if outward_length <= 1e-8 {
            return Err(unsupported(
                "offset edge loop tangent is unresolved in the common plane",
            ));
        }
        right.push(outward.map(|v| v / outward_length));
    }
    let mut positions = vec![];
    let mut operand_scales = vec![];
    for i in 0..ordered.len() {
        let a = right[(i + right.len() - 1) % right.len()];
        let b = right[i];
        let denominator = 1. + dot(a, b);
        if denominator <= 1e-12 {
            return Err(unsupported(
                "offset edge loop has an unstable reversing miter",
            ));
        }
        let miter = std::array::from_fn::<_, 3, _>(|k| (a[k] + b[k]) / denominator);
        let ratio = dot(miter, miter).sqrt();
        if !ratio.is_finite() || ratio > f64::from(miter_limit) * (1. + 1e-12) {
            return Err(unsupported("offset edge loop exceeds explicit miter limit"));
        }
        let old = source.vertices[&ordered[i].0].map(f64::from);
        let offset = miter.map(|v| v * f64::from(distance));
        // Audit operands before cancellation and f32 conversion.
        if old.into_iter().any(|v| v.abs() > scale * 1e8)
            || offset.into_iter().any(|v| v.abs() > scale * 1e8)
        {
            return Err(unsupported(
                "offset edge loop operands exceed dimension-relative conditioning bound",
            ));
        }
        operand_scales.push(
            old.into_iter()
                .chain(offset)
                .map(f64::abs)
                .fold(0., f64::max),
        );
        positions.push(std::array::from_fn::<_, 3, _>(|k| old[k] + offset[k]));
    }
    // Audit the new minimum edge dimension too, before representing any vertex.
    for i in 0..positions.len() {
        let d = std::array::from_fn::<_, 3, _>(|k| {
            positions[(i + 1) % positions.len()][k] - positions[i][k]
        });
        scale = scale.min(dot(d, d).sqrt());
    }
    if !scale.is_finite() || scale <= 0. {
        return Err(unsupported("offset edge loop collapses its frontier"));
    }
    if operand_scales.iter().any(|&v| v > scale * 1e8) {
        return Err(unsupported(
            "offset edge loop operands exceed final frontier dimension-relative conditioning bound",
        ));
    }
    for (i, &(a, b, owner)) in ordered.iter().enumerate() {
        if source.faces[&owner]
            .vertices
            .iter()
            .any(|v| dot(sub(source.vertices[v], origin), n).abs() > scale * 2e-6)
        {
            return Err(unsupported(
                "offset edge loop common plane exceeds final frontier feature-relative residual",
            ));
        }
        for (index, old) in [(i, a), ((i + 1) % ordered.len(), b)] {
            let delta = std::array::from_fn::<_, 3, _>(|k| {
                positions[index][k] - f64::from(source.vertices[&old][k])
            });
            if (dot(delta, right[i]) - f64::from(distance)).abs() > scale * 2e-6
                || dot(delta, n).abs() > scale * 2e-6
            {
                return Err(unsupported(
                    "offset edge loop miter exceeds final feature-relative physical offset residual",
                ));
            }
        }
    }
    let mut mesh = source.clone();
    let mut ring = BTreeMap::new();
    for (i, &(a, _, _)) in ordered.iter().enumerate() {
        ring.insert(
            a,
            add_vertex(
                &mut mesh,
                boundary_extrude::represented(positions[i], scale)?,
            )?,
        );
    }
    for (i, &(a, b, _)) in ordered.iter().enumerate() {
        for old in [a, b] {
            let delta = sub(mesh.vertices[&ring[&old]], source.vertices[&old]);
            if (dot(delta, right[i]) - f64::from(distance)).abs() > scale * 2e-6
                || dot(delta, n).abs() > scale * 2e-6
            {
                return Err(unsupported(
                    "offset edge loop represented miter exceeds final feature-relative physical offset residual",
                ));
            }
        }
    }
    let mut sides = vec![];
    let mut provenance = BTreeMap::new();
    for &(a, b, owner) in &ordered {
        let id =
            boundary_extrude::side(source, &mut mesh, owner, [b, a], [b, a, ring[&a], ring[&b]])?;
        // Reject overrun strips, even if a stored diagonal triangulates them.
        for t in face_triangles(&mesh, &mesh.faces[&id])? {
            let q = t.map(|i| mesh.vertices[&mesh.faces[&id].vertices[i]]);
            if dot(cross(sub(q[1], q[0]), sub(q[2], q[0])), n) <= 0. {
                return Err(unsupported(
                    "offset edge loop inverts or collapses a strip face",
                ));
            }
        }
        sides.push(id);
        provenance.insert(id, vec![owner]);
    }
    boundary_extrude::mark_side_seams(&mut mesh, &sides)?;
    for (&id, edge) in &source.edges {
        mesh.edges.insert(id, edge.clone());
    }
    let inherited = source
        .edges
        .values()
        .filter_map(|e| {
            Some((
                key([*ring.get(&e.vertices[0])?, *ring.get(&e.vertices[1])?]),
                e.crease,
            ))
        })
        .collect::<BTreeMap<_, _>>();
    for edge in mesh.edges.values_mut() {
        if let Some(&crease) = inherited.get(&key(edge.vertices)) {
            edge.crease = crease;
        }
    }
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("sides".into(), sides.clone()),
            ("side_faces".into(), sides),
        ]),
        provenance,
    )?;
    let frontier = ordered
        .iter()
        .map(|&(a, b, _)| key([ring[&a], ring[&b]]))
        .collect();
    boundary_extrude::install_edge_role(&mut plan, "frontier", &frontier);
    boundary_extrude::install_edge_role(&mut plan, "root", &selected);
    plan.vertex_roles
        .insert("frontier".into(), ring.values().copied().collect());
    Ok(plan)
}
