use super::*;
pub(super) fn channel(c: u32) -> Result<(), ModelError> {
    if c > 1 {
        Err(unsupported("UV channels are 0 and 1"))
    } else {
        Ok(())
    }
}
pub(super) fn get(m: &PolyMesh, id: FaceId, c: u32) -> Result<Vec<[f32; 2]>, ModelError> {
    if c == 0 {
        Ok(m.faces[&id].corner_uvs.clone())
    } else {
        m.game_attributes
            .uv1
            .get(&id)
            .cloned()
            .ok_or_else(|| invalid("selected face has no UV1"))
    }
}
pub(super) fn set(m: &mut PolyMesh, id: FaceId, c: u32, uv: Vec<[f32; 2]>) {
    if c == 0 {
        m.faces.get_mut(&id).unwrap().corner_uvs = uv;
    } else {
        m.game_attributes.uv1.insert(id, uv);
    }
}
pub(super) fn project(
    m: &mut PolyMesh,
    fs: &[FaceId],
    p: &Projection,
    c: u32,
) -> Result<(), ModelError> {
    channel(c)?;
    match p {
        Projection::Planar { origin, u, v } => {
            if origin.iter().chain(u).chain(v).any(|x| !x.is_finite())
                || dot(
                    cross(u.map(f64::from), v.map(f64::from)),
                    cross(u.map(f64::from), v.map(f64::from)),
                ) <= 1e-20
            {
                return Err(invalid("finite independent planar UV axes required"));
            }
        }
        Projection::Box { scale } => {
            if !scale.is_finite() || *scale <= 0. {
                return Err(invalid("positive UV scale required"));
            }
        }
        Projection::Cylindrical {
            origin,
            radius,
            height,
        } => {
            if origin.iter().any(|x| !x.is_finite())
                || !radius.is_finite()
                || !height.is_finite()
                || *radius <= 0.
                || *height <= 0.
            {
                return Err(invalid(
                    "finite cylinder origin and positive dimensions required",
                ));
            }
        }
    }
    for &id in fs {
        let f = &m.faces[&id];
        let n = normal(m, f)?;
        let drop = (0..3)
            .max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs()))
            .unwrap();
        let mut uv = vec![];
        for vtx in &f.vertices {
            let pos = m.vertices[vtx];
            let pair = match p {
                Projection::Planar { origin, u, v } => {
                    let d = sub(pos, *origin);
                    [
                        dot(d, u.map(f64::from)) as f32,
                        dot(d, v.map(f64::from)) as f32,
                    ]
                }
                Projection::Box { scale } => {
                    let u = (drop + 1) % 3;
                    let v = (drop + 2) % 3;
                    [
                        pos[u] * scale * if n[drop] < 0. { -1. } else { 1. },
                        pos[v] * scale,
                    ]
                }
                Projection::Cylindrical {
                    origin,
                    radius,
                    height,
                } => {
                    let d = sub(pos, *origin);
                    if d[0].hypot(d[1]) < 1e-12 {
                        return Err(unsupported(
                            "cylindrical projection undefined on axis; project caps separately",
                        ));
                    }
                    [
                        ((d[1].atan2(d[0]) + std::f64::consts::PI) * f64::from(*radius)) as f32,
                        (d[2] / *height as f64) as f32,
                    ]
                }
            };
            uv.push(pair);
        }
        if let Projection::Cylindrical { radius, .. } = p {
            let period = std::f32::consts::TAU * radius;
            let lo = uv.iter().map(|x| x[0]).fold(f32::INFINITY, f32::min);
            let hi = uv.iter().map(|x| x[0]).fold(f32::NEG_INFINITY, f32::max);
            if hi - lo > period * 0.5 {
                for p in &mut uv {
                    if p[0] < period * 0.5 {
                        p[0] += period;
                    }
                }
            }
        }
        set(m, id, c, uv);
    }
    Ok(())
}
fn bounds(uv: impl Iterator<Item = [f32; 2]>) -> ([f32; 2], [f32; 2]) {
    let mut lo = [f32::INFINITY; 2];
    let mut hi = [f32::NEG_INFINITY; 2];
    for p in uv {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}
pub(super) fn pack(
    m: &mut PolyMesh,
    fs: &[FaceId],
    padding: f32,
    c: u32,
    unwrap: bool,
) -> Result<(), ModelError> {
    pack_impl(m, fs, padding, c, unwrap, false)
}
pub(super) fn unwrap_charts(
    m: &mut PolyMesh,
    fs: &[FaceId],
    padding: f32,
    c: u32,
) -> Result<(), ModelError> {
    pack_impl(m, fs, padding, c, true, true)
}
fn pack_impl(
    m: &mut PolyMesh,
    fs: &[FaceId],
    padding: f32,
    c: u32,
    unwrap: bool,
    connected: bool,
) -> Result<(), ModelError> {
    channel(c)?;
    if !padding.is_finite() || !(0.0..0.25).contains(&padding) {
        return Err(invalid("UV padding must be in 0..0.25"));
    }
    let mut adjacency = BTreeMap::<FaceId, Vec<FaceId>>::new();
    let mut edges = BTreeMap::<[VertexId; 2], (FaceId, [[f32; 2]; 2])>::new();
    let seams = m
        .edges
        .values()
        .filter(|e| e.seam)
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    for &id in fs {
        let f = &m.faces[&id];
        let uv = if unwrap {
            vec![[0.; 2]; f.vertices.len()]
        } else {
            get(m, id, c)?
        };
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = key([f.vertices[i], f.vertices[j]]);
            let ends = if pair[0] == f.vertices[i] {
                [uv[i], uv[j]]
            } else {
                [uv[j], uv[i]]
            };
            if let Some((other, old)) = edges.insert(pair, (id, ends))
                && !seams.contains(&pair)
                && (unwrap || old == ends)
                && (!unwrap || connected && coplanar(m, id, other)?)
            {
                adjacency.entry(id).or_default().push(other);
                adjacency.entry(other).or_default().push(id);
            }
        }
    }
    let mut pending = fs.iter().copied().collect::<BTreeSet<_>>();
    let mut islands = vec![];
    while let Some(start) = pending.pop_first() {
        let mut todo = vec![start];
        let mut island = vec![];
        while let Some(f) = todo.pop() {
            island.push(f);
            if let Some(neighbors) = adjacency.get(&f) {
                for n in neighbors {
                    if (!unwrap || coplanar(m, start, *n)?) && pending.remove(n) {
                        todo.push(*n);
                    }
                }
            }
        }
        islands.push(island);
    }
    if unwrap {
        for island in &islands {
            let f = &m.faces[&island[0]];
            let n = normal(m, f)?;
            let origin = m.vertices[&f.vertices[0]];
            let u = unit(sub(m.vertices[&f.vertices[1]], origin))?;
            let v = unit(cross(n, u))?;
            for &id in island {
                face_projection(m, &m.faces[&id])?;
                let uv = m.faces[&id]
                    .vertices
                    .iter()
                    .map(|p| {
                        let d = sub(m.vertices[p], origin);
                        [dot(d, u) as f32, dot(d, v) as f32]
                    })
                    .collect();
                set(m, id, c, uv);
            }
        }
    }
    let n = (islands.len() as f64).sqrt().ceil() as usize;
    let cell = 1. / n as f32;
    if 2. * padding >= cell {
        return Err(invalid("padding consumes UV packing cells"));
    }
    let mut boxes = vec![];
    let mut max_extent = 0f32;
    for island in &islands {
        let mut all = vec![];
        for &id in island {
            all.extend(get(m, id, c)?);
        }
        let b = bounds(all.into_iter());
        let extent = (b.1[0] - b.0[0]).max(b.1[1] - b.0[1]);
        if !extent.is_finite() || extent <= 0. {
            return Err(invalid("degenerate UV island"));
        }
        max_extent = max_extent.max(extent);
        boxes.push(b);
    }
    let scale = (cell - 2. * padding) / max_extent;
    for (i, island) in islands.iter().enumerate() {
        let origin = [
            (i % n) as f32 * cell + padding,
            (i / n) as f32 * cell + padding,
        ];
        for &id in island {
            let uv = get(m, id, c)?
                .into_iter()
                .map(|p| std::array::from_fn(|k| (p[k] - boxes[i].0[k]) * scale + origin[k]))
                .collect();
            set(m, id, c, uv);
        }
    }
    if unwrap {
        let chart_of = islands
            .iter()
            .enumerate()
            .flat_map(|(i, fs)| fs.iter().map(move |&f| (f, i)))
            .collect::<BTreeMap<_, _>>();
        let selected = fs.iter().copied().collect::<BTreeSet<_>>();
        let pairs = m
            .faces
            .iter()
            .filter(|(id, _)| selected.contains(id))
            .flat_map(|(_, f)| {
                f.boundary_corner_pairs()
                    .unwrap()
                    .into_iter()
                    .map(|(i, j)| key([f.vertices[i], f.vertices[j]]))
            })
            .collect::<BTreeSet<_>>();
        let mut incident = BTreeMap::<[VertexId; 2], Vec<Option<usize>>>::new();
        for (&id, f) in &m.faces {
            for (i, j) in f.boundary_corner_pairs()? {
                incident
                    .entry(key([f.vertices[i], f.vertices[j]]))
                    .or_default()
                    .push(chart_of.get(&id).copied());
            }
        }
        for e in m.edges.values_mut() {
            let pair = key(e.vertices);
            if pairs.contains(&pair) {
                let faces = &incident[&pair];
                e.seam = faces.len() != 2 || faces[0] != faces[1];
            }
        }
    }
    Ok(())
}
pub(super) fn trim(
    m: &mut PolyMesh,
    fs: &[FaceId],
    rect: [f32; 4],
    c: u32,
) -> Result<(), ModelError> {
    channel(c)?;
    if rect.iter().any(|x| !x.is_finite()) || rect[2] <= rect[0] || rect[3] <= rect[1] {
        return Err(invalid(
            "trim rectangle requires finite min_u,min_v,max_u,max_v",
        ));
    }
    let mut all = vec![];
    for &id in fs {
        all.extend(get(m, id, c)?);
    }
    let (lo, hi) = bounds(all.into_iter());
    if (0..2).any(|k| hi[k] <= lo[k]) {
        return Err(invalid("trim UV range has zero area"));
    }
    for &id in fs {
        let uv = get(m, id, c)?
            .into_iter()
            .map(|p| {
                std::array::from_fn(|k| {
                    rect[k] + (p[k] - lo[k]) / (hi[k] - lo[k]) * (rect[k + 2] - rect[k])
                })
            })
            .collect();
        set(m, id, c, uv);
    }
    Ok(())
}

// Connected charts deliberately split at bends; this is not a conformal unwrap.
fn coplanar(m: &PolyMesh, a: FaceId, b: FaceId) -> Result<bool, ModelError> {
    let fa = &m.faces[&a];
    let fb = &m.faces[&b];
    let n = normal(m, fa)?;
    if dot(n, normal(m, fb)?) < 1.0 - 1e-8 {
        return Ok(false);
    }
    let o = m.vertices[&fa.vertices[0]];
    Ok(fb.vertices.iter().all(|v| {
        let d = sub(m.vertices[v], o);
        dot(d, n).abs() <= 1e-6 * (1.0 + dot(d, d).sqrt())
    }))
}
/// Uniform scaling about the selection UV origin; no packing follows density assignment.
pub(super) fn texel_density(
    m: &mut PolyMesh,
    fs: &[FaceId],
    c: u32,
    pixels_per_unit: f32,
    texture_size: [u32; 2],
) -> Result<(), ModelError> {
    channel(c)?;
    if !pixels_per_unit.is_finite()
        || pixels_per_unit <= 0.
        || texture_size.contains(&0)
        || texture_size.iter().any(|&s| s > 65536)
    {
        return Err(invalid(
            "positive texel density and texture dimensions 1..65536 required",
        ));
    }
    let (mut world, mut pixels) = (0f64, 0f64);
    for &id in fs {
        let f = &m.faces[&id];
        let uv = get(m, id, c)?;
        for t in face_triangles(m, f)? {
            let p = t.map(|i| m.vertices[&f.vertices[i]]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            world += dot(n, n).sqrt() * 0.5;
            let q = t.map(|i| {
                [
                    uv[i][0] as f64 * texture_size[0] as f64,
                    uv[i][1] as f64 * texture_size[1] as f64,
                ]
            });
            pixels += ((q[1][0] - q[0][0]) * (q[2][1] - q[0][1])
                - (q[1][1] - q[0][1]) * (q[2][0] - q[0][0]))
                .abs()
                * 0.5;
        }
    }
    if world <= 0. || pixels <= 0. {
        return Err(invalid(
            "texel density requires nondegenerate geometry and UV area",
        ));
    }
    let scale = (world / pixels).sqrt() * pixels_per_unit as f64;
    let mut updates = vec![];
    for &id in fs {
        let uv = get(m, id, c)?
            .into_iter()
            .map(|p| p.map(|v| (v as f64 * scale) as f32))
            .collect::<Vec<_>>();
        if uv.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid("texel density overflow"));
        }
        updates.push((id, uv));
    }
    for (id, uv) in updates {
        set(m, id, c, uv);
    }
    Ok(())
}

/// Reproject one existing planar chart without packing or changing seam metadata.
/// Boundary rings (including polygon holes) use the mesh's retained triangulation.
pub(super) fn straighten_planar(
    m: &mut PolyMesh,
    fs: &[FaceId],
    c: u32,
    texture_size: [u32; 2],
    pixels_per_unit: f64,
    direction_edge: [[f64; 3]; 2],
    anchor: [f64; 3],
) -> Result<(), ModelError> {
    channel(c)?;
    if !pixels_per_unit.is_finite()
        || pixels_per_unit <= 0.
        || texture_size.iter().any(|&s| s == 0 || s > 65536)
        || direction_edge
            .iter()
            .flatten()
            .chain(anchor.iter())
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "finite controls, positive density and texture dimensions 1..65536 required",
        ));
    }
    // The game edit dispatcher has already checked that the selected faces exist.
    if fs
        .iter()
        .map(|id| m.faces[id].vertices.len())
        .sum::<usize>()
        > 16384
    {
        return Err(unsupported(
            "straighten_planar_uv exceeds 16384 selected corners",
        ));
    }
    let charts = curved_uv::charts(m, fs, Some(c))?;
    if charts.len() != 1 {
        return Err(invalid(
            "straighten_planar_uv requires one connected existing UV chart",
        ));
    }
    let chart = &charts[0];
    let mut old = BTreeMap::<VertexId, [f32; 2]>::new();
    let mut incidence = BTreeMap::<[VertexId; 2], usize>::new();
    for &id in fs {
        let f = &m.faces[&id];
        let uv = get(m, id, c)?;
        for (i, &v) in f.vertices.iter().enumerate() {
            if let Some(prior) = old.insert(v, uv[i])
                && prior.map(f32::to_bits) != uv[i].map(f32::to_bits)
            {
                return Err(invalid("selected chart has ambiguous vertex UVs"));
            }
        }
        for (i, j) in f.boundary_corner_pairs()? {
            *incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default() += 1;
        }
    }
    if m.edges
        .values()
        .any(|e| e.seam && incidence.get(&key(e.vertices)) == Some(&2))
    {
        return Err(invalid("selected chart contains an interior seam"));
    }
    let resolve = |p: [f64; 3]| -> Result<VertexId, ModelError> {
        let matches = old
            .keys()
            .copied()
            .filter(|v| m.vertices[v].map(f64::from) == p)
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(invalid(
                "authored position must identify exactly one selected vertex",
            ));
        }
        Ok(matches[0])
    };
    let a = resolve(direction_edge[0])?;
    let b = resolve(direction_edge[1])?;
    let anchor_id = resolve(anchor)?;
    if a == b || !incidence.contains_key(&key([a, b])) {
        return Err(invalid(
            "direction_edge must identify an edge of a selected face",
        ));
    }
    let anchor_uv = old[&anchor_id];
    let n = normal(m, &m.faces[&chart.faces[0]])?;
    let u = unit(std::array::from_fn(|k| {
        direction_edge[1][k] - direction_edge[0][k]
    }))?;
    if dot(u, n).abs() > 1e-8 {
        return Err(invalid("direction edge is outside chart plane"));
    }
    let v = unit(cross(n, u))?;
    let mut mapped = BTreeMap::new();
    for &id in old.keys() {
        let d = std::array::from_fn(|k| f64::from(m.vertices[&id][k]) - anchor[k]);
        if dot(d, n).abs() > 1e-6 * (1. + dot(d, d).sqrt()) {
            return Err(invalid("straighten_planar_uv requires planar geometry"));
        }
        let exact = [
            f64::from(anchor_uv[0]) + dot(d, u) * pixels_per_unit / f64::from(texture_size[0]),
            f64::from(anchor_uv[1]) + dot(d, v) * pixels_per_unit / f64::from(texture_size[1]),
        ];
        let uv = if id == anchor_id {
            anchor_uv
        } else {
            exact.map(|x| x as f32)
        };
        if uv.iter().any(|x| !x.is_finite())
            || (0..2)
                .any(|k| (f64::from(uv[k]) - exact[k]).abs() * f64::from(texture_size[k]) > 1e-4)
        {
            return Err(invalid(
                "straighten_planar_uv target is not representable within 0.0001 pixel",
            ));
        }
        mapped.insert(id, uv);
    }
    let mut old_sign = 0.;
    for &id in fs {
        let f = &m.faces[&id];
        for t in face_triangles(m, f)? {
            let ids = t.map(|i| f.vertices[i]);
            let p = ids.map(|i| m.vertices[&i]);
            let area = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let length = dot(area, area).sqrt();
            if length <= 0. || dot(area, n) < length * (1. - 1e-8) {
                return Err(invalid(
                    "straighten_planar_uv rejects folded or inconsistently oriented geometry",
                ));
            }
            let signed = |q: [[f32; 2]; 3]| {
                let d = |i: usize, k: usize| f64::from(q[i][k]) - f64::from(q[0][k]);
                d(1, 0) * d(2, 1) - d(1, 1) * d(2, 0)
            };
            let prior = signed(ids.map(|i| old[&i]));
            if !prior.is_finite() || prior == 0. || old_sign * prior < 0. {
                return Err(invalid(
                    "straighten_planar_uv rejects degenerate or folded existing UVs",
                ));
            }
            old_sign = prior.signum();
            let output = ids.map(|i| mapped[&i]);
            if signed(output) <= 0. {
                return Err(invalid(
                    "straighten_planar_uv target collapses or folds after f32 conversion",
                ));
            }
            // A small absolute roundoff can dominate an entire subpixel triangle.
            // Compare the represented pixel gradient with the requested frame.
            let gradient_column = |j: usize| {
                let world_edge = sub(p[j], p[0]);
                let ideal = [dot(world_edge, u), dot(world_edge, v)].map(|x| x * pixels_per_unit);
                let residual: [f64; 2] = std::array::from_fn(|k| {
                    (f64::from(output[j][k]) - f64::from(output[0][k])) * f64::from(texture_size[k])
                        - ideal[k]
                });
                (ideal, residual)
            };
            let (x, dx) = gradient_column(1);
            let (y, dy) = gradient_column(2);
            let det = x[0] * y[1] - x[1] * y[0];
            // Frobenius norm of [dx dy] * inverse([x y]) bounds relative
            // distortion in every direction, including for narrow triangles.
            let mut relative_error = 0.0_f64;
            for k in 0..2 {
                relative_error = relative_error
                    .hypot((dx[k] * y[1] - dy[k] * x[1]) / det)
                    .hypot((dy[k] * x[0] - dx[k] * y[0]) / det);
            }
            if !relative_error.is_finite() || relative_error > 1e-4 {
                return Err(unsupported(
                    "represented UV gradient exceeds relative tolerance 1e-4",
                ));
            }
        }
    }
    for &id in fs {
        let uv = m.faces[&id].vertices.iter().map(|v| mapped[v]).collect();
        set(m, id, c, uv);
    }
    Ok(())
}
