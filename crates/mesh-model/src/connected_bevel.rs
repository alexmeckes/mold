//! Local uniform chamfers on connected, trivalent planar neighborhoods.
use super::*;
type Stencil = BTreeMap<VertexId, f64>;
fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] + b[k])
}
fn delta(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn sample<const N: usize>(
    f: &PolyFace,
    values: &[[f32; N]],
    stencil: &Stencil,
) -> Result<[f32; N], ModelError> {
    let mut out = [0f64; N];
    for (v, w) in stencil {
        if let Some(i) = f.vertices.iter().position(|x| x == v) {
            for k in 0..N {
                out[k] += values[i][k] as f64 * w;
            }
        } else if w.abs() > 1e-8 {
            return Err(unsupported(
                "connected bevel attribute stencil leaves its source face",
            ));
        }
    }
    let out = out.map(|x| x as f32);
    if out.iter().any(|x| !x.is_finite()) {
        return Err(unsupported(
            "connected bevel attribute interpolation is nonfinite",
        ));
    }
    Ok(out)
}
fn point(mesh: &mut PolyMesh, p: [f64; 3], width: f64) -> Result<VertexId, ModelError> {
    let q = p.map(|x| x as f32);
    if (0..3).any(|k| !q[k].is_finite() || (q[k] as f64 - p[k]).abs() > width * 1e-5) {
        return Err(unsupported(
            "connected bevel exceeds width-relative f32 error 1e-5",
        ));
    }
    add_vertex(mesh, q)
}
fn generated(
    mesh: &mut PolyMesh,
    source: &PolyMesh,
    vertices: Vec<VertexId>,
    parents: Vec<FaceId>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<FaceId, ModelError> {
    let parent = *parents.iter().min().unwrap();
    let a = mesh.vertices[&vertices[0]];
    let b = mesh.vertices[&vertices[1]];
    let axis = sub(b, a);
    let length = dot(axis, axis).sqrt();
    let u = axis.map(|x| x / length);
    let c = mesh.vertices[&vertices[2]];
    let n = cross(axis, sub(c, a));
    let nl = dot(n, n).sqrt();
    if nl <= 0. {
        return Err(unsupported("connected bevel collapsed patch"));
    }
    let v = cross(n.map(|x| x / nl), u);
    let uv = vertices
        .iter()
        .map(|id| {
            let d = sub(mesh.vertices[id], a);
            [dot(d, u) as f32, dot(d, v) as f32]
        })
        .collect::<Vec<_>>();
    let id = add_face(
        mesh,
        vertices.clone(),
        uv.clone(),
        source.faces[&parent].material,
    )?;
    mesh.faces.get_mut(&id).unwrap().shading = source.faces[&parent].shading;
    for channel in [0, 1] {
        let present = parents
            .iter()
            .filter(|p| {
                if channel == 0 {
                    source.game_attributes.uv1.contains_key(p)
                } else {
                    source.game_attributes.colors.contains_key(p)
                }
            })
            .count();
        if present != 0 && present != parents.len() {
            return Err(unsupported(
                "connected bevel generated patches require all-or-none optional channels on incident charts",
            ));
        }
        if present > 0 {
            if channel == 0 {
                mesh.game_attributes.uv1.insert(id, uv.clone());
            } else {
                // Explicit generated chart color: lower-ID parent's original
                // corner mean, with no extrapolation or cross-chart averaging.
                let values = &source.game_attributes.colors[&parent];
                let color = std::array::from_fn(|k| {
                    (values.iter().map(|c| c[k] as f64).sum::<f64>() / values.len() as f64) as f32
                });
                mesh.game_attributes
                    .colors
                    .insert(id, vec![color; vertices.len()]);
            }
        }
    }
    provenance.insert(id, parents);
    Ok(id)
}
pub(crate) fn build(
    source: &PolyMesh,
    ids: &[EdgeId],
    width: f32,
) -> Result<OperationPlan, ModelError> {
    if ids.is_empty()
        || ids.len() > 64
        || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
        || !width.is_finite()
        || width <= 0.
    {
        return Err(invalid(
            "connected bevel requires 1..64 unique connected edges and positive finite width",
        ));
    }
    if source.vertices.len() > 8192 || source.faces.len() > 8192 {
        return Err(unsupported(
            "connected bevel source budget is 8192 vertices/faces",
        ));
    }
    let mut ordered = ids.to_vec();
    ordered.sort();
    let ids = ordered.as_slice();
    let width = width as f64;
    let mut degree = BTreeMap::<VertexId, usize>::new();
    let mut selected = BTreeSet::new();
    let mut selected_edge_id =
        std::collections::HashMap::<[VertexId; 2], EdgeId>::with_capacity(ids.len());
    for &id in ids {
        let e = source
            .edges
            .get(&id)
            .ok_or_else(|| invalid("unknown connected bevel edge"))?;
        let pair = key(e.vertices);
        selected.insert(pair);
        selected_edge_id.insert(pair, id);
        for v in e.vertices {
            *degree.entry(v).or_default() += 1;
        }
    }
    let mut reached = BTreeSet::from([*degree.keys().next().unwrap()]);
    loop {
        let old = reached.len();
        for pair in &selected {
            if pair.iter().any(|v| reached.contains(v)) {
                reached.extend(pair);
            }
        }
        if old == reached.len() {
            break;
        }
    }
    if reached.len() != degree.len() {
        return Err(unsupported("connected bevel selection must be connected"));
    }
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    let mut vertex_faces = std::collections::HashMap::<VertexId, Vec<FaceId>>::new();
    for (&id, f) in &source.faces {
        for &v in &f.vertices {
            if degree.contains_key(&v) {
                vertex_faces.entry(v).or_default().push(id);
            }
        }
        for (i, j) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    let mut vertex_edges = std::collections::HashMap::<VertexId, Vec<&PolyEdge>>::new();
    for e in source.edges.values() {
        for v in e.vertices {
            if degree.contains_key(&v) {
                vertex_edges.entry(v).or_default().push(e);
            }
        }
    }
    let mut stars = BTreeMap::new();
    for &v in degree.keys() {
        let faces = vertex_faces.remove(&v).unwrap_or_default();
        let edges = vertex_edges.get(&v).map_or(&[][..], Vec::as_slice);
        if faces.len() != 3
            || edges.len() != 3
            || edges
                .iter()
                .any(|e| incidence[&key(e.vertices)].len() != 2 || e.crease != 0.)
        {
            return Err(unsupported(
                "connected bevel requires closed trivalent endpoint neighborhoods without incident creases",
            ));
        }
        for id in &faces {
            let f = &source.faces[id];
            if !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "connected bevel touched faces must be simple planar polygons",
                ));
            }
            face_projection(source, f)?;
        }
        stars.insert(v, faces);
    }
    let mut mesh = source.clone();
    let mut q = BTreeMap::<(VertexId, FaceId), VertexId>::new();
    let mut precise = BTreeMap::new();
    let mut stencils = BTreeMap::<(FaceId, VertexId), Stencil>::new();
    let mut retained_points = BTreeMap::<[VertexId; 2], BTreeSet<VertexId>>::new();
    // Face offset intersections share equal points on retained source edges.
    // Different signed offsets remain distinct and receive a transition patch.
    for (&v, faces) in &stars {
        let mut edge_points = BTreeMap::<[VertexId; 2], (VertexId, [f64; 3])>::new();
        for &fid in faces {
            let f = &source.faces[&fid];
            let i = f.vertices.iter().position(|x| *x == v).unwrap();
            let n = f.vertices.len();
            let prev = f.vertices[(i + n - 1) % n];
            let next = f.vertices[(i + 1) % n];
            let sp = selected.contains(&key([prev, v]));
            let sn = selected.contains(&key([v, next]));
            if !sp && !sn {
                continue;
            }
            let corner = connected_bevel_junction::corner(source, f, i, width, sp, sn)?;
            let unselected = if sp && !sn {
                Some(key([v, next]))
            } else if sn && !sp {
                Some(key([prev, v]))
            } else {
                None
            };
            let id = if let Some(pair) = unselected {
                if let Some((id, p)) = edge_points.get(&pair) {
                    if (0..3).all(|k| (p[k] - corner.position[k]).abs() <= width * 1e-7) {
                        *id
                    } else {
                        point(&mut mesh, corner.position, width)?
                    }
                } else {
                    let id = point(&mut mesh, corner.position, width)?;
                    edge_points.insert(pair, (id, corner.position));
                    id
                }
            } else {
                point(&mut mesh, corner.position, width)?
            };
            if let Some(pair) = unselected {
                retained_points.entry(pair).or_default().insert(id);
            }
            precise.entry(id).or_insert(corner.position);
            q.insert((v, fid), id);
            stencils.insert(
                (fid, id),
                [prev, v, next].into_iter().zip(corner.weights).collect(),
            );
        }
    }
    let mut trim = BTreeMap::<(EdgeId, VertexId, FaceId), VertexId>::new();
    for &eid in ids {
        let e = &source.edges[&eid];
        let parents = &incidence[&key(e.vertices)];
        if parents.len() != 2 {
            return Err(unsupported("connected bevel requires interior edges"));
        }
        let [a, b] = e.vertices;
        let d = sub(source.vertices[&b], source.vertices[&a]);
        let length = dot(d, d).sqrt();
        if width * 4. >= length {
            return Err(unsupported(
                "connected bevel width must be less than one quarter selected edge length",
            ));
        }
        for (v, other) in [(a, b), (b, a)] {
            for &fid in parents {
                let old = q[&(v, fid)];
                let id = if degree[&v] >= 2 {
                    let d = sub(source.vertices[&other], source.vertices[&v])
                        .map(|x| x * width / length);
                    let p = add(precise[&old], d);
                    let id = point(&mut mesh, p, width)?;
                    let mut s = stencils[&(fid, old)].clone();
                    *s.entry(v).or_default() -= width / length;
                    *s.entry(other).or_default() += width / length;
                    stencils.insert((fid, id), s);
                    id
                } else {
                    old
                };
                trim.insert((eid, v, fid), id);
            }
        }
    }
    let mut modified = vec![];
    let mut terminations = BTreeSet::new();
    let mut provenance = BTreeMap::new();
    for (&fid, f) in &source.faces {
        if !f.vertices.iter().any(|v| degree.contains_key(v)) {
            continue;
        }
        let mut vertices = vec![];
        let mut uv = vec![];
        let mut uv1 = source.game_attributes.uv1.get(&fid).map(|_| vec![]);
        let mut colors = source.game_attributes.colors.get(&fid).map(|_| vec![]);
        for (i, &v) in f.vertices.iter().enumerate() {
            let n = f.vertices.len();
            let prev = f.vertices[(i + n - 1) % n];
            let next = f.vertices[(i + 1) % n];
            let mut points = vec![];
            if degree.contains_key(&v) {
                if let Some(&id) = q.get(&(v, fid)) {
                    if degree[&v] >= 2
                        && let Some(&eid) = selected_edge_id.get(&key([prev, v]))
                    {
                        points.push(trim[&(eid, v, fid)]);
                    }
                    points.push(id);
                    if degree[&v] >= 2
                        && let Some(&eid) = selected_edge_id.get(&key([v, next]))
                    {
                        points.push(trim[&(eid, v, fid)]);
                    }
                } else {
                    terminations.insert(fid);
                    for neighbor in [prev, next] {
                        let id = stars[&v]
                            .iter()
                            .filter_map(|id| q.get(&(v, *id)))
                            .copied()
                            .find(|id| {
                                let p = mesh.vertices[id];
                                let d = sub(source.vertices[&neighbor], source.vertices[&v]);
                                let t = dot(sub(p, source.vertices[&v]), d) / dot(d, d);
                                let residual = delta(
                                    p.map(f64::from),
                                    add(source.vertices[&v].map(f64::from), d.map(|x| x * t)),
                                );
                                dot(residual, residual).sqrt() < width * 1e-6
                            })
                            .ok_or_else(|| {
                                unsupported(
                                    "connected bevel termination does not lie on cap boundary",
                                )
                            })?;
                        let d = sub(source.vertices[&neighbor], source.vertices[&v]);
                        let t = dot(sub(mesh.vertices[&id], source.vertices[&v]), d) / dot(d, d);
                        stencils.insert((fid, id), BTreeMap::from([(v, 1. - t), (neighbor, t)]));
                        points.push(id);
                    }
                }
            } else {
                points.push(v);
                stencils.insert((fid, v), BTreeMap::from([(v, 1.)]));
            }
            vertices.extend(points);
        }
        // Opposite-sign miters can end at distinct positions on the same
        // retained source edge. Split the longer face edge at the other miter
        // point so the remote tail remains a single conforming shared edge.
        let face_edge_keys: std::collections::HashSet<[VertexId; 2]> = f
            .boundary_corner_pairs()?
            .into_iter()
            .map(|(i, j)| key([f.vertices[i], f.vertices[j]]))
            .collect();
        let mut conforming = Vec::new();
        for i in 0..vertices.len() {
            let a = vertices[i];
            let b = vertices[(i + 1) % vertices.len()];
            conforming.push(a);
            let pa = mesh.vertices[&a];
            let d = sub(mesh.vertices[&b], pa);
            let l2 = dot(d, d);
            let mut inserts = Vec::new();
            for (pair, candidates) in &retained_points {
                if !face_edge_keys.contains(pair) {
                    continue;
                }
                for &id in candidates {
                    if vertices.contains(&id) {
                        continue;
                    }
                    let p = mesh.vertices[&id];
                    let t = dot(sub(p, pa), d) / l2;
                    let residual =
                        delta(p.map(f64::from), add(pa.map(f64::from), d.map(|x| x * t)));
                    if t > 1e-7 && t < 1. - 1e-7 && dot(residual, residual) <= width * width * 1e-12
                    {
                        inserts.push((t, id));
                        let olda = source.vertices[&pair[0]];
                        let oldd = sub(source.vertices[&pair[1]], olda);
                        let oldt = dot(sub(p, olda), oldd) / dot(oldd, oldd);
                        stencils.insert(
                            (fid, id),
                            BTreeMap::from([(pair[0], 1. - oldt), (pair[1], oldt)]),
                        );
                    }
                }
            }
            inserts.sort_by(|a, b| a.0.total_cmp(&b.0));
            conforming.extend(inserts.into_iter().map(|(_, id)| id));
        }
        vertices = conforming;
        for &id in &vertices {
            let s = &stencils[&(fid, id)];
            uv.push(sample(f, &f.corner_uvs, s)?);
            if let Some(out) = uv1.as_mut() {
                out.push(sample(f, &source.game_attributes.uv1[&fid], s)?);
            }
            if let Some(out) = colors.as_mut() {
                out.push(sample(f, &source.game_attributes.colors[&fid], s)?);
            }
        }
        let mut new = f.clone();
        new.vertices = vertices;
        new.corner_uvs = uv;
        new.quad_diagonal = None;
        mesh.faces.insert(fid, new);
        if let Some(values) = uv1 {
            mesh.game_attributes.uv1.insert(fid, values);
        }
        if let Some(values) = colors {
            mesh.game_attributes.colors.insert(fid, values);
        }
        modified.push(fid);
        provenance.insert(fid, vec![fid]);
    }
    let mut bevel = vec![];
    let mut junction = vec![];
    for &eid in ids {
        let e = &source.edges[&eid];
        let parents = &incidence[&key(e.vertices)];
        let f = &source.faces[&parents[0]];
        let (i, j) = f
            .boundary_corner_pairs()?
            .into_iter()
            .find(|(i, j)| key([f.vertices[*i], f.vertices[*j]]) == key(e.vertices))
            .unwrap();
        let (a, b) = (f.vertices[i], f.vertices[j]);
        let (f1, f2) = (parents[0], parents[1]);
        let ta = [trim[&(eid, a, f1)], trim[&(eid, a, f2)]];
        let tb = [trim[&(eid, b, f1)], trim[&(eid, b, f2)]];
        let axis = sub(source.vertices[&b], source.vertices[&a]);
        let length2 = dot(axis, axis);
        for side in 0..2 {
            let span = sub(mesh.vertices[&tb[side]], mesh.vertices[&ta[side]]);
            if dot(span, axis) <= length2 * 1e-6 {
                return Err(unsupported(
                    "connected bevel junction cutbacks consume the selected strip",
                ));
            }
        }
        bevel.push(generated(
            &mut mesh,
            source,
            vec![ta[0], ta[1], tb[1], tb[0]],
            parents.clone(),
            &mut provenance,
        )?);
        for (v, t, start) in [(a, ta, true), (b, tb, false)] {
            if degree[&v] < 2 {
                continue;
            }
            let qa = q[&(v, f1)];
            let qb = q[&(v, f2)];
            let points = if start {
                vec![qa, qb, t[1], t[0]]
            } else {
                vec![t[0], t[1], qb, qa]
            };
            junction.push(generated(
                &mut mesh,
                source,
                points,
                parents.clone(),
                &mut provenance,
            )?);
        }
    }
    for (&v, &count) in &degree {
        if count < 2 {
            continue;
        }
        let points = stars[&v]
            .iter()
            .map(|fid| q[&(v, *fid)])
            .collect::<BTreeSet<_>>();
        if points.len() == 2 {
            continue;
        }
        let mut boundary = BTreeMap::<[VertexId; 2], Vec<(VertexId, VertexId)>>::new();
        for face_id in modified.iter().chain(&bevel).chain(&junction) {
            let face = &mesh.faces[face_id];
            for (i, j) in face.boundary_corner_pairs()? {
                let a = face.vertices[i];
                let b = face.vertices[j];
                if points.contains(&a) && points.contains(&b) {
                    boundary.entry(key([a, b])).or_default().push((a, b));
                }
            }
        }
        let mut edges = BTreeMap::new();
        for users in boundary.values() {
            if users.len() == 1 {
                let (a, b) = users[0];
                if edges.insert(b, a).is_some() {
                    return Err(unsupported("connected bevel junction boundary branches"));
                }
            }
        }
        let start = *edges
            .keys()
            .next()
            .ok_or_else(|| unsupported("connected bevel junction has no exposed boundary"))?;
        let mut ring = vec![start];
        let mut cur = edges.remove(&start).unwrap();
        while cur != start {
            ring.push(cur);
            cur = edges
                .remove(&cur)
                .ok_or_else(|| unsupported("connected bevel junction boundary is open"))?;
            if ring.len() > 3 {
                return Err(unsupported("connected bevel junction is not triangular"));
            }
        }
        if ring.len() != 3 || !edges.is_empty() {
            return Err(unsupported("connected bevel junction is not one triangle"));
        }
        junction.push(generated(
            &mut mesh,
            source,
            ring,
            stars[&v].clone(),
            &mut provenance,
        )?);
    }
    prune(&mut mesh);
    rebuild_edges(&mut mesh)?;
    let generated_faces = bevel
        .iter()
        .chain(&junction)
        .copied()
        .collect::<BTreeSet<_>>();
    // Mark every generated chart boundary explicitly; untouched edge IDs and
    // flags survive rebuild_edges. Incident source creases were rejected.
    let chart_edges = generated_faces
        .iter()
        .flat_map(|id| {
            let f = &mesh.faces[id];
            f.boundary_corner_pairs()
                .unwrap()
                .into_iter()
                .map(|(i, j)| key([f.vertices[i], f.vertices[j]]))
                .collect::<Vec<_>>()
        })
        .collect::<BTreeSet<_>>();
    for e in mesh.edges.values_mut() {
        for old in source
            .edges
            .values()
            .filter(|old| old.seam && old.vertices.iter().any(|v| degree.contains_key(v)))
        {
            let pair = key(old.vertices);
            if !e.vertices.iter().all(|v| {
                old.vertices.contains(v)
                    || retained_points
                        .get(&pair)
                        .is_some_and(|ids| ids.contains(v))
            }) {
                continue;
            }
            let a = source.vertices[&old.vertices[0]];
            let d = sub(source.vertices[&old.vertices[1]], a);
            let l2 = dot(d, d);
            if e.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                let t = dot(sub(p, a), d) / l2;
                let residual = delta(p.map(f64::from), add(a.map(f64::from), d.map(|x| x * t)));
                (-1e-7..=1. + 1e-7).contains(&t) && dot(residual, residual) <= width * width * 1e-12
            }) {
                e.seam = true;
            }
        }
        if chart_edges.contains(&key(e.vertices)) {
            e.seam = true;
        }
    }
    let mut faces = modified.clone();
    faces.extend(&bevel);
    faces.extend(&junction);
    detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), faces),
            ("modified_faces".into(), modified),
            ("bevel_faces".into(), bevel),
            ("junction_faces".into(), junction),
            (
                "termination_faces".into(),
                terminations.into_iter().collect(),
            ),
        ]),
        provenance,
    )
}
