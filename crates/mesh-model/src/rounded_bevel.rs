//! Circular cylindrical strips with sampled radial junction surfaces.
//! Compatible convex three-edge corners are spherical; generalized radial
//! transitions intentionally do not claim rolling-ball or tangent continuity.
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
                "rounded bevel attribute stencil leaves its source face",
            ));
        }
    }
    let out = out.map(|x| x as f32);
    if out.iter().any(|x| !x.is_finite()) {
        return Err(unsupported(
            "rounded bevel attribute interpolation is nonfinite",
        ));
    }
    Ok(out)
}
fn point(mesh: &mut PolyMesh, p: [f64; 3], width: f64) -> Result<VertexId, ModelError> {
    let q = p.map(|x| x as f32);
    if (0..3).any(|k| !q[k].is_finite() || (q[k] as f64 - p[k]).abs() > width * 1e-5) {
        return Err(unsupported(
            "rounded bevel exceeds width-relative f32 error 1e-5",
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
        return Err(unsupported("rounded bevel collapsed patch"));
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
                "rounded bevel generated patches require all-or-none optional channels on incident charts",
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
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    if !(2..=16).contains(&segments) {
        return Err(invalid("rounded bevel segments must be in 2..16"));
    }
    if ids.is_empty()
        || ids.len() > 64
        || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
        || !width.is_finite()
        || width <= 0.
    {
        return Err(invalid(
            "rounded bevel requires 1..64 unique connected edges and positive finite width",
        ));
    }
    if source.vertices.len() > 8192 || source.faces.len() > 8192 {
        return Err(unsupported(
            "rounded bevel source budget is 8192 vertices/faces",
        ));
    }
    let mut ordered = ids.to_vec();
    ordered.sort();
    let ids = ordered.as_slice();
    let width = width as f64;
    let mut degree = BTreeMap::<VertexId, usize>::new();
    let mut selected = BTreeSet::new();
    for id in ids {
        let e = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("unknown rounded bevel edge"))?;
        selected.insert(key(e.vertices));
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
        return Err(unsupported("rounded bevel selection must be connected"));
    }
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    let mut stars = BTreeMap::new();
    for &v in degree.keys() {
        let faces = source
            .faces
            .iter()
            .filter_map(|(&id, f)| f.vertices.contains(&v).then_some(id))
            .collect::<Vec<_>>();
        let edges = source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .collect::<Vec<_>>();
        if faces.len() != 3
            || edges.len() != 3
            || edges
                .iter()
                .any(|e| incidence[&key(e.vertices)].len() != 2 || e.crease != 0.)
        {
            return Err(unsupported(
                "rounded bevel requires closed trivalent endpoint neighborhoods without incident creases",
            ));
        }
        for id in &faces {
            let f = &source.faces[id];
            if !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "rounded bevel touched faces must be simple planar polygons",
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
            let position = if let Some(pair) = unselected {
                represented_edge_point(source, pair, corner.position, width)?
            } else {
                corner.position
            };
            let id = if let Some(pair) = unselected {
                if let Some((id, p)) = edge_points.get(&pair) {
                    if (0..3).all(|k| (p[k] - position[k]).abs() <= width * 1e-7) {
                        *id
                    } else {
                        point(&mut mesh, position, width)?
                    }
                } else {
                    let id = point(&mut mesh, position, width)?;
                    edge_points.insert(pair, (id, position));
                    id
                }
            } else {
                point(&mut mesh, position, width)?
            };
            if let Some(pair) = unselected {
                retained_points.entry(pair).or_default().insert(id);
            }
            precise.entry(id).or_insert(position);
            q.insert((v, fid), id);
            stencils.insert(
                (fid, id),
                if unselected.is_some() {
                    affine_stencil(source, f, i, position)?
                } else {
                    [prev, v, next].into_iter().zip(corner.weights).collect()
                },
            );
        }
    }
    let mut trim = BTreeMap::<(EdgeId, VertexId, FaceId), VertexId>::new();
    for &eid in ids {
        let e = &source.edges[&eid];
        let parents = &incidence[&key(e.vertices)];
        if parents.len() != 2 {
            return Err(unsupported("rounded bevel requires interior edges"));
        }
        let [a, b] = e.vertices;
        let d = sub(source.vertices[&b], source.vertices[&a]);
        let length = dot(d, d).sqrt();
        if width * 4. >= length {
            return Err(unsupported(
                "rounded bevel width must be less than one quarter selected edge length",
            ));
        }
        for (v, other) in [(a, b), (b, a)] {
            let direction = sub(source.vertices[&other], source.vertices[&v]).map(|x| x / length);
            let origin = source.vertices[&v].map(f64::from);
            // A common axial section is essential: oblique miter endpoints have
            // different longitudinal coordinates on the two incident planes.
            let station = parents
                .iter()
                .map(|fid| dot(delta(precise[&q[&(v, *fid)]], origin), direction))
                .fold(f64::NEG_INFINITY, f64::max);
            for &fid in parents {
                let old = q[&(v, fid)];
                let id = if degree[&v] >= 2 {
                    let travel = station - dot(delta(precise[&old], origin), direction);
                    if travel <= width * 1e-7 {
                        trim.insert((eid, v, fid), old);
                        continue;
                    }
                    let p = add(precise[&old], direction.map(|x| x * travel));
                    let id = point(&mut mesh, p, width)?;
                    precise.insert(id, p);
                    let mut s = stencils[&(fid, old)].clone();
                    *s.entry(v).or_default() -= travel / length;
                    *s.entry(other).or_default() += travel / length;
                    stencils.insert((fid, id), s);
                    id
                } else {
                    old
                };
                trim.insert((eid, v, fid), id);
            }
        }
    }
    // End rings are shared by strips, junctions and retained cap boundaries.
    let mut rings = BTreeMap::<(EdgeId, VertexId), Vec<VertexId>>::new();
    for &eid in ids {
        let edge = &source.edges[&eid];
        let parents = &incidence[&key(edge.vertices)];
        let axis = sub(
            source.vertices[&edge.vertices[1]],
            source.vertices[&edge.vertices[0]],
        );
        let axis = axis.map(|x| x / dot(axis, axis).sqrt());
        for v in edge.vertices {
            let endpoints = [trim[&(eid, v, parents[0])], trim[&(eid, v, parents[1])]];
            let cap = (degree[&v] == 1)
                .then(|| *stars[&v].iter().find(|f| !parents.contains(f)).unwrap());
            let normal = oriented_normal(source, &source.faces[&parents[0]]);
            let cap_plane = cap.map(|fid| {
                (
                    oriented_normal(source, &source.faces[&fid]),
                    source.vertices[&v].map(f64::from),
                )
            });
            let positions = circular_section(
                precise[&endpoints[0]],
                precise[&endpoints[1]],
                normal,
                axis,
                cap_plane,
                segments,
            )?;
            let mut ring = vec![endpoints[0]];
            for p in positions.into_iter().skip(1).take(segments as usize - 1) {
                ring.push(point(&mut mesh, p, width)?);
            }
            ring.push(endpoints[1]);
            audit_section(source, &mesh, edge, parents, &ring, width)?;
            rings.insert((eid, v), ring);
        }
    }
    let supports = supporting_planes(source);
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
                        && let Some((&eid, _)) = source.edges.iter().find(|(_, e)| {
                            key(e.vertices) == key([prev, v]) && selected.contains(&key(e.vertices))
                        })
                    {
                        points.push(trim[&(eid, v, fid)]);
                    }
                    points.push(id);
                    if degree[&v] >= 2
                        && let Some((&eid, _)) = source.edges.iter().find(|(_, e)| {
                            key(e.vertices) == key([v, next]) && selected.contains(&key(e.vertices))
                        })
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
                                    "rounded bevel termination does not lie on cap boundary",
                                )
                            })?;
                        let d = sub(source.vertices[&neighbor], source.vertices[&v]);
                        let t = dot(sub(mesh.vertices[&id], source.vertices[&v]), d) / dot(d, d);
                        stencils.insert((fid, id), BTreeMap::from([(v, 1. - t), (neighbor, t)]));
                        points.push(id);
                    }
                }
                if degree[&v] == 1 && !q.contains_key(&(v, fid)) {
                    let eid = *ids
                        .iter()
                        .find(|eid| source.edges[eid].vertices.contains(&v))
                        .unwrap();
                    let mut ring = rings[&(eid, v)].clone();
                    if ring[0] != points[0] {
                        ring.reverse();
                    }
                    if *ring.last().unwrap() != *points.last().unwrap() {
                        return Err(unsupported(
                            "rounded bevel cap boundary endpoints do not match",
                        ));
                    }
                    for &id in &ring {
                        stencils.insert(
                            (fid, id),
                            affine_stencil(source, f, i, mesh.vertices[&id].map(f64::from))?,
                        );
                    }
                    points = ring;
                }
            } else {
                points.push(v);
                stencils.insert((fid, v), BTreeMap::from([(v, 1.)]));
            }
            points.dedup();
            vertices.extend(points);
        }
        // Opposite-sign miters can end at distinct positions on the same
        // retained source edge. Split the longer face edge at the other miter
        // point so the remote tail remains a single conforming shared edge.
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
                if !f
                    .boundary_corner_pairs()?
                    .iter()
                    .any(|(i, j)| key([f.vertices[*i], f.vertices[*j]]) == *pair)
                {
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
                    "rounded bevel junction cutbacks consume the selected strip",
                ));
            }
        }
        let ra = &rings[&(eid, a)];
        let rb = &rings[&(eid, b)];
        // Rings were stored in parent order, matching the outward strip winding.
        for k in 0..segments as usize {
            bevel.push(generated(
                &mut mesh,
                source,
                vec![ra[k], ra[k + 1], rb[k + 1], rb[k]],
                parents.clone(),
                &mut provenance,
            )?);
        }
    }
    for (&v, &count) in &degree {
        if count < 2 {
            continue;
        }
        let mut points = stars[&v]
            .iter()
            .map(|fid| q[&(v, *fid)])
            .collect::<BTreeSet<_>>();
        for (&(eid, node), ring) in &rings {
            if node == v && source.edges[&eid].vertices.contains(&v) {
                points.extend(ring);
            }
        }
        let mut boundary = BTreeMap::<[VertexId; 2], Vec<(VertexId, VertexId)>>::new();
        for face in mesh.faces.values() {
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
                    return Err(unsupported("rounded bevel junction boundary branches"));
                }
            }
        }
        let start = *edges
            .keys()
            .next()
            .ok_or_else(|| unsupported("rounded bevel junction has no exposed boundary"))?;
        let mut ring = vec![start];
        let mut cur = edges.remove(&start).unwrap();
        while cur != start {
            ring.push(cur);
            cur = edges
                .remove(&cur)
                .ok_or_else(|| unsupported("rounded bevel junction boundary is open"))?;
            if ring.len() > 3 * segments as usize + 6 {
                return Err(unsupported(
                    "rounded bevel junction boundary budget exceeded",
                ));
            }
        }
        if ring.len() < 3 || !edges.is_empty() {
            return Err(unsupported(
                "rounded bevel junction is not one closed boundary",
            ));
        }
        radial_patch(
            source,
            &mut mesh,
            v,
            &stars[&v],
            ring,
            width,
            segments,
            &supports,
            &mut junction,
            &mut provenance,
        )?;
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

fn oriented_normal(source: &PolyMesh, face: &PolyFace) -> [f64; 3] {
    let origin = source.vertices[&face.vertices[0]];
    let mut n = [0.; 3];
    let end = face
        .hole_starts
        .first()
        .map_or(face.vertices.len(), |x| *x as usize);
    for pair in face.vertices[1..end].windows(2) {
        n = add(
            n,
            cross(
                sub(source.vertices[&pair[0]], origin),
                sub(source.vertices[&pair[1]], origin),
            ),
        );
    }
    let length = dot(n, n).sqrt();
    n.map(|x| x / length)
}

fn affine_stencil(
    source: &PolyMesh,
    face: &PolyFace,
    index: usize,
    p: [f64; 3],
) -> Result<Stencil, ModelError> {
    let count = face.vertices.len();
    let [a, v, b] = [
        face.vertices[(index + count - 1) % count],
        face.vertices[index],
        face.vertices[(index + 1) % count],
    ];
    let da = sub(source.vertices[&a], source.vertices[&v]);
    let db = sub(source.vertices[&b], source.vertices[&v]);
    let dp = delta(p, source.vertices[&v].map(f64::from));
    let aa = dot(da, da);
    let ab = dot(da, db);
    let bb = dot(db, db);
    let det = aa * bb - ab * ab;
    if det <= aa * bb * 1e-12 {
        return Err(unsupported("rounded bevel cap chart is ill conditioned"));
    }
    let alpha = (dot(dp, da) * bb - dot(dp, db) * ab) / det;
    let beta = (dot(dp, db) * aa - dot(dp, da) * ab) / det;
    if alpha.abs() >= 0.4 || beta.abs() >= 0.4 {
        return Err(unsupported(
            "rounded bevel cap consumes its neighboring edges",
        ));
    }
    Ok(BTreeMap::from([
        (a, alpha),
        (v, 1. - alpha - beta),
        (b, beta),
    ]))
}

/// Exact tangent-circle samples. For a slanted termination, each sample is
/// translated along the cylinder axis into the retained cap plane.
fn circular_section(
    a: [f64; 3],
    b: [f64; 3],
    normal: [f64; 3],
    axis: [f64; 3],
    cap: Option<([f64; 3], [f64; 3])>,
    segments: u32,
) -> Result<Vec<[f64; 3]>, ModelError> {
    let raw = delta(b, a);
    let d = delta(raw, axis.map(|x| x * dot(raw, axis)));
    let denominator = 2. * dot(d, normal);
    let length = dot(d, d).sqrt();
    if !length.is_finite() || denominator.abs() <= length * 1e-7 {
        return Err(unsupported(
            "rounded bevel incident planes do not define a stable tangent circle",
        ));
    }
    let center = add(a, normal.map(|x| x * dot(d, d) / denominator));
    let r0 = delta(a, center);
    let r1 = delta(add(a, d), center);
    let radius = dot(r0, r0).sqrt();
    let angle = dot(axis, cross(r0, r1)).atan2(dot(r0, r1));
    if !radius.is_finite() || !(1e-5..std::f64::consts::PI - 1e-5).contains(&angle.abs()) {
        return Err(unsupported(
            "rounded bevel circular sweep is degenerate or nearly folded",
        ));
    }
    let tangent = cross(axis, r0);
    let mut points = Vec::new();
    for k in 0..=segments {
        let theta = angle * k as f64 / segments as f64;
        let mut p = add(
            center,
            add(
                r0.map(|x| x * theta.cos()),
                tangent.map(|x| x * theta.sin()),
            ),
        );
        if let Some((normal, origin)) = cap {
            let cosine = dot(normal, axis);
            if cosine.abs() < 1e-5 {
                return Err(unsupported(
                    "rounded bevel cap plane is nearly parallel to its cylinder",
                ));
            }
            let travel = dot(delta(origin, p), normal) / cosine;
            p = add(p, axis.map(|x| x * travel));
        }
        points.push(p);
    }
    let tolerance = length * 1e-7;
    if [delta(points[0], a), delta(*points.last().unwrap(), b)]
        .iter()
        .any(|d| dot(*d, *d).sqrt() > tolerance)
    {
        return Err(unsupported(
            "rounded bevel circular endpoints failed their tangent-plane audit",
        ));
    }
    Ok(points)
}

// Independent rounding of points on one retained source edge can create exact
// intersection slivers. Choose a nearby dyadic parameter whose three coordinates
// remain exactly representable; the unchanged width-relative error bound applies.
fn represented_edge_point(
    source: &PolyMesh,
    pair: [VertexId; 2],
    ideal: [f64; 3],
    width: f64,
) -> Result<[f64; 3], ModelError> {
    let a = source.vertices[&pair[0]].map(f64::from);
    let d = sub(source.vertices[&pair[1]], source.vertices[&pair[0]]);
    let t = dot(delta(ideal, a), d) / dot(d, d);
    for bits in (0..=40).rev() {
        let scale = (1u64 << bits) as f64;
        let q = (t * scale).round() / scale;
        let p = add(a, d.map(|x| x * q)).map(|x| x as f32);
        let exact = [[0, 1], [1, 2], [2, 0]].into_iter().all(|[i, j]| {
            matches!(
                mesh_core::orient2d(
                    [source.vertices[&pair[0]][i], source.vertices[&pair[0]][j]],
                    [source.vertices[&pair[1]][i], source.vertices[&pair[1]][j]],
                    [p[i], p[j]],
                ),
                Ok(0)
            )
        });
        if exact && (0..3).all(|k| (p[k] as f64 - ideal[k]).abs() <= width * 1e-5) {
            return Ok(p.map(f64::from));
        }
    }
    Err(unsupported(
        "rounded bevel retained edge offset has no exact f32 representation within width-relative error 1e-5",
    ))
}

// Audit the stored samples against the independently constructed ideal source
// cylinder, accounting for BOTH retained-edge snapping and final f32 rounding.
fn audit_section(
    source: &PolyMesh,
    mesh: &PolyMesh,
    edge: &PolyEdge,
    parents: &[FaceId],
    ring: &[VertexId],
    width: f64,
) -> Result<(), ModelError> {
    let origin = source.vertices[&edge.vertices[0]].map(f64::from);
    let axis = sub(
        source.vertices[&edge.vertices[1]],
        source.vertices[&edge.vertices[0]],
    );
    let axis = axis.map(|x| x / dot(axis, axis).sqrt());
    let mut ends = Vec::new();
    for &fid in parents {
        let f = &source.faces[&fid];
        let (i, j) = f
            .boundary_corner_pairs()?
            .into_iter()
            .find(|(i, j)| key([f.vertices[*i], f.vertices[*j]]) == key(edge.vertices))
            .unwrap();
        let directed = sub(
            source.vertices[&f.vertices[j]],
            source.vertices[&f.vertices[i]],
        );
        let directed = directed.map(|x| x / dot(directed, directed).sqrt());
        ends.push(add(
            origin,
            cross(oriented_normal(source, f), directed).map(|x| x * width),
        ));
    }
    let d = delta(ends[1], ends[0]);
    let normal = oriented_normal(source, &source.faces[&parents[0]]);
    let center = add(
        ends[0],
        normal.map(|x| x * dot(d, d) / (2. * dot(d, normal))),
    );
    let radius = dot(delta(ends[0], center), delta(ends[0], center)).sqrt();
    for (i, &id) in ring.iter().enumerate() {
        let p = mesh.vertices[&id].map(f64::from);
        let radial = delta(
            delta(p, center),
            axis.map(|x| x * dot(delta(p, center), axis)),
        );
        if (dot(radial, radial).sqrt() - radius).abs() > width * 2e-5 {
            return Err(unsupported(
                "rounded bevel stored sample exceeds ideal cylinder radius error 2e-5 widths",
            ));
        }
        if i == 0 || i + 1 == ring.len() {
            let ideal = ends[usize::from(i != 0)];
            let error = delta(
                delta(p, ideal),
                axis.map(|x| x * dot(delta(p, ideal), axis)),
            );
            if dot(error, error).sqrt() > width * 2e-5 {
                return Err(unsupported(
                    "rounded bevel stored endpoint exceeds tangent setback error 2e-5 widths",
                ));
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn radial_patch(
    source: &PolyMesh,
    mesh: &mut PolyMesh,
    node: VertexId,
    parents: &[FaceId],
    boundary: Vec<VertexId>,
    width: f64,
    segments: u32,
    supports: &[([f64; 3], f64)],
    outputs: &mut Vec<FaceId>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<(), ModelError> {
    let normals = parents
        .iter()
        .map(|id| oriented_normal(source, &source.faces[id]))
        .collect::<Vec<_>>();
    let mut radii = Vec::new();
    for i in 0..3 {
        let cosine = dot(normals[i], normals[(i + 1) % 3]);
        radii.push(width * ((1. + cosine) / (1. - cosine)).sqrt());
    }
    let radius = radii.iter().sum::<f64>() / 3.;
    let determinant = dot(normals[0], cross(normals[1], normals[2]));
    if !radius.is_finite() || determinant.abs() < 1e-5 {
        return Err(unsupported(
            "rounded bevel junction support planes are ill conditioned",
        ));
    }
    let shift = add(
        add(cross(normals[1], normals[2]), cross(normals[2], normals[0])),
        cross(normals[0], normals[1]),
    )
    .map(|x| -radius * x / determinant);
    let center = add(source.vertices[&node].map(f64::from), shift);
    let vectors = boundary
        .iter()
        .map(|id| delta(mesh.vertices[id].map(f64::from), center))
        .collect::<Vec<_>>();
    let lengths = vectors
        .iter()
        .map(|v| dot(*v, *v).sqrt())
        .collect::<Vec<_>>();
    if lengths.iter().any(|r| !r.is_finite() || *r <= width * 1e-6) {
        return Err(unsupported(
            "rounded bevel junction has a zero radial direction",
        ));
    }
    let directions = vectors
        .iter()
        .zip(&lengths)
        .map(|(v, r)| v.map(|x| x / r))
        .collect::<Vec<_>>();
    let sum = directions.iter().fold([0.; 3], |a, b| add(a, *b));
    let magnitude = dot(sum, sum).sqrt();
    if magnitude <= 1e-6 {
        return Err(unsupported(
            "rounded bevel junction has no stable interior direction",
        ));
    }
    let mut interior_direction = sum.map(|x| x / magnitude);
    let mut constraints = directions.clone();
    for i in 0..directions.len() {
        let n = cross(directions[i], directions[(i + 1) % directions.len()]);
        let length = dot(n, n).sqrt();
        if length <= 1e-10 {
            return Err(unsupported(
                "rounded bevel junction has a collapsed radial boundary edge",
            ));
        }
        constraints.push(n.map(|x| x / length));
    }
    // Find a direction in the spherical polygon's visibility kernel. Boundary
    // averaging alone can sit outside a narrow oblique two-edge termination.
    let initial = interior_direction;
    let mut found = None;
    for margin in [0.2, 0.05, 0.01, 0.001, 0.0001] {
        interior_direction = initial;
        for _ in 0..1024 {
            for n in &constraints {
                let d = dot(*n, interior_direction);
                if d < margin {
                    interior_direction = add(interior_direction, n.map(|x| x * (margin - d)));
                }
            }
            let norm = dot(interior_direction, interior_direction).sqrt();
            if norm <= 1e-8 {
                break;
            }
            interior_direction = interior_direction.map(|x| x / norm);
            if constraints
                .iter()
                .all(|n| dot(*n, interior_direction) >= margin * 0.99)
            {
                found = Some(interior_direction);
                break;
            }
        }
        if found.is_some() {
            break;
        }
    }
    let interior_direction = found.ok_or_else(|| {
        unsupported("rounded bevel junction boundary has no stable radial visibility kernel")
    })?;
    if directions
        .iter()
        .any(|d| dot(*d, interior_direction) <= 1e-5)
    {
        return Err(unsupported(
            "rounded bevel junction radial boundary must fit one open hemisphere",
        ));
    }
    let interior_radius = lengths.iter().sum::<f64>() / lengths.len() as f64;
    let spherical = lengths.iter().all(|r| (*r - radius).abs() <= width * 2e-5);
    if supports
        .iter()
        .any(|(normal, limit)| dot(*normal, center) > *limit)
    {
        return Err(unsupported(
            "rounded bevel radial support center leaves a globally supporting source halfspace",
        ));
    }
    let steps = segments.div_ceil(2) as usize;
    let triangle_count = boundary.len() * (2 * steps - 1);
    if outputs.len() + triangle_count > 65536
        || mesh.vertices.len() + boundary.len() * (steps - 1) + 1 > source.vertices.len() + 32768
    {
        return Err(unsupported(
            "rounded bevel generated junction budget is 65536 faces and 32768 vertices",
        ));
    }
    let mut previous = boundary;
    for step in 1..steps {
        let t = step as f64 / steps as f64;
        let mut next = Vec::new();
        for (direction, length) in directions.iter().zip(&lengths) {
            let d = add(
                direction.map(|x| x * (1. - t)),
                interior_direction.map(|x| x * t),
            );
            let direction = d.map(|x| x / dot(d, d).sqrt());
            let requested = (1. - t) * length + t * interior_radius;
            next.push(constrained_radial_point(
                mesh, center, direction, requested, t, spherical, supports, width,
            )?);
        }
        for i in 0..previous.len() {
            let j = (i + 1) % previous.len();
            patch_triangle(
                mesh,
                source,
                vec![previous[i], previous[j], next[j]],
                parents,
                center,
                width,
                outputs,
                provenance,
            )?;
            patch_triangle(
                mesh,
                source,
                vec![previous[i], next[j], next[i]],
                parents,
                center,
                width,
                outputs,
                provenance,
            )?;
        }
        previous = next;
    }
    let middle = constrained_radial_point(
        mesh,
        center,
        interior_direction,
        interior_radius,
        1.,
        spherical,
        supports,
        width,
    )?;
    for i in 0..previous.len() {
        let j = (i + 1) % previous.len();
        patch_triangle(
            mesh,
            source,
            vec![previous[i], previous[j], middle],
            parents,
            center,
            width,
            outputs,
            provenance,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn patch_triangle(
    mesh: &mut PolyMesh,
    source: &PolyMesh,
    vertices: Vec<VertexId>,
    parents: &[FaceId],
    center: [f64; 3],
    width: f64,
    outputs: &mut Vec<FaceId>,
    provenance: &mut BTreeMap<FaceId, Vec<FaceId>>,
) -> Result<(), ModelError> {
    let p = vertices
        .iter()
        .map(|v| mesh.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    let normal = cross(delta(p[1], p[0]), delta(p[2], p[0]));
    let centroid = std::array::from_fn(|k| (p[0][k] + p[1][k] + p[2][k]) / 3. - center[k]);
    if dot(normal, centroid) <= width * width * width * 1e-12 {
        return Err(unsupported(
            "rounded bevel junction radial interpolation folds or inverts",
        ));
    }
    outputs.push(generated(
        mesh,
        source,
        vertices,
        parents.to_vec(),
        provenance,
    )?);
    Ok(())
}

/// Only globally supporting source face directions constrain the envelope.
/// The bound uses the maximum stored source coordinate along that normal, so
/// source f32 planarity residuals never shrink the original envelope.
fn supporting_planes(source: &PolyMesh) -> Vec<([f64; 3], f64)> {
    let mut planes = Vec::new();
    for face in source.faces.values() {
        if face_projection(source, face).is_err() {
            continue;
        }
        let normal = oriented_normal(source, face);
        let origin = source.vertices[&face.vertices[0]].map(f64::from);
        let maximum = source
            .vertices
            .values()
            .map(|p| dot(p.map(f64::from), normal))
            .fold(f64::NEG_INFINITY, f64::max);
        let extent = face
            .vertices
            .iter()
            .map(|v| {
                let d = delta(source.vertices[v].map(f64::from), origin);
                dot(d, d).sqrt()
            })
            .fold(0., f64::max);
        if maximum - dot(origin, normal) <= extent.max(1e-20) * 1e-5 {
            planes.push((normal, maximum));
        }
    }
    planes
}

#[allow(clippy::too_many_arguments)]
fn constrained_radial_point(
    mesh: &mut PolyMesh,
    center: [f64; 3],
    direction: [f64; 3],
    requested: f64,
    t: f64,
    spherical: bool,
    supports: &[([f64; 3], f64)],
    width: f64,
) -> Result<VertexId, ModelError> {
    let mut bound = f64::INFINITY;
    for (normal, limit) in supports {
        let advance = dot(*normal, direction);
        if advance > 1e-12 {
            bound = bound.min((limit - dot(*normal, center) - width * 3e-5) / advance);
        }
    }
    if bound <= width * 1e-6 {
        return Err(unsupported(
            "rounded bevel interior ray has no positive radius inside source supporting halfspaces",
        ));
    }
    // Smooth conservative radius cap. Its exponent tends to infinity at the
    // fixed boundary, preserving that boundary; interior values remain strictly
    // below each halfspace radius. Compatible spherical patches need no cap.
    let radius = if spherical || !bound.is_finite() {
        requested
    } else {
        let exponent = 8. / t;
        let ratio = (requested / bound).ln() * exponent;
        if ratio <= 0. {
            requested / (ratio.exp().ln_1p() / exponent).exp()
        } else {
            bound / ((-ratio).exp().ln_1p() / exponent).exp()
        }
    };
    let id = point(mesh, add(center, direction.map(|x| x * radius)), width)?;
    let stored = mesh.vertices[&id].map(f64::from);
    if supports
        .iter()
        .any(|(normal, limit)| dot(*normal, stored) > limit + width * 2e-5)
    {
        return Err(unsupported(
            "rounded bevel stored junction sample leaves its source supporting envelope",
        ));
    }
    Ok(id)
}
