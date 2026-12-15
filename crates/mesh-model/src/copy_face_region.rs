//! Literal attributed copies of one connected open source patch. No component
//! completion, projection, welding or replacement of the original surface.
use super::*;
type Point = [f64; 3];
fn triangles(mesh: &PolyMesh) -> usize {
    mesh.faces.values().fold(0usize, |n, f| {
        n.saturating_add(
            f.vertices
                .len()
                .saturating_add(2 * f.hole_starts.len())
                .saturating_sub(2),
        )
    })
}
fn norm(p: Point) -> f64 {
    p[0].hypot(p[1]).hypot(p[2])
}
fn minus(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn patch(
    source: &PolyMesh,
    selected: &BTreeSet<FaceId>,
) -> Result<(PolyMesh, BTreeSet<[VertexId; 2]>), ModelError> {
    let mut mesh = source.clone();
    mesh.faces.retain(|f, _| selected.contains(f));
    mesh.game_attributes.uv1.retain(|f, _| selected.contains(f));
    mesh.game_attributes
        .colors
        .retain(|f, _| selected.contains(f));
    let used = mesh
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    mesh.vertices.retain(|v, _| used.contains(v));
    let mut owners = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&id, f) in &mesh.faces {
        for (a, b) in f.boundary_corner_pairs()? {
            owners
                .entry(key([f.vertices[a], f.vertices[b]]))
                .or_default()
                .push(id);
        }
    }
    mesh.edges
        .retain(|_, e| owners.contains_key(&key(e.vertices)));
    merge_vertices::manifold(&mesh)
        .map_err(|e| unsupported(format!("copy_face_region selected manifold: {e}")))?;
    let mut adjacency = BTreeMap::<FaceId, Vec<FaceId>>::new();
    let mut boundary = BTreeSet::new();
    for (&pair, fs) in &owners {
        match fs.as_slice() {
            [_] => {
                boundary.insert(pair);
            }
            [a, b] => {
                adjacency.entry(*a).or_default().push(*b);
                adjacency.entry(*b).or_default().push(*a);
            }
            _ => {
                return Err(unsupported(
                    "copy_face_region requires manifold selected edges",
                ));
            }
        }
    }
    if boundary.is_empty() {
        return Err(unsupported(
            "copy_face_region requires an open patch with boundary cycles",
        ));
    }
    let mut reached = BTreeSet::new();
    let mut pending = vec![*selected.first().unwrap()];
    while let Some(f) = pending.pop() {
        if reached.insert(f) {
            pending.extend(adjacency.get(&f).into_iter().flatten());
        }
    }
    if reached != *selected {
        return Err(unsupported(
            "copy_face_region requires one edge-connected patch",
        ));
    }
    // Manifold fans prove degree two at every boundary vertex. Walk every
    // component explicitly; no flattening that could join distinct apertures.
    let mut graph = BTreeMap::<VertexId, Vec<VertexId>>::new();
    for &[a, b] in &boundary {
        graph.entry(a).or_default().push(b);
        graph.entry(b).or_default().push(a);
    }
    if graph.values().any(|v| v.len() != 2) {
        return Err(unsupported("copy_face_region boundary branches"));
    }
    let mut unseen = graph.keys().copied().collect::<BTreeSet<_>>();
    while let Some(&start) = unseen.first() {
        let (mut previous, mut current) = (start, graph[&start][0]);
        let mut count = 1;
        unseen.remove(&start);
        while current != start {
            if !unseen.remove(&current) {
                return Err(unsupported("copy_face_region boundary is pinched"));
            }
            count += 1;
            let next = *graph[&current].iter().find(|&&v| v != previous).unwrap();
            previous = current;
            current = next;
        }
        if count < 3 {
            return Err(unsupported(
                "copy_face_region boundary cycle has fewer than three vertices",
            ));
        }
    }
    Ok((mesh, boundary))
}
fn features(
    mesh: &PolyMesh,
    selected: &BTreeSet<FaceId>,
) -> Result<BTreeMap<VertexId, f64>, ModelError> {
    let mut result = BTreeMap::<VertexId, f64>::new();
    for id in selected {
        let f = &mesh.faces[id];
        for t in face_triangles(mesh, f)? {
            let ids = t.map(|k| f.vertices[k]);
            let p = ids.map(|v| mesh.vertices[&v].map(f64::from));
            let edges = [
                norm(minus(p[1], p[0])),
                norm(minus(p[2], p[1])),
                norm(minus(p[0], p[2])),
            ];
            let longest = edges.iter().copied().fold(0., f64::max);
            let altitude = norm(cross(minus(p[1], p[0]), minus(p[2], p[0]))) / longest;
            let feature = edges.into_iter().fold(altitude, f64::min);
            if !feature.is_finite() || feature <= 0. {
                return Err(unsupported(
                    "copy_face_region has collapsed local triangle feature",
                ));
            }
            for v in ids {
                result
                    .entry(v)
                    .and_modify(|n| *n = n.min(feature))
                    .or_insert(feature);
            }
        }
    }
    Ok(result)
}
// Error-free TwoSum is valid here: both finite inputs originated as f32,
// so neither the binary64 sum nor residual can overflow or underflow. The
// f64-position contact audit must see the exact authored translation, not a
// silently rounded surrogate. Unsupported exponent gaps reject explicitly.
fn translated(point: [f32; 3], offset: [f32; 3]) -> Result<Point, ModelError> {
    let mut target = point.map(f64::from);
    for k in 0..3 {
        if offset[k] == 0. {
            continue;
        }
        let a = f64::from(point[k]);
        let b = f64::from(offset[k]);
        let sum = a + b;
        let virtual_b = sum - a;
        let residual = (a - (sum - virtual_b)) + (b - virtual_b);
        if residual != 0. {
            return Err(unsupported(
                "copy_face_region requires exactly representable binary64 translation sums",
            ));
        }
        target[k] = sum;
    }
    Ok(target)
}
pub(crate) fn build(
    source: &PolyMesh,
    ids: &[FaceId],
    offset: [f32; 3],
) -> Result<OperationPlan, ModelError> {
    if source.faces.len() > 4096
        || source.vertices.len() > 16384
        || source.edges.len() > 32768
        || triangles(source) > 8192
    {
        return Err(unsupported(
            "copy_face_region source exceeds 4096 faces, 16384 vertices, 32768 edges or 8192 physical triangles",
        ));
    }
    if !(1..=1024).contains(&ids.len()) {
        return Err(unsupported(
            "copy_face_region requires 1..1024 selected faces",
        ));
    }
    if offset.iter().any(|v| !v.is_finite()) || offset.iter().all(|v| *v == 0.) {
        return Err(invalid(
            "copy_face_region offset must be finite and nonzero",
        ));
    }
    validate(source)?;
    merge_vertices::manifold(source)
        .map_err(|e| unsupported(format!("copy_face_region source manifold: {e}")))?;
    let selected = select_faces(source, ids)?;
    if selected.iter().any(|f| source.faces[f].vertices.len() > 64) {
        return Err(unsupported(
            "copy_face_region selected faces require at most 64 total corners",
        ));
    }
    let (part, boundary) = patch(source, &selected)?;
    if triangles(&part) > 2048 {
        return Err(unsupported(
            "copy_face_region selected patch exceeds 2048 physical triangles",
        ));
    }
    let required = part
        .vertices
        .len()
        .saturating_add(part.faces.len())
        .saturating_add(part.edges.len());
    source
        .next_id
        .checked_add(required as u64)
        .ok_or_else(|| unsupported("copy_face_region ID capacity exhausted"))?;
    let feature = features(&part, &selected)?;
    let mut mesh = source.clone();
    let mut mapping = BTreeMap::new();
    let mut targets = BTreeMap::new();
    for (&v, &p) in &part.vertices {
        let expected = translated(p, offset)?;
        let actual = std::array::from_fn(|k| {
            if offset[k] == 0. {
                p[k]
            } else {
                expected[k] as f32
            }
        });
        let motion = offset
            .iter()
            .filter(|&&v| v != 0.)
            .map(|v| f64::from(*v).abs())
            .fold(f64::INFINITY, f64::min);
        let dimension = feature[&v].min(motion);
        if expected
            .into_iter()
            .chain(p.map(f64::from))
            .any(|x| !x.is_finite() || x.abs() > dimension * 1e8)
            || (0..3).any(|k| {
                !actual[k].is_finite()
                    || (offset[k] != 0.
                        && ((f64::from(actual[k]) - expected[k]).abs()
                            > feature[&v].min(f64::from(offset[k]).abs()) * 2e-6
                            || actual[k] == p[k]))
            })
        {
            return Err(unsupported(
                "copy_face_region translation loses a displacement component or exceeds local f32 precision/range bounds",
            ));
        }
        let next = add_vertex(&mut mesh, actual)?;
        mapping.insert(v, next);
        targets.insert(next, expected);
    }
    let mut copies = Vec::new();
    let mut parents = BTreeMap::new();
    for (&id, f) in &part.faces {
        let mut f = f.clone();
        f.vertices = f.vertices.iter().map(|v| mapping[v]).collect();
        let next = FaceId(alloc(&mut mesh)?);
        mesh.faces.insert(next, f);
        if let Some(row) = source.game_attributes.uv1.get(&id) {
            mesh.game_attributes.uv1.insert(next, row.clone());
        }
        if let Some(row) = source.game_attributes.colors.get(&id) {
            mesh.game_attributes.colors.insert(next, row.clone());
        }
        copies.push(next);
        parents.insert(next, id);
    }
    let mut copied_edges = Vec::new();
    let mut rim_edges = Vec::new();
    for e in part.edges.values() {
        let mut e = e.clone();
        let rim = boundary.contains(&key(e.vertices));
        e.vertices = e.vertices.map(|v| mapping[&v]);
        let next = EdgeId(alloc(&mut mesh)?);
        mesh.edges.insert(next, e);
        copied_edges.push(next);
        if rim {
            rim_edges.push(next);
        }
    }
    if mesh.faces.len() > 8192
        || mesh.vertices.len() > 32768
        || mesh.edges.len() > 65536
        || triangles(&mesh) > 16384
    {
        return Err(unsupported(
            "copy_face_region result exceeds 8192 faces, 32768 vertices, 65536 edges or 16384 physical triangles",
        ));
    }
    validate(&mesh)?;
    let actual_features = features(&mesh, &copies.iter().copied().collect())?;
    for (&old, &new) in &mapping {
        for k in 0..3 {
            if offset[k] != 0.
                && (f64::from(mesh.vertices[&new][k]) - targets[&new][k]).abs()
                    > feature[&old]
                        .min(actual_features[&new])
                        .min(f64::from(offset[k]).abs())
                        * 2e-6
            {
                return Err(unsupported(
                    "copy_face_region represented feature exceeds translation precision bound",
                ));
            }
        }
    }
    for (&new, &old) in &parents {
        let a = &source.faces[&old];
        let b = &mesh.faces[&new];
        let original = face_triangles(source, a)?;
        let actual = face_triangles(&mesh, b)?;
        if original != actual {
            return Err(unsupported(
                "copy_face_region translation changes physical polygon triangulation",
            ));
        }
        for t in original {
            let p = t.map(|i| source.vertices[&a.vertices[i]].map(f64::from));
            let q = t.map(|i| mesh.vertices[&b.vertices[i]].map(f64::from));
            let intended = t.map(|i| targets[&b.vertices[i]]);
            let n = cross(minus(p[1], p[0]), minus(p[2], p[0]));
            for points in [q, intended] {
                let m = cross(minus(points[1], points[0]), minus(points[2], points[0]));
                if dot(n, m) <= 0.25 * norm(n) * norm(m) {
                    return Err(unsupported(
                        "copy_face_region translation collapses or reverses a physical triangle",
                    ));
                }
            }
        }
    }
    spatial::reject_intersections_with_positions(&mesh, &targets)?;
    let roles = BTreeMap::from([
        ("faces".into(), copies.clone()),
        ("copies".into(), copies.clone()),
        ("source".into(), selected.iter().copied().collect()),
        (
            "untouched".into(),
            source
                .faces
                .keys()
                .filter(|f| !selected.contains(f))
                .copied()
                .collect(),
        ),
    ]);
    let rim = boundary
        .iter()
        .flatten()
        .map(|v| mapping[v])
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut plan = game::explicit_plan(source, mesh, roles)?;
    plan.literal_positions = true;
    plan.vertex_roles
        .insert("copies".into(), mapping.values().copied().collect());
    plan.vertex_roles.insert("rim".into(), rim);
    plan.edge_roles.insert("copies".into(), copied_edges);
    plan.edge_roles.insert("rim".into(), rim_edges);
    for (new, old) in parents {
        plan.provenance.insert(new, vec![old]);
    }
    Ok(plan)
}
