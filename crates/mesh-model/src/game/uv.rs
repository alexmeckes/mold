use super::*;

#[path = "uv_lscm.rs"]
pub mod lscm;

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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct SmartUvOptions {
    pub angle_limit_deg: f32,
    pub margin: f32,
    pub texel_density: Option<f32>,
    pub texture_size: u32,
}

impl Default for SmartUvOptions {
    fn default() -> Self {
        Self {
            angle_limit_deg: 45.0,
            margin: 0.02,
            texel_density: None,
            texture_size: 1024,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SmartUvReport {
    pub chart_count: usize,
    pub seam_edge_count: usize,
    pub utilization: f32,
    pub min_texel_density: f32,
    pub max_texel_density: f32,
    pub density_ratio: f32,
    pub overlap_count: usize,
    pub out_of_tile_count: usize,
    pub packed_scale: f32,
}

#[inline]
fn turn2d(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

#[inline]
fn poly_area2d(pts: &[[f64; 2]]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let o = pts[0];
    pts[1..]
        .windows(2)
        .map(|w| turn2d(o, w[0], w[1]))
        .sum::<f64>()
        .abs()
        * 0.5
}

/// Stack-allocated Sutherland-Hodgman clipping of a 2D triangle against a convex polygon
/// (triangle or unit tile quad). Bit-identical arithmetic to the heap-allocated version.
#[inline]
fn clip_tri_by_convex_poly(
    subject_tri: [[f64; 2]; 3],
    clip: &[[f64; 2]],
) -> ([[f64; 2]; 8], usize) {
    let mut buf_a = [[0.0_f64; 2]; 8];
    let mut buf_b = [[0.0_f64; 2]; 8];
    buf_a[0] = subject_tri[0];
    buf_a[1] = subject_tri[1];
    buf_a[2] = subject_tri[2];
    let mut cur = &mut buf_a;
    let mut next = &mut buf_b;
    let mut len = 3usize;
    let clip_len = clip.len();
    for i in 0..clip_len {
        if len == 0 {
            break;
        }
        let a = clip[i];
        let b = clip[if i + 1 == clip_len { 0 } else { i + 1 }];
        let mut next_len = 0usize;
        let mut p = cur[len - 1];
        let mut dp = turn2d(a, b, p);
        for &q in &cur[..len] {
            let dq = turn2d(a, b, q);
            if (dp >= 0.0) != (dq >= 0.0) {
                let denom = dp - dq;
                if denom.abs() > 0.0 && next_len < 8 {
                    let t = dp / denom;
                    next[next_len] = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
                    next_len += 1;
                }
            }
            if dq >= 0.0 && next_len < 8 {
                next[next_len] = q;
                next_len += 1;
            }
            p = q;
            dp = dq;
        }
        std::mem::swap(&mut cur, &mut next);
        len = next_len;
    }
    (*cur, len)
}

#[inline]
fn ccw2d(mut t: [[f64; 2]; 3]) -> [[f64; 2]; 3] {
    if turn2d(t[0], t[1], t[2]) < 0.0 {
        t.swap(1, 2);
    }
    t
}

#[inline]
fn tri_bounds2d(t: &[[f64; 2]; 3]) -> ([f64; 2], [f64; 2]) {
    let lo = [
        t[0][0].min(t[1][0]).min(t[2][0]),
        t[0][1].min(t[1][1]).min(t[2][1]),
    ];
    let hi = [
        t[0][0].max(t[1][0]).max(t[2][0]),
        t[0][1].max(t[1][1]).max(t[2][1]),
    ];
    (lo, hi)
}

#[derive(Clone, Copy)]
struct UvTri2d {
    ccw: [[f64; 2]; 3],
    lo: [f64; 2],
    hi: [f64; 2],
    area: f64,
}

impl UvTri2d {
    #[inline]
    fn new(t: [[f64; 2]; 3]) -> Self {
        let (lo, hi) = tri_bounds2d(&t);
        let ccw = ccw2d(t);
        let area = poly_area2d(&ccw);
        Self { ccw, lo, hi, area }
    }
}

#[inline]
fn uv_tris_overlap(a: &UvTri2d, b: &UvTri2d) -> bool {
    if a.hi[0] <= b.lo[0] || b.hi[0] <= a.lo[0] || a.hi[1] <= b.lo[1] || b.hi[1] <= a.lo[1] {
        return false;
    }
    if a.area <= 0.0 || b.area <= 0.0 {
        return false;
    }
    let (pts, len) = clip_tri_by_convex_poly(a.ccw, &b.ccw);
    let inter = poly_area2d(&pts[..len]);
    inter > a.area.min(b.area) * 1e-8
}

#[inline]
fn grid_coord_2d(val: f64, origin: f64, inv_cell: f64, max_idx: usize) -> usize {
    if inv_cell <= 0.0 {
        return 0;
    }
    let scaled = (val - origin) * inv_cell;
    if scaled <= 0.0 || scaled.is_nan() {
        0
    } else if scaled >= max_idx as f64 {
        max_idx
    } else {
        scaled as usize
    }
}

#[inline]
fn tri_tile_area(u: [[f64; 2]; 3], u_area: f64, tile: &[[f64; 2]; 4]) -> f64 {
    if u[0][0] >= 0.0
        && u[0][0] <= 1.0
        && u[0][1] >= 0.0
        && u[0][1] <= 1.0
        && u[1][0] >= 0.0
        && u[1][0] <= 1.0
        && u[1][1] >= 0.0
        && u[1][1] <= 1.0
        && u[2][0] >= 0.0
        && u[2][0] <= 1.0
        && u[2][1] >= 0.0
        && u[2][1] <= 1.0
    {
        return u_area;
    }
    let (pts, len) = clip_tri_by_convex_poly(ccw2d(u), tile);
    poly_area2d(&pts[..len])
}

#[inline]
fn for_each_boundary_corner_pair(
    face: &PolyFace,
    mut cb: impl FnMut(usize, usize),
) -> Result<(), ModelError> {
    if face.hole_starts.is_empty() && face.hole_names.is_empty() {
        let n = face.vertices.len();
        if !(3..=64).contains(&n) {
            return Err(unsupported("each profile boundary requires 3..64 corners"));
        }
        for i in 0..n {
            let j = if i + 1 == n { 0 } else { i + 1 };
            cb(i, j);
        }
        return Ok(());
    }
    for (i, j) in face.boundary_corner_pairs()? {
        cb(i, j);
    }
    Ok(())
}

fn convex_hull_2d(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() <= 1e-12 && (a[1] - b[1]).abs() <= 1e-12);
    if pts.len() <= 2 {
        return pts;
    }
    let mut hull: Vec<[f64; 2]> = Vec::with_capacity(pts.len() * 2);
    for &p in &pts {
        while hull.len() >= 2 && turn2d(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    let lower = hull.len();
    for &p in pts.iter().rev().skip(1) {
        while hull.len() > lower && turn2d(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    hull.pop();
    hull
}

#[inline]
fn pack_edge_u32(a: u32, b: u32) -> u64 {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    (u64::from(lo) << 32) | u64::from(hi)
}

#[inline]
fn simple_tri_corners_from_pos(p: [[f32; 3]; 3]) -> Result<[usize; 3], ModelError> {
    let origin = p[0];
    let d1 = sub(p[1], origin);
    let d2 = sub(p[2], origin);
    let mut normal = cross(d1, d2);
    let length = dot(normal, normal).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(invalid("degenerate polygon"));
    }
    normal = normal.map(|x| x / length);
    let extent = dot(d1, d1).sqrt().max(dot(d2, d2).sqrt());
    let limit = extent.max(1e-20) * 1e-5;
    if dot(d1, normal).abs() > limit || dot(d2, normal).abs() > limit {
        return Err(unsupported("nonplanar polygon"));
    }
    let drop = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let q = [
        [p[0][axes[0]], p[0][axes[1]]],
        [p[1][axes[0]], p[1][axes[1]]],
        [p[2][axes[0]], p[2][axes[1]]],
    ];
    let area = (f64::from(q[1][0]) - f64::from(q[0][0]))
        * (f64::from(q[2][1]) - f64::from(q[0][1]))
        - (f64::from(q[1][1]) - f64::from(q[0][1])) * (f64::from(q[2][0]) - f64::from(q[0][0]));
    if area == 0. {
        return Err(invalid("zero polygon area"));
    }
    if q[0] == q[1] || q[1] == q[2] || q[2] == q[0] {
        return Err(invalid("zero-length profile edge"));
    }
    let o = crate::validation::orient(q[0], q[1], q[2]);
    if o == 0 {
        return Err(invalid("profile loop has a degenerate extreme corner"));
    }
    if area > 0. {
        if o <= 0 {
            return Err(invalid("degenerate final profile triangle"));
        }
        Ok([0, 1, 2])
    } else {
        if o >= 0 {
            return Err(invalid("degenerate final profile triangle"));
        }
        Ok([2, 0, 1])
    }
}

#[derive(Clone, Copy, Default)]
struct FaceGeom {
    normal: [f64; 3],
    area: f64,
    centroid: [f64; 3],
    corner_start: u32,
    corner_len: u16,
    tri_start: u32,
    tri_len: u16,
    hole_edge_start: u32,
    hole_edge_len: u16,
    material: u32,
}

struct SmartMeshGeom {
    v_pos_f32: Vec<[f32; 3]>,
    v_pos_f64: Vec<[f64; 3]>,
    geoms: Vec<FaceGeom>,
    face_corners: Vec<u32>,
    face_tris: Vec<[usize; 3]>,
    tri_world_areas: Vec<f64>,
    hole_edges: Vec<[u32; 2]>,
}

impl SmartMeshGeom {
    #[inline]
    fn corners(&self, idx: usize) -> &[u32] {
        let g = &self.geoms[idx];
        let s = g.corner_start as usize;
        &self.face_corners[s..s + g.corner_len as usize]
    }

    #[inline]
    fn tris(&self, idx: usize) -> &[[usize; 3]] {
        let g = &self.geoms[idx];
        let s = g.tri_start as usize;
        &self.face_tris[s..s + g.tri_len as usize]
    }

    #[inline]
    fn tri_areas(&self, idx: usize) -> &[f64] {
        let g = &self.geoms[idx];
        let s = g.tri_start as usize;
        &self.tri_world_areas[s..s + g.tri_len as usize]
    }

    #[inline]
    fn for_each_face_edge(&self, idx: usize, mut cb: impl FnMut(u32, u32)) {
        let g = &self.geoms[idx];
        if g.hole_edge_len == 0 {
            let cs = self.corners(idx);
            let n = cs.len();
            for i in 0..n {
                let j = if i + 1 == n { 0 } else { i + 1 };
                cb(cs[i], cs[j]);
            }
        } else {
            let s = g.hole_edge_start as usize;
            for &[a, b] in &self.hole_edges[s..s + g.hole_edge_len as usize] {
                cb(a, b);
            }
        }
    }
}

struct ProjectedChart {
    faces: Vec<FaceId>,
    face_indices: Vec<usize>,
    corner_uvs: Vec<[f64; 2]>,
    corner_offsets: Vec<u32>,
    width: f64,
    height: f64,
    first_face: FaceId,
}

type ChartBasis = ([f64; 3], [f64; 3], [f64; 3]);

enum FaceIdxMap<'a> {
    Dense(Vec<u32>),
    Binary(&'a [FaceId]),
}

impl<'a> FaceIdxMap<'a> {
    fn new(sorted_faces: &'a [FaceId]) -> Self {
        let max_fid = sorted_faces.last().map_or(0, |id| id.0);
        let limit = (sorted_faces.len() as u64)
            .saturating_mul(4)
            .saturating_add(256);
        if max_fid <= limit && max_fid < 1_000_000 {
            let mut dense = vec![u32::MAX; max_fid as usize + 1];
            for (idx, &fid) in sorted_faces.iter().enumerate() {
                dense[fid.0 as usize] = idx as u32;
            }
            Self::Dense(dense)
        } else {
            Self::Binary(sorted_faces)
        }
    }

    #[inline]
    fn get(&self, fid: FaceId) -> Option<usize> {
        match self {
            Self::Dense(v) => v
                .get(fid.0 as usize)
                .copied()
                .filter(|&idx| idx != u32::MAX)
                .map(|idx| idx as usize),
            Self::Binary(slice) => slice.binary_search(&fid).ok(),
        }
    }
}

fn project_chart_basis(
    geom: &SmartMeshGeom,
    chart_faces: &[usize],
) -> Result<ChartBasis, ModelError> {
    let mut n_sum = [0.0_f64; 3];
    for &idx in chart_faces {
        let g = &geom.geoms[idx];
        for (acc, &nk) in n_sum.iter_mut().zip(g.normal.iter()) {
            *acc += nk * g.area;
        }
    }
    let chart_n = unit(n_sum)?;

    // Choose tangent U aligned to the longest projected edge in the chart for neat axis-alignment.
    let mut best_edge: Option<(f64, u64, [f64; 3])> = None;
    for &idx in chart_faces {
        geom.for_each_face_edge(idx, |va, vb| {
            let (lo, hi) = if va <= vb { (va, vb) } else { (vb, va) };
            let ek = (u64::from(lo) << 32) | u64::from(hi);
            let d = sub(geom.v_pos_f32[hi as usize], geom.v_pos_f32[lo as usize]);
            let d_n = dot(d, chart_n);
            let proj = [
                d[0] - chart_n[0] * d_n,
                d[1] - chart_n[1] * d_n,
                d[2] - chart_n[2] * d_n,
            ];
            let len_sq = dot(proj, proj);
            if len_sq > 1e-20 {
                let replace = match best_edge {
                    None => true,
                    Some((best_sq, best_k, _)) => {
                        len_sq > best_sq * (1.0 + 1e-9)
                            || ((len_sq - best_sq).abs() <= best_sq * 1e-9 && ek < best_k)
                    }
                };
                if replace {
                    best_edge = Some((len_sq, ek, proj));
                }
            }
        });
    }
    let u_axis = if let Some((_, _, proj)) = best_edge {
        unit(proj)?
    } else {
        let fallback = if chart_n[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let d_n = dot(fallback, chart_n);
        unit([
            fallback[0] - chart_n[0] * d_n,
            fallback[1] - chart_n[1] * d_n,
            fallback[2] - chart_n[2] * d_n,
        ])?
    };
    let v_axis = unit(cross(chart_n, u_axis))?;
    Ok((chart_n, u_axis, v_axis))
}

fn has_chart_internal_overlap(projected_tris: &[(usize, [[f64; 2]; 3])]) -> bool {
    let n = projected_tris.len();
    if n < 2 {
        return false;
    }
    let mut tris = Vec::with_capacity(n);
    let mut gmin = [f64::INFINITY; 2];
    let mut gmax = [f64::NEG_INFINITY; 2];
    for &(_, t) in projected_tris {
        let ut = UvTri2d::new(t);
        gmin[0] = gmin[0].min(ut.lo[0]);
        gmin[1] = gmin[1].min(ut.lo[1]);
        gmax[0] = gmax[0].max(ut.hi[0]);
        gmax[1] = gmax[1].max(ut.hi[1]);
        tris.push(ut);
    }
    if n <= 32 {
        for i in 0..n {
            let fi = projected_tris[i].0;
            let ti = &tris[i];
            for j in (i + 1)..n {
                if fi != projected_tris[j].0 && uv_tris_overlap(ti, &tris[j]) {
                    return true;
                }
            }
        }
        return false;
    }
    let grid_n = (n as f64).sqrt().ceil().clamp(8.0, 64.0) as usize;
    let max_idx = grid_n - 1;
    let span_u = gmax[0] - gmin[0];
    let span_v = gmax[1] - gmin[1];
    let inv_u = if span_u.is_finite() && span_u > 0.0 {
        let ic = (grid_n as f64) / span_u;
        if ic.is_finite() && ic > 0.0 { ic } else { 0.0 }
    } else {
        0.0
    };
    let inv_v = if span_v.is_finite() && span_v > 0.0 {
        let ic = (grid_n as f64) / span_v;
        if ic.is_finite() && ic > 0.0 { ic } else { 0.0 }
    } else {
        0.0
    };
    let num_cells = grid_n * grid_n;
    let mut cell_counts = vec![0u32; num_cells];
    let mut bounds_cache: Vec<(usize, usize, usize, usize, bool)> = Vec::with_capacity(n);
    let mut overflow: Vec<u32> = Vec::new();
    for (i, ti) in tris.iter().enumerate() {
        let x0 = grid_coord_2d(ti.lo[0], gmin[0], inv_u, max_idx);
        let x1 = grid_coord_2d(ti.hi[0], gmin[0], inv_u, max_idx).max(x0);
        let y0 = grid_coord_2d(ti.lo[1], gmin[1], inv_v, max_idx);
        let y1 = grid_coord_2d(ti.hi[1], gmin[1], inv_v, max_idx).max(y0);
        let is_overflow = (x1 - x0 + 1) * (y1 - y0 + 1) > 64;
        bounds_cache.push((x0, x1, y0, y1, is_overflow));
        if is_overflow {
            overflow.push(i as u32);
        } else {
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    cell_counts[row + gx] += 1;
                }
            }
        }
    }
    let mut cell_offsets = vec![0u32; num_cells + 1];
    let mut total_entries = 0u32;
    for c in 0..num_cells {
        cell_offsets[c] = total_entries;
        total_entries += cell_counts[c];
    }
    cell_offsets[num_cells] = total_entries;
    let mut cell_items = vec![0u32; total_entries as usize];
    let mut cursor = cell_offsets[..num_cells].to_vec();
    for (i, &(x0, x1, y0, y1, is_overflow)) in bounds_cache.iter().enumerate() {
        if !is_overflow {
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    let c = row + gx;
                    cell_items[cursor[c] as usize] = i as u32;
                    cursor[c] += 1;
                }
            }
        }
    }

    let mut seen: Vec<u32> = vec![0; n];
    for i in 0..n {
        let fi = projected_tris[i].0;
        let ti = &tris[i];
        let (x0, x1, y0, y1, is_overflow) = bounds_cache[i];
        if is_overflow {
            for j in 0..i {
                if projected_tris[j].0 != fi && uv_tris_overlap(&tris[j], ti) {
                    return true;
                }
            }
        } else {
            let stamp = (i as u32) + 1;
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    let c = row + gx;
                    let start = cell_offsets[c] as usize;
                    let end = cell_offsets[c + 1] as usize;
                    for &ju in &cell_items[start..end] {
                        let j = ju as usize;
                        if j >= i {
                            break;
                        }
                        if seen[j] == stamp {
                            continue;
                        }
                        seen[j] = stamp;
                        if projected_tris[j].0 != fi && uv_tris_overlap(&tris[j], ti) {
                            return true;
                        }
                    }
                }
            }
            for &ju in &overflow {
                let j = ju as usize;
                if j >= i {
                    break;
                }
                if projected_tris[j].0 != fi && uv_tris_overlap(&tris[j], ti) {
                    return true;
                }
            }
        }
    }
    false
}

fn try_project_chart(
    geom: &SmartMeshGeom,
    chart_faces: &[usize],
    sorted_faces: &[FaceId],
) -> Result<Option<ProjectedChart>, ModelError> {
    let Ok((chart_n, u_axis, v_axis)) = project_chart_basis(geom, chart_faces) else {
        return Ok(None);
    };
    if chart_faces
        .iter()
        .any(|&idx| dot(geom.geoms[idx].normal, chart_n) < 0.25)
    {
        return Ok(None);
    }

    let mut flat_uvs: Vec<[f64; 2]> = Vec::with_capacity(chart_faces.len() * 4);
    let mut raw_meta: Vec<(usize, u32, u16)> = Vec::with_capacity(chart_faces.len());
    let mut projected_tris: Vec<(usize, [[f64; 2]; 3])> = Vec::with_capacity(chart_faces.len() * 2);
    let mut total_world_area = 0.0_f64;
    let mut total_uv_area = 0.0_f64;

    for &idx in chart_faces {
        let cs = geom.corners(idx);
        let uv_start = flat_uvs.len();
        for &vi in cs {
            let p = geom.v_pos_f64[vi as usize];
            flat_uvs.push([dot(p, u_axis), dot(p, v_axis)]);
        }
        let uvs = &flat_uvs[uv_start..];
        let tris = geom.tris(idx);
        let areas = geom.tri_areas(idx);
        for (ti, &tri) in tris.iter().enumerate() {
            let t2 = [uvs[tri[0]], uvs[tri[1]], uvs[tri[2]]];
            let signed_area = turn2d(t2[0], t2[1], t2[2]) * 0.5;
            let world_area = areas[ti];
            if !signed_area.is_finite() || signed_area <= world_area * 1e-12 {
                return Ok(None);
            }
            total_world_area += world_area;
            total_uv_area += signed_area;
            projected_tris.push((idx, t2));
        }
        raw_meta.push((idx, uv_start as u32, cs.len() as u16));
    }

    // Zero-overlap check across distinct faces inside the same chart.
    if chart_faces.len() > 1 && has_chart_internal_overlap(&projected_tris) {
        return Ok(None);
    }

    if total_uv_area <= 0.0 || !total_uv_area.is_finite() {
        return Ok(None);
    }
    // Sort by dense face index (= ascending FaceId) to match BTreeMap iteration order bit-for-bit.
    raw_meta.sort_unstable_by_key(|&(idx, _, _)| idx);

    let area_fix = (total_world_area / total_uv_area).sqrt();
    let mut corner_uvs = Vec::with_capacity(flat_uvs.len());
    let mut corner_offsets = Vec::with_capacity(raw_meta.len() + 1);
    let mut faces = Vec::with_capacity(raw_meta.len());
    let mut face_indices = Vec::with_capacity(raw_meta.len());
    corner_offsets.push(0u32);
    for &(idx, start, len) in &raw_meta {
        faces.push(sorted_faces[idx]);
        face_indices.push(idx);
        let s = start as usize;
        for &p in &flat_uvs[s..s + len as usize] {
            corner_uvs.push([p[0] * area_fix, p[1] * area_fix]);
        }
        corner_offsets.push(corner_uvs.len() as u32);
    }

    // Orient chart via minimum-area bounding box (testing canonical 0/90 deg + convex hull edges).
    let hull = convex_hull_2d(&corner_uvs);
    let mut candidate_angles = Vec::with_capacity(hull.len() + 2);
    candidate_angles.push(0.0_f64);
    candidate_angles.push(std::f64::consts::FRAC_PI_2);
    for i in 0..hull.len() {
        let a = hull[i];
        let b = hull[(i + 1) % hull.len()];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        if dx * dx + dy * dy > 1e-20 {
            candidate_angles.push(dy.atan2(dx));
        }
    }
    let mut best_angle = 0.0_f64;
    let mut best_metric = (f64::INFINITY, f64::INFINITY);
    for angle in candidate_angles {
        let (s, c) = angle.sin_cos();
        let (mut min_u, mut max_u) = (f64::INFINITY, f64::NEG_INFINITY);
        let (mut min_v, mut max_v) = (f64::INFINITY, f64::NEG_INFINITY);
        for &[u, v] in &hull {
            let ru = u * c + v * s;
            let rv = -u * s + v * c;
            min_u = min_u.min(ru);
            max_u = max_u.max(ru);
            min_v = min_v.min(rv);
            max_v = max_v.max(rv);
        }
        let w = max_u - min_u;
        let h = max_v - min_v;
        let area = w * h;
        let max_dim = w.max(h);
        if area < best_metric.0 * (1.0 - 1e-9)
            || ((area - best_metric.0).abs() <= best_metric.0 * 1e-9 && max_dim < best_metric.1)
        {
            best_metric = (area, max_dim);
            best_angle = angle;
        }
    }

    let (s, c) = best_angle.sin_cos();
    let (mut min_u, mut max_u) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut min_v, mut max_v) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &mut corner_uvs {
        let ru = p[0] * c + p[1] * s;
        let rv = -p[0] * s + p[1] * c;
        p[0] = ru;
        p[1] = rv;
        min_u = min_u.min(ru);
        max_u = max_u.max(ru);
        min_v = min_v.min(rv);
        max_v = max_v.max(rv);
    }
    let mut width = max_u - min_u;
    let mut height = max_v - min_v;
    for p in &mut corner_uvs {
        p[0] -= min_u;
        p[1] -= min_v;
    }
    // Normalize to landscape (width >= height) via orientation-preserving +90 deg CCW rotation.
    if height > width {
        for p in &mut corner_uvs {
            let u = p[0];
            let v = p[1];
            p[0] = height - v;
            p[1] = u;
        }
        std::mem::swap(&mut width, &mut height);
    }

    let first_face = faces[0];
    Ok(Some(ProjectedChart {
        faces,
        face_indices,
        corner_uvs,
        corner_offsets,
        width: width.max(1e-12),
        height: height.max(1e-12),
        first_face,
    }))
}

fn project_chart_or_split(
    geom: &SmartMeshGeom,
    chart_faces: Vec<usize>,
    sorted_faces: &[FaceId],
    out: &mut Vec<ProjectedChart>,
) -> Result<(), ModelError> {
    if let Some(chart) = try_project_chart(geom, &chart_faces, sorted_faces)? {
        out.push(chart);
        return Ok(());
    }
    if chart_faces.len() == 1 {
        return Err(invalid("degenerate face cannot be UV unwrapped"));
    }

    // Try splitting by strict coplanarity first (in ascending FaceId order).
    let mut rem = chart_faces.clone();
    rem.sort_unstable();
    let mut taken = vec![false; rem.len()];
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in 0..rem.len() {
        if taken[i] {
            continue;
        }
        taken[i] = true;
        let seed = rem[i];
        let n_seed = geom.geoms[seed].normal;
        let mut group = vec![seed];
        for j in (i + 1)..rem.len() {
            if !taken[j] && dot(n_seed, geom.geoms[rem[j]].normal) >= 1.0 - 1e-4 {
                taken[j] = true;
                group.push(rem[j]);
            }
        }
        groups.push(group);
    }

    if groups.len() > 1 {
        for g in groups {
            project_chart_or_split(geom, g, sorted_faces, out)?;
        }
        return Ok(());
    }

    // Otherwise split along longest centroid spread axis.
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &idx in &chart_faces {
        let c = geom.geoms[idx].centroid;
        for k in 0..3 {
            lo[k] = lo[k].min(c[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let axis = (0..3)
        .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
        .unwrap();
    let mut sorted = chart_faces;
    sorted.sort_by(|&a, &b| {
        geom.geoms[a].centroid[axis]
            .total_cmp(&geom.geoms[b].centroid[axis])
            .then(a.cmp(&b))
    });
    let mid = sorted.len() / 2;
    let right = sorted.split_off(mid);
    project_chart_or_split(geom, sorted, sorted_faces, out)?;
    project_chart_or_split(geom, right, sorted_faces, out)?;
    Ok(())
}

struct PackedPlacement {
    x: f64,
    y: f64,
    rotated: bool,
}

#[derive(Default)]
struct SkylineScratch {
    skyline: Vec<(f64, f64, f64)>,
    merged: Vec<(f64, f64, f64)>,
}

#[inline]
fn push_sky_seg(
    merged: &mut Vec<(f64, f64, f64)>,
    min_y: &mut f64,
    used_area: &mut f64,
    x0: f64,
    x1: f64,
    y: f64,
) {
    let w = x1 - x0;
    if w <= 1e-12 {
        return;
    }
    if y < *min_y {
        *min_y = y;
    }
    *used_area += w * y;
    if let Some(last) = merged.last_mut()
        && (last.2 - y).abs() <= 1e-12
    {
        last.1 = x1;
    } else {
        merged.push((x0, x1, y));
    }
}

fn pack_skyline_core(
    chart_dims: &[(f64, f64)],
    suffix_area: &[f64],
    suffix_perim: &[f64],
    scale: f64,
    margin: f64,
    scratch: &mut SkylineScratch,
    mut out: Option<&mut Vec<PackedPlacement>>,
) -> bool {
    let n = chart_dims.len();
    let s_sq = scale * scale;
    let s_m = scale * margin;
    let m_sq = margin * margin;
    let area_eps = 1.0 + (n as f64) * 1e-8;

    scratch.skyline.clear();
    scratch.skyline.push((0.0, 1.0, 0.0));
    let mut min_sky_y = 0.0_f64;
    if let Some(placements) = out.as_deref_mut() {
        placements.clear();
        placements.reserve(n);
    }

    for (ci, &(cw, ch)) in chart_dims.iter().enumerate() {
        let rw0 = cw * scale + margin;
        let rh0 = ch * scale + margin;
        let orientations = [(rw0, rh0, false), (rh0, rw0, true)];
        let mut best: Option<(f64, f64, f64, f64, bool)> = None;
        let mut max_top = 1.0_f64;
        for &(pw, ph, rot) in &orientations {
            if pw > 1.0 || ph > 1.0 || min_sky_y + ph > max_top {
                if (rw0 - rh0).abs() <= 1e-12 {
                    break;
                }
                continue;
            }
            let sky = &scratch.skyline;
            for i in 0..sky.len() {
                let (x, sx1_0, sy_0) = sky[i];
                if x + pw > 1.0 {
                    break;
                }
                let x_end = x + pw;
                let mut y = 0.0_f64;
                let mut pruned = false;
                if x < x_end - 1e-12 {
                    if sx1_0 > x + 1e-12 {
                        y = sy_0;
                        if y + ph > max_top {
                            continue;
                        }
                    }
                    for &(sx0, sx1, sy) in &sky[i + 1..] {
                        if sx0 >= x_end - 1e-12 {
                            break;
                        }
                        if sx1 > x + 1e-12 {
                            y = y.max(sy);
                            if y + ph > max_top {
                                pruned = true;
                                break;
                            }
                        }
                    }
                }
                if pruned {
                    continue;
                }
                let top = y + ph;
                if top <= 1.0 {
                    let better = match best {
                        None => true,
                        Some((bt, by, bx, _, _)) => {
                            top < bt - 1e-12
                                || ((top - bt).abs() <= 1e-12 && y < by - 1e-12)
                                || ((top - bt).abs() <= 1e-12
                                    && (y - by).abs() <= 1e-12
                                    && x < bx - 1e-12)
                        }
                    };
                    if better {
                        best = Some((top, y, x, pw, rot));
                        max_top = (top + 2e-12).min(1.0);
                    }
                }
            }
            if (rw0 - rh0).abs() <= 1e-12 {
                break;
            }
        }
        let Some((top, y, x, pw, rot)) = best else {
            return false;
        };
        if let Some(placements) = out.as_deref_mut() {
            placements.push(PackedPlacement { x, y, rotated: rot });
        }

        let x_end = (x + pw).min(1.0);
        scratch.merged.clear();
        let mut next_min_y = f64::INFINITY;
        let mut sky_used_area = 0.0_f64;
        let mut inserted = false;
        for &(sx0, sx1, sy) in &scratch.skyline {
            if sx1 <= x + 1e-12 {
                push_sky_seg(
                    &mut scratch.merged,
                    &mut next_min_y,
                    &mut sky_used_area,
                    sx0,
                    sx1,
                    sy,
                );
            } else if sx0 >= x_end - 1e-12 {
                if !inserted {
                    push_sky_seg(
                        &mut scratch.merged,
                        &mut next_min_y,
                        &mut sky_used_area,
                        x,
                        x_end,
                        top,
                    );
                    inserted = true;
                }
                push_sky_seg(
                    &mut scratch.merged,
                    &mut next_min_y,
                    &mut sky_used_area,
                    sx0,
                    sx1,
                    sy,
                );
            } else {
                if sx0 < x - 1e-12 {
                    push_sky_seg(
                        &mut scratch.merged,
                        &mut next_min_y,
                        &mut sky_used_area,
                        sx0,
                        x,
                        sy,
                    );
                }
                if !inserted {
                    push_sky_seg(
                        &mut scratch.merged,
                        &mut next_min_y,
                        &mut sky_used_area,
                        x,
                        x_end,
                        top,
                    );
                    inserted = true;
                }
                if sx1 > x_end + 1e-12 {
                    push_sky_seg(
                        &mut scratch.merged,
                        &mut next_min_y,
                        &mut sky_used_area,
                        x_end,
                        sx1,
                        sy,
                    );
                }
            }
        }
        if !inserted {
            push_sky_seg(
                &mut scratch.merged,
                &mut next_min_y,
                &mut sky_used_area,
                x,
                x_end,
                top,
            );
        }
        // Mathematically impossible for remaining charts to fit if area under skyline +
        // remaining padded chart areas exceeds tile area 1.0 (bit-exact bool early-out).
        let rem_idx = ci + 1;
        if rem_idx < n {
            let rem_count = (n - rem_idx) as f64;
            let rem_needed =
                s_sq * suffix_area[rem_idx] + s_m * suffix_perim[rem_idx] + rem_count * m_sq;
            if sky_used_area + rem_needed > area_eps {
                return false;
            }
        }
        min_sky_y = if next_min_y.is_finite() {
            next_min_y
        } else {
            0.0
        };
        std::mem::swap(&mut scratch.skyline, &mut scratch.merged);
    }
    true
}

fn pack_skyline(
    chart_dims: &[(f64, f64)],
    suffix_area: &[f64],
    suffix_perim: &[f64],
    scale: f64,
    margin: f64,
    scratch: &mut SkylineScratch,
) -> Option<Vec<PackedPlacement>> {
    let mut placements = Vec::with_capacity(chart_dims.len());
    if pack_skyline_core(
        chart_dims,
        suffix_area,
        suffix_perim,
        scale,
        margin,
        scratch,
        Some(&mut placements),
    ) {
        Some(placements)
    } else {
        None
    }
}

fn count_uv_overlaps(tris: &[[[f64; 2]; 3]]) -> usize {
    let n = tris.len();
    if n < 2 {
        return 0;
    }
    let mut uv_tris = Vec::with_capacity(n);
    let mut gmin = [f64::INFINITY; 2];
    let mut gmax = [f64::NEG_INFINITY; 2];
    for &t in tris {
        let ut = UvTri2d::new(t);
        gmin[0] = gmin[0].min(ut.lo[0]);
        gmin[1] = gmin[1].min(ut.lo[1]);
        gmax[0] = gmax[0].max(ut.hi[0]);
        gmax[1] = gmax[1].max(ut.hi[1]);
        uv_tris.push(ut);
    }
    if n <= 32 {
        let mut overlaps = 0usize;
        for i in 0..n {
            for j in (i + 1)..n {
                if uv_tris_overlap(&uv_tris[i], &uv_tris[j]) {
                    overlaps += 1;
                }
            }
        }
        return overlaps;
    }

    let grid_n = (n as f64).sqrt().ceil().clamp(16.0, 128.0) as usize;
    let max_idx = grid_n - 1;
    let span_u = gmax[0] - gmin[0];
    let span_v = gmax[1] - gmin[1];
    let inv_u = if span_u.is_finite() && span_u > 0.0 {
        let ic = (grid_n as f64) / span_u;
        if ic.is_finite() && ic > 0.0 { ic } else { 0.0 }
    } else {
        0.0
    };
    let inv_v = if span_v.is_finite() && span_v > 0.0 {
        let ic = (grid_n as f64) / span_v;
        if ic.is_finite() && ic > 0.0 { ic } else { 0.0 }
    } else {
        0.0
    };

    let num_cells = grid_n * grid_n;
    let mut cell_counts = vec![0u32; num_cells];
    let mut bounds_cache: Vec<(usize, usize, usize, usize, bool)> = Vec::with_capacity(n);
    let mut overflow: Vec<u32> = Vec::new();
    for (i, ti) in uv_tris.iter().enumerate() {
        let x0 = grid_coord_2d(ti.lo[0], gmin[0], inv_u, max_idx);
        let x1 = grid_coord_2d(ti.hi[0], gmin[0], inv_u, max_idx).max(x0);
        let y0 = grid_coord_2d(ti.lo[1], gmin[1], inv_v, max_idx);
        let y1 = grid_coord_2d(ti.hi[1], gmin[1], inv_v, max_idx).max(y0);
        let is_overflow = (x1 - x0 + 1) * (y1 - y0 + 1) > 64;
        bounds_cache.push((x0, x1, y0, y1, is_overflow));
        if is_overflow {
            overflow.push(i as u32);
        } else {
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    cell_counts[row + gx] += 1;
                }
            }
        }
    }
    let mut cell_offsets = vec![0u32; num_cells + 1];
    let mut total_entries = 0u32;
    for c in 0..num_cells {
        cell_offsets[c] = total_entries;
        total_entries += cell_counts[c];
    }
    cell_offsets[num_cells] = total_entries;
    let mut cell_items = vec![0u32; total_entries as usize];
    let mut cursor = cell_offsets[..num_cells].to_vec();
    for (i, &(x0, x1, y0, y1, is_overflow)) in bounds_cache.iter().enumerate() {
        if !is_overflow {
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    let c = row + gx;
                    cell_items[cursor[c] as usize] = i as u32;
                    cursor[c] += 1;
                }
            }
        }
    }

    let mut seen: Vec<u32> = vec![0; n];
    let mut overlaps = 0usize;

    for i in 0..n {
        let ti = &uv_tris[i];
        let (x0, x1, y0, y1, is_overflow) = bounds_cache[i];
        if is_overflow {
            for tj in uv_tris.iter().take(i) {
                if uv_tris_overlap(tj, ti) {
                    overlaps += 1;
                }
            }
        } else {
            let stamp = (i as u32) + 1;
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    let c = row + gx;
                    let start = cell_offsets[c] as usize;
                    let end = cell_offsets[c + 1] as usize;
                    for &ju in &cell_items[start..end] {
                        let j = ju as usize;
                        if j >= i {
                            break;
                        }
                        if seen[j] == stamp {
                            continue;
                        }
                        seen[j] = stamp;
                        if uv_tris_overlap(&uv_tris[j], ti) {
                            overlaps += 1;
                        }
                    }
                }
            }
            for &ju in &overflow {
                let j = ju as usize;
                if j >= i {
                    break;
                }
                if uv_tris_overlap(&uv_tris[j], ti) {
                    overlaps += 1;
                }
            }
        }
    }
    overlaps
}

fn chart_aabbs_strictly_disjoint(aabbs: &[([f64; 2], [f64; 2])]) -> bool {
    let n = aabbs.len();
    if n < 2 {
        return true;
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_unstable_by(|&a, &b| aabbs[a].0[0].total_cmp(&aabbs[b].0[0]).then(a.cmp(&b)));
    for i in 0..n {
        let (lo_a, hi_a) = aabbs[order[i]];
        for &jb in &order[i + 1..] {
            let (lo_b, hi_b) = aabbs[jb];
            if lo_b[0] >= hi_a[0] {
                break;
            }
            if !(hi_a[1] <= lo_b[1] || hi_b[1] <= lo_a[1]) {
                return false;
            }
        }
    }
    true
}

/// Deterministic smart UV unwrap and skyline-shelf packing into `[0, 1]^2`.
/// Clusters faces by material and dihedral angle with guaranteed zero internal
/// overlap, aligns islands via minimum-area bounding box, marks exact island
/// boundary seams, and binary-searches for maximum uniform scale.
pub fn smart_unwrap_and_pack(
    mesh: &mut PolyMesh,
    faces: &[FaceId],
    options: &SmartUvOptions,
) -> Result<SmartUvReport, ModelError> {
    if faces.is_empty() {
        return Err(invalid("smart UV unwrap requires nonempty unique faces"));
    }
    let faces_are_sorted = faces.windows(2).all(|w| w[0] < w[1]);
    let sorted_faces = if faces_are_sorted {
        faces.to_vec()
    } else {
        let mut s = faces.to_vec();
        s.sort_unstable();
        if s.windows(2).any(|w| w[0] == w[1]) {
            return Err(invalid("smart UV unwrap requires nonempty unique faces"));
        }
        s
    };
    if !options.angle_limit_deg.is_finite() || !(1.0..=89.0).contains(&options.angle_limit_deg) {
        return Err(invalid("angle_limit_deg must be finite in 1..=89"));
    }
    if !options.margin.is_finite() || !(0.0..=0.25).contains(&options.margin) {
        return Err(invalid("margin must be finite in 0..=0.25"));
    }
    if !(64..=16384).contains(&options.texture_size) {
        return Err(invalid("texture_size must be in 64..=16384"));
    }
    if options
        .texel_density
        .is_some_and(|td| !td.is_finite() || td <= 0.0)
    {
        return Err(invalid("texel_density must be positive and finite"));
    }

    let face_count = sorted_faces.len();
    let all_mesh_faces = face_count == mesh.faces.len();
    let face_idx_map = FaceIdxMap::new(&sorted_faces);
    let v_lookup = crate::fast_hash::VertexLookup::from_vertices(&mesh.vertices);
    let v_pos_f32: Vec<[f32; 3]> = mesh.vertices.values().copied().collect();
    let v_pos_f64: Vec<[f64; 3]> = v_pos_f32.iter().map(|p| p.map(f64::from)).collect();

    let mut geoms: Vec<FaceGeom> = vec![FaceGeom::default(); face_count];
    let mut face_corners: Vec<u32> = Vec::with_capacity(face_count * 3);
    let mut face_tris: Vec<[usize; 3]> = Vec::with_capacity(face_count * 2);
    let mut tri_world_areas: Vec<f64> = Vec::with_capacity(face_count * 2);
    let mut hole_edges: Vec<[u32; 2]> = Vec::new();
    let mut edge_face_pairs: Vec<(u64, u32)> = Vec::with_capacity(face_count * 4);

    let mut process_face = |idx: usize, f: &PolyFace| -> Result<(), ModelError> {
        let corner_start = face_corners.len() as u32;
        let corner_len = f.vertices.len();
        let mut centroid = [0.0_f64; 3];
        for &v in &f.vertices {
            let vi = v_lookup
                .get(v)
                .ok_or_else(|| invalid("missing face vertex"))?;
            face_corners.push(vi);
            let p = v_pos_f64[vi as usize];
            centroid[0] += p[0];
            centroid[1] += p[1];
            centroid[2] += p[2];
        }
        let inv_v = 1.0 / corner_len as f64;
        centroid[0] *= inv_v;
        centroid[1] *= inv_v;
        centroid[2] *= inv_v;

        let tri_start = face_tris.len() as u32;
        let cs = &face_corners[corner_start as usize..];
        let mut n_sum = [0.0_f64; 3];
        let mut area = 0.0_f64;
        if f.quad_diagonal.is_none()
            && f.hole_starts.is_empty()
            && f.hole_names.is_empty()
            && corner_len == 3
        {
            let p_raw = [
                v_pos_f32[cs[0] as usize],
                v_pos_f32[cs[1] as usize],
                v_pos_f32[cs[2] as usize],
            ];
            let t = simple_tri_corners_from_pos(p_raw)?;
            let p = [p_raw[t[0]], p_raw[t[1]], p_raw[t[2]]];
            let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let a = dot(c, c).sqrt() * 0.5;
            if !a.is_finite() || a <= 0.0 {
                return Err(invalid("smart UV unwrap requires nondegenerate faces"));
            }
            n_sum = c;
            area = a;
            face_tris.push(t);
            tri_world_areas.push(a);
        } else {
            let tris = face_triangles(mesh, f)?;
            for t in tris {
                let p = [
                    v_pos_f32[cs[t[0]] as usize],
                    v_pos_f32[cs[t[1]] as usize],
                    v_pos_f32[cs[t[2]] as usize],
                ];
                let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                let a = dot(c, c).sqrt() * 0.5;
                if !a.is_finite() || a <= 0.0 {
                    return Err(invalid("smart UV unwrap requires nondegenerate faces"));
                }
                n_sum[0] += c[0];
                n_sum[1] += c[1];
                n_sum[2] += c[2];
                area += a;
                face_tris.push(t);
                tri_world_areas.push(a);
            }
        }
        let n = unit(n_sum)?;
        let tri_len = (face_tris.len() as u32 - tri_start) as u16;

        let hole_edge_start = hole_edges.len() as u32;
        let hole_edge_len = if f.hole_starts.is_empty() && f.hole_names.is_empty() {
            if !(3..=64).contains(&corner_len) {
                return Err(unsupported("each profile boundary requires 3..64 corners"));
            }
            for i in 0..corner_len {
                let j = if i + 1 == corner_len { 0 } else { i + 1 };
                edge_face_pairs.push((pack_edge_u32(cs[i], cs[j]), idx as u32));
            }
            0u16
        } else {
            f.for_each_boundary_edge(|[va, vb]| {
                if let (Some(ia), Some(ib)) = (v_lookup.get(va), v_lookup.get(vb)) {
                    hole_edges.push([ia, ib]);
                    edge_face_pairs.push((pack_edge_u32(ia, ib), idx as u32));
                }
            })?;
            (hole_edges.len() as u32 - hole_edge_start) as u16
        };

        geoms[idx] = FaceGeom {
            normal: n,
            area,
            centroid,
            corner_start,
            corner_len: corner_len as u16,
            tri_start,
            tri_len,
            hole_edge_start,
            hole_edge_len,
            material: f.material,
        };
        Ok(())
    };

    if all_mesh_faces {
        for (idx, (&fid, f)) in mesh.faces.iter().enumerate() {
            if fid != sorted_faces[idx] {
                return Err(invalid("unknown selected face"));
            }
            process_face(idx, f)?;
        }
    } else {
        for &fid in faces {
            let f = mesh
                .faces
                .get(&fid)
                .ok_or_else(|| invalid("unknown selected face"))?;
            let idx = face_idx_map.get(fid).unwrap();
            process_face(idx, f)?;
        }
    }

    edge_face_pairs.sort_unstable_by_key(|x| x.0);

    // Build flat CSR adjacency list (sorted, deduplicated per face).
    let mut adj_pairs: Vec<(u32, u32)> = Vec::with_capacity(edge_face_pairs.len() / 2 + 1);
    let mut adj_deg = vec![0u32; face_count];
    {
        let mut i = 0usize;
        while i < edge_face_pairs.len() {
            let ek = edge_face_pairs[i].0;
            let start = i;
            i += 1;
            while i < edge_face_pairs.len() && edge_face_pairs[i].0 == ek {
                i += 1;
            }
            if i - start == 2 {
                let a = edge_face_pairs[start].1;
                let b = edge_face_pairs[start + 1].1;
                if a != b && geoms[a as usize].material == geoms[b as usize].material {
                    adj_pairs.push((a, b));
                    adj_deg[a as usize] += 1;
                    adj_deg[b as usize] += 1;
                }
            }
        }
    }
    let mut adj_offsets = vec![0u32; face_count + 1];
    let mut total_adj = 0u32;
    for i in 0..face_count {
        adj_offsets[i] = total_adj;
        total_adj += adj_deg[i];
    }
    adj_offsets[face_count] = total_adj;
    let mut adj_data = vec![0u32; total_adj as usize];
    let mut adj_cursor = adj_offsets[..face_count].to_vec();
    for (a, b) in adj_pairs {
        let ca = adj_cursor[a as usize] as usize;
        adj_data[ca] = b;
        adj_cursor[a as usize] += 1;
        let cb = adj_cursor[b as usize] as usize;
        adj_data[cb] = a;
        adj_cursor[b as usize] += 1;
    }
    let mut adj_lens = vec![0u32; face_count];
    for i in 0..face_count {
        let s = adj_offsets[i] as usize;
        let e = adj_offsets[i + 1] as usize;
        let slice = &mut adj_data[s..e];
        if slice.len() > 1 {
            slice.sort_unstable();
            let mut w = 1usize;
            for r in 1..slice.len() {
                if slice[r] != slice[w - 1] {
                    slice[w] = slice[r];
                    w += 1;
                }
            }
            adj_lens[i] = w as u32;
        } else {
            adj_lens[i] = slice.len() as u32;
        }
    }

    // Deterministic seed order: largest area first (tie-break by ascending FaceId = dense index).
    let mut seed_order: Vec<usize> = (0..face_count).collect();
    seed_order.sort_by(|&a, &b| geoms[b].area.total_cmp(&geoms[a].area).then(a.cmp(&b)));

    let cos_limit = f64::from(options.angle_limit_deg).to_radians().cos() + 1e-6;
    let mut assigned = vec![false; face_count];
    let mut in_chart = vec![0u32; face_count];
    let mut in_frontier = vec![false; face_count];
    let mut frontier = std::collections::BinaryHeap::<std::cmp::Reverse<usize>>::new();
    let mut chart_normals: Vec<[f64; 3]> = Vec::new();
    let mut raw_charts: Vec<Vec<usize>> = Vec::new();
    let mut chart_stamp = 0u32;

    for seed in seed_order {
        if assigned[seed] {
            continue;
        }
        assigned[seed] = true;
        chart_stamp += 1;
        in_chart[seed] = chart_stamp;
        let n_seed = geoms[seed].normal;
        let mat_seed = geoms[seed].material;
        let mut chart_faces = vec![seed];
        chart_normals.clear();
        chart_normals.push(n_seed);
        let mut min_dot_seed = 1.0_f64;
        let mut n_sum = [
            n_seed[0] * geoms[seed].area,
            n_seed[1] * geoms[seed].area,
            n_seed[2] * geoms[seed].area,
        ];
        let s_off = adj_offsets[seed] as usize;
        for &nb_u32 in &adj_data[s_off..s_off + adj_lens[seed] as usize] {
            let nb = nb_u32 as usize;
            if !assigned[nb] && !in_frontier[nb] {
                in_frontier[nb] = true;
                frontier.push(std::cmp::Reverse(nb));
            }
        }
        while let Some(std::cmp::Reverse(cand)) = frontier.pop() {
            in_frontier[cand] = false;
            if assigned[cand] {
                continue;
            }
            let cg = &geoms[cand];
            if cg.material != mat_seed {
                continue;
            }
            let dot_seed = dot(n_seed, cg.normal);
            if dot_seed < cos_limit {
                continue;
            }
            let c_off = adj_offsets[cand] as usize;
            let c_nbs = &adj_data[c_off..c_off + adj_lens[cand] as usize];
            let adjacent_ok = c_nbs.iter().any(|&nb_u32| {
                let nb = nb_u32 as usize;
                in_chart[nb] == chart_stamp && dot(geoms[nb].normal, cg.normal) >= cos_limit
            });
            if !adjacent_ok {
                continue;
            }
            let trial_sum = [
                n_sum[0] + cg.normal[0] * cg.area,
                n_sum[1] + cg.normal[1] * cg.area,
                n_sum[2] + cg.normal[2] * cg.area,
            ];
            let Ok(trial_n) = unit(trial_sum) else {
                continue;
            };
            if dot(cg.normal, trial_n) < 0.25 {
                continue;
            }
            let c_t = dot(n_seed, trial_n);
            let need_scan = if c_t > 0.0 {
                let c_s = min_dot_seed.min(1.0);
                let s_s = (1.0 - c_s * c_s).max(0.0).sqrt();
                let s_t = (1.0 - c_t * c_t).max(0.0).sqrt();
                c_s * c_t - s_s * s_t <= 0.26
            } else {
                true
            };
            if need_scan && chart_normals.iter().any(|&n| dot(n, trial_n) < 0.25) {
                continue;
            }
            assigned[cand] = true;
            in_chart[cand] = chart_stamp;
            chart_faces.push(cand);
            chart_normals.push(cg.normal);
            min_dot_seed = min_dot_seed.min(dot_seed);
            n_sum = trial_sum;
            for &nb_u32 in c_nbs {
                let nb = nb_u32 as usize;
                if !assigned[nb] && !in_frontier[nb] {
                    in_frontier[nb] = true;
                    frontier.push(std::cmp::Reverse(nb));
                }
            }
        }
        raw_charts.push(chart_faces);
    }

    let smart_geom = SmartMeshGeom {
        v_pos_f32,
        v_pos_f64,
        geoms,
        face_corners,
        face_tris,
        tri_world_areas,
        hole_edges,
    };

    // Parallelize chart projection with dynamic index claiming so large early charts
    // (from largest-area-first seed order) balance evenly across all worker threads.
    let workers = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .clamp(1, 8);
    let mut charts: Vec<ProjectedChart> = Vec::with_capacity(raw_charts.len());
    if workers > 1 && raw_charts.len() >= 16 && face_count >= 256 {
        let n_raw = raw_charts.len();
        let active_workers = workers.min(n_raw);
        let smart_ref = &smart_geom;
        let sorted_ref = sorted_faces.as_slice();
        let raw_slots: Vec<std::sync::Mutex<Option<Vec<usize>>>> = raw_charts
            .into_iter()
            .map(|v| std::sync::Mutex::new(Some(v)))
            .collect();
        let raw_slots_ref = raw_slots.as_slice();
        type ChartProjectResult = Result<Vec<ProjectedChart>, ModelError>;
        let out_slots: Vec<std::sync::Mutex<Option<ChartProjectResult>>> =
            (0..n_raw).map(|_| std::sync::Mutex::new(None)).collect();
        let out_slots_ref = out_slots.as_slice();
        let next_idx = std::sync::atomic::AtomicUsize::new(0);
        let next_idx_ref = &next_idx;

        let run_worker = || loop {
            let i = next_idx_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if i >= n_raw {
                break;
            }
            let raw = raw_slots_ref[i]
                .lock()
                .expect("raw chart slot poisoned")
                .take()
                .unwrap();
            let mut local = Vec::with_capacity(1);
            let res =
                project_chart_or_split(smart_ref, raw, sorted_ref, &mut local).map(|()| local);
            *out_slots_ref[i].lock().expect("out chart slot poisoned") = Some(res);
        };

        std::thread::scope(|scope| {
            for _ in 1..active_workers {
                scope.spawn(run_worker);
            }
            run_worker();
        });
        for slot in out_slots {
            let res = slot.into_inner().expect("out chart slot poisoned").unwrap();
            charts.extend(res?);
        }
    } else {
        for raw in raw_charts {
            project_chart_or_split(&smart_geom, raw, &sorted_faces, &mut charts)?;
        }
    }

    // Sort charts deterministically descending by height, then width, then first FaceId.
    charts.sort_by(|a, b| {
        b.height
            .total_cmp(&a.height)
            .then(b.width.total_cmp(&a.width))
            .then(a.first_face.cmp(&b.first_face))
    });

    let chart_dims: Vec<(f64, f64)> = charts.iter().map(|c| (c.width, c.height)).collect();
    let requested_margin = f64::from(options.margin);
    let mut suffix_area = vec![0.0_f64; chart_dims.len() + 1];
    let mut suffix_perim = vec![0.0_f64; chart_dims.len() + 1];
    let mut max_any_dim = 0.0_f64;
    for i in (0..chart_dims.len()).rev() {
        let (w, h) = chart_dims[i];
        suffix_area[i] = suffix_area[i + 1] + w * h;
        suffix_perim[i] = suffix_perim[i + 1] + (w + h);
        max_any_dim = max_any_dim.max(w.max(h));
    }
    let sum_bbox_area = suffix_area[0];
    let sum_perim = suffix_perim[0];
    if sum_bbox_area <= 0.0 || max_any_dim <= 0.0 || requested_margin >= 1.0 {
        return Err(invalid("degenerate UV charts or excessive margin"));
    }

    let chart_count_f = chart_dims.len() as f64;
    let area_eps = 1.0 + chart_count_f * 1e-8;
    let mut sky_scratch = SkylineScratch::default();
    let mut margin = requested_margin;
    let mut s_lo = 0.0_f64;
    for attempt in 0..8 {
        if attempt > 0 {
            if margin <= 1e-4 {
                break;
            }
            // High-chart organic meshes can exceed 1x1 area at coarse default margins
            // (e.g. 0.02 across 1000+ islands); deterministically step down the gutter.
            margin = (margin * 0.5).max(1e-4);
            let max_grid_margin = 0.35 / chart_count_f.sqrt().max(1.0);
            if attempt == 1 && max_grid_margin < margin {
                margin = max_grid_margin.max(1e-4);
            }
        }
        let mut s_hi = (1.0 / sum_bbox_area)
            .sqrt()
            .min((1.0 - margin) / max_any_dim);
        if !s_hi.is_finite() || s_hi <= 0.0 {
            continue;
        }
        let m_sq_area = chart_count_f * margin * margin;
        s_lo = 0.0;
        for _ in 0..32 {
            let mid = 0.5 * (s_lo + s_hi);
            let padded_area = sum_bbox_area * mid * mid + sum_perim * mid * margin + m_sq_area;
            let fits = if padded_area > area_eps {
                false
            } else {
                pack_skyline_core(
                    &chart_dims,
                    &suffix_area,
                    &suffix_perim,
                    mid,
                    margin,
                    &mut sky_scratch,
                    None,
                )
            };
            if fits {
                s_lo = mid;
            } else {
                s_hi = mid;
            }
        }
        if s_lo > 0.0 {
            break;
        }
    }
    if s_lo <= 0.0 {
        return Err(invalid(
            "unable to pack UV charts within tile with requested margin",
        ));
    }
    let half_m = margin * 0.5;
    let s_max = s_lo * (1.0 - 1e-6);
    let packed_scale = match options.texel_density {
        Some(td) => (f64::from(td) / f64::from(options.texture_size)).min(s_max),
        None => s_max,
    };
    let placements = pack_skyline(
        &chart_dims,
        &suffix_area,
        &suffix_perim,
        packed_scale,
        margin,
        &mut sky_scratch,
    )
    .or_else(|| {
        pack_skyline(
            &chart_dims,
            &suffix_area,
            &suffix_perim,
            s_lo,
            margin,
            &mut sky_scratch,
        )
    })
    .ok_or_else(|| invalid("skyline UV packing failed at computed scale"))?;

    // Write packed corner_uvs and record exact f32-rounded chart AABBs for overlap check.
    let mut chart_of: Vec<Option<usize>> = vec![None; face_count];
    let mut chart_aabbs: Vec<([f64; 2], [f64; 2])> = Vec::with_capacity(charts.len());
    let mut out_uvs_all: Vec<Vec<[f32; 2]>> = if all_mesh_faces {
        vec![Vec::new(); face_count]
    } else {
        Vec::new()
    };
    for (ci, (chart, place)) in charts.iter().zip(&placements).enumerate() {
        let mut clo = [f64::INFINITY; 2];
        let mut chi = [f64::NEG_INFINITY; 2];
        for (local_i, (&fid, &fidx)) in chart.faces.iter().zip(&chart.face_indices).enumerate() {
            chart_of[fidx] = Some(ci);
            let s = chart.corner_offsets[local_i] as usize;
            let e = chart.corner_offsets[local_i + 1] as usize;
            let src = &chart.corner_uvs[s..e];
            let mut out_uv = Vec::with_capacity(src.len());
            for &[u, v] in src {
                let (lu, lv) = if place.rotated {
                    (chart.height - v, u)
                } else {
                    (u, v)
                };
                let fu = (place.x + half_m + lu * packed_scale).clamp(0.0, 1.0) as f32;
                let fv = (place.y + half_m + lv * packed_scale).clamp(0.0, 1.0) as f32;
                if !fu.is_finite() || !fv.is_finite() {
                    return Err(invalid("nonfinite UV coordinate produced"));
                }
                let fu64 = f64::from(fu);
                let fv64 = f64::from(fv);
                clo[0] = clo[0].min(fu64);
                clo[1] = clo[1].min(fv64);
                chi[0] = chi[0].max(fu64);
                chi[1] = chi[1].max(fv64);
                out_uv.push([fu, fv]);
            }
            if all_mesh_faces {
                out_uvs_all[fidx] = out_uv;
            } else {
                mesh.faces.get_mut(&fid).unwrap().corner_uvs = out_uv;
            }
        }
        chart_aabbs.push((clo, chi));
    }
    if all_mesh_faces {
        for (f, uv) in mesh.faces.values_mut().zip(out_uvs_all) {
            f.corner_uvs = uv;
        }
    }

    // Mark exact chart-boundary seams and clear interior seams.
    let mut edge_seams =
        crate::fast_hash::map_with_capacity::<u64, bool>(edge_face_pairs.len() / 2 + 1);
    if all_mesh_faces {
        let mut i = 0usize;
        while i < edge_face_pairs.len() {
            let ek = edge_face_pairs[i].0;
            let start = i;
            i += 1;
            while i < edge_face_pairs.len() && edge_face_pairs[i].0 == ek {
                i += 1;
            }
            let is_seam = if i - start == 2 {
                let c0 = chart_of[edge_face_pairs[start].1 as usize];
                let c1 = chart_of[edge_face_pairs[start + 1].1 as usize];
                c0.is_none() || c0 != c1
            } else {
                true
            };
            edge_seams.insert(ek, is_seam);
        }
    } else {
        let mut touched_edges =
            crate::fast_hash::set_with_capacity::<u64>(edge_face_pairs.len() / 2 + 1);
        for &(ek, _) in &edge_face_pairs {
            touched_edges.insert(ek);
        }
        let mut incident_all: Vec<(u64, Option<usize>)> =
            Vec::with_capacity(touched_edges.len() * 2);
        for (&fid, f) in &mesh.faces {
            let owner = face_idx_map.get(fid).and_then(|idx| chart_of[idx]);
            f.for_each_boundary_edge(|[va, vb]| {
                if let (Some(ia), Some(ib)) = (v_lookup.get(va), v_lookup.get(vb)) {
                    let ek = pack_edge_u32(ia, ib);
                    if touched_edges.contains(&ek) {
                        incident_all.push((ek, owner));
                    }
                }
            })?;
        }
        incident_all.sort_unstable_by_key(|x| x.0);
        let mut i = 0usize;
        while i < incident_all.len() {
            let ek = incident_all[i].0;
            let start = i;
            i += 1;
            while i < incident_all.len() && incident_all[i].0 == ek {
                i += 1;
            }
            let is_seam = if i - start == 2 {
                let c0 = incident_all[start].1;
                let c1 = incident_all[start + 1].1;
                c0.is_none() || c0 != c1
            } else {
                true
            };
            edge_seams.insert(ek, is_seam);
        }
    }

    let mut seam_edge_count = 0usize;
    for e in mesh.edges.values_mut() {
        if let (Some(ia), Some(ib)) = (v_lookup.get(e.vertices[0]), v_lookup.get(e.vertices[1])) {
            let ek = pack_edge_u32(ia, ib);
            if let Some(&is_seam) = edge_seams.get(&ek) {
                e.seam = is_seam;
                if is_seam {
                    seam_edge_count += 1;
                }
            }
        }
    }

    // Compute exact SmartUvReport directly from retained face triangulations & world areas.
    let tile = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let charts_disjoint = faces_are_sorted && chart_aabbs_strictly_disjoint(&chart_aabbs);
    let mut uv_tris = if charts_disjoint {
        Vec::new()
    } else {
        Vec::<[[f64; 2]; 3]>::with_capacity(face_count * 2)
    };
    let mut total_tile_area = 0.0_f64;
    let mut min_td = f64::INFINITY;
    let mut max_td = 0.0_f64;
    let mut out_of_tile_count = 0usize;
    let tex_f = f64::from(options.texture_size);

    let mut accum_face_metrics = |idx: usize, f: &PolyFace| {
        for &uv in &f.corner_uvs {
            if !uv[0].is_finite()
                || !uv[1].is_finite()
                || uv[0] < -1e-5
                || uv[0] > 1.0 + 1e-5
                || uv[1] < -1e-5
                || uv[1] > 1.0 + 1e-5
            {
                out_of_tile_count += 1;
            }
        }
        let tris = smart_geom.tris(idx);
        let areas = smart_geom.tri_areas(idx);
        for (ti, &t) in tris.iter().enumerate() {
            let w_area = areas[ti];
            let u = t.map(|i| f.corner_uvs[i].map(f64::from));
            let u_area = (turn2d(u[0], u[1], u[2]) * 0.5).abs();
            total_tile_area += tri_tile_area(u, u_area, &tile);
            if w_area > 0.0 && w_area.is_finite() && u_area.is_finite() {
                let td = (u_area / w_area).sqrt() * tex_f;
                min_td = min_td.min(td);
                max_td = max_td.max(td);
            }
            if !charts_disjoint {
                uv_tris.push(u);
            }
        }
    };

    if all_mesh_faces && faces_are_sorted {
        for (idx, f) in mesh.faces.values().enumerate() {
            accum_face_metrics(idx, f);
        }
    } else {
        for &fid in faces {
            let idx = face_idx_map.get(fid).unwrap();
            let f = &mesh.faces[&fid];
            accum_face_metrics(idx, f);
        }
    }

    let overlap_count = if charts_disjoint {
        let mut total_overlaps = 0usize;
        let mut chart_tris: Vec<[[f64; 2]; 3]> = Vec::new();
        for chart in &charts {
            chart_tris.clear();
            for (&fid, &fidx) in chart.faces.iter().zip(&chart.face_indices) {
                let f = &mesh.faces[&fid];
                for &t in smart_geom.tris(fidx) {
                    chart_tris.push(t.map(|i| f.corner_uvs[i].map(f64::from)));
                }
            }
            total_overlaps += count_uv_overlaps(&chart_tris);
        }
        total_overlaps
    } else {
        count_uv_overlaps(&uv_tris)
    };
    let min_texel_density = if min_td.is_finite() {
        min_td as f32
    } else {
        0.0
    };
    let max_texel_density = max_td as f32;
    let density_ratio = if min_td > 0.0 && min_td.is_finite() {
        (max_td / min_td) as f32
    } else {
        0.0
    };

    Ok(SmartUvReport {
        chart_count: charts.len(),
        seam_edge_count,
        utilization: total_tile_area as f32,
        min_texel_density,
        max_texel_density,
        density_ratio,
        overlap_count,
        out_of_tile_count,
        packed_scale: packed_scale as f32,
    })
}

/// Read-only inspection of smart UV metrics (chart count, seams, utilization,
/// texel density uniformity, overlap count, out-of-tile corners, and scale).
pub fn inspect_smart_uv_report(
    mesh: &PolyMesh,
    faces: &[FaceId],
    texture_size: u32,
) -> SmartUvReport {
    if faces.is_empty() || texture_size == 0 {
        return SmartUvReport {
            chart_count: 0,
            seam_edge_count: 0,
            utilization: 0.0,
            min_texel_density: 0.0,
            max_texel_density: 0.0,
            density_ratio: 0.0,
            overlap_count: 0,
            out_of_tile_count: 0,
            packed_scale: 0.0,
        };
    }

    let tile = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut touched_edges = BTreeSet::<[VertexId; 2]>::new();
    let mut edge_uv_faces = BTreeMap::<[VertexId; 2], Vec<(FaceId, [[f32; 2]; 2])>>::new();
    let mut uv_tris = Vec::<[[f64; 2]; 3]>::with_capacity(faces.len() * 2);
    let mut total_world_area = 0.0_f64;
    let mut total_uv_area = 0.0_f64;
    let mut total_tile_area = 0.0_f64;
    let mut min_td = f64::INFINITY;
    let mut max_td = 0.0_f64;
    let mut out_of_tile_count = 0usize;
    let tex_f = f64::from(texture_size);

    for &fid in faces {
        let Some(f) = mesh.faces.get(&fid) else {
            continue;
        };
        for &uv in &f.corner_uvs {
            if !uv[0].is_finite()
                || !uv[1].is_finite()
                || uv[0] < -1e-5
                || uv[0] > 1.0 + 1e-5
                || uv[1] < -1e-5
                || uv[1] > 1.0 + 1e-5
            {
                out_of_tile_count += 1;
            }
        }
        let _ = for_each_boundary_corner_pair(f, |i, j| {
            let va = f.vertices[i];
            let vb = f.vertices[j];
            let ek = key([va, vb]);
            touched_edges.insert(ek);
            let ends = if ek[0] == va {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            edge_uv_faces.entry(ek).or_default().push((fid, ends));
        });
        if let Ok(tris) = face_triangles(mesh, f) {
            for t in tris {
                let p = t.map(|i| mesh.vertices[&f.vertices[i]]);
                let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                let w_area = dot(c, c).sqrt() * 0.5;
                let u = t.map(|i| f.corner_uvs[i].map(f64::from));
                let u_area = (turn2d(u[0], u[1], u[2]) * 0.5).abs();
                total_world_area += w_area;
                total_uv_area += u_area;
                total_tile_area += tri_tile_area(u, u_area, &tile);
                if w_area > 0.0 && w_area.is_finite() && u_area.is_finite() {
                    let td = (u_area / w_area).sqrt() * tex_f;
                    min_td = min_td.min(td);
                    max_td = max_td.max(td);
                }
                uv_tris.push(u);
            }
        }
    }

    let seam_keys: BTreeSet<[VertexId; 2]> = mesh
        .edges
        .values()
        .filter(|e| e.seam && touched_edges.contains(&key(e.vertices)))
        .map(|e| key(e.vertices))
        .collect();
    let seam_edge_count = seam_keys.len();

    let mut adj = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for (ek, owners) in &edge_uv_faces {
        if owners.len() == 2 && !seam_keys.contains(ek) {
            let (fa, uva) = owners[0];
            let (fb, uvb) = owners[1];
            let close = (0..2).all(|k| {
                (uva[k][0] - uvb[k][0]).abs() <= 1e-5 && (uva[k][1] - uvb[k][1]).abs() <= 1e-5
            });
            if close {
                adj.entry(fa).or_default().push(fb);
                adj.entry(fb).or_default().push(fa);
            }
        }
    }
    let mut pending: BTreeSet<FaceId> = faces
        .iter()
        .copied()
        .filter(|fid| mesh.faces.contains_key(fid))
        .collect();
    let mut chart_count = 0usize;
    while let Some(start) = pending.pop_first() {
        chart_count += 1;
        let mut stack = vec![start];
        while let Some(cur) = stack.pop() {
            if let Some(nbs) = adj.get(&cur) {
                for &nb in nbs {
                    if pending.remove(&nb) {
                        stack.push(nb);
                    }
                }
            }
        }
    }

    let overlap_count = count_uv_overlaps(&uv_tris);
    let min_texel_density = if min_td.is_finite() {
        min_td as f32
    } else {
        0.0
    };
    let max_texel_density = max_td as f32;
    let density_ratio = if min_td > 0.0 && min_td.is_finite() {
        (max_td / min_td) as f32
    } else {
        0.0
    };
    let packed_scale = if total_world_area > 0.0 {
        (total_uv_area / total_world_area).sqrt() as f32
    } else {
        0.0
    };

    SmartUvReport {
        chart_count,
        seam_edge_count,
        utilization: total_tile_area as f32,
        min_texel_density,
        max_texel_density,
        density_ratio,
        overlap_count,
        out_of_tile_count,
        packed_scale,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smart_unwrap_and_pack_beveled_drilled_box() {
        let box_mesh = evaluate_reference(
            &crate::plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box {
                    size: [4.0, 3.0, 2.0],
                }),
            )
            .unwrap(),
        )
        .unwrap();
        let top = select_normal(&box_mesh, [0.0, 0.0, 1.0], 0.999).unwrap()[0];
        let inset = evaluate_reference(
            &crate::plan(
                &box_mesh,
                &Operation::Inset {
                    face: top,
                    distance: 0.4,
                },
            )
            .unwrap(),
        )
        .unwrap();
        let drilled = evaluate_reference(
            &crate::plan(
                &inset,
                &Operation::Extrude {
                    faces: vec![top],
                    offset: [0.0, 0.0, -1.0],
                },
            )
            .unwrap(),
        )
        .unwrap();
        let edge = *drilled
            .edges
            .iter()
            .find(|(_, e)| {
                e.vertices.iter().all(|v| {
                    (drilled.vertices[v][2] - (-1.0)).abs() < 1e-4
                        && (drilled.vertices[v][1] - (-1.5)).abs() < 1e-4
                })
            })
            .unwrap()
            .0;
        let mut beveled = evaluate_reference(
            &crate::plan(&drilled, &Operation::Bevel { edge, width: 0.2 }).unwrap(),
        )
        .unwrap();

        let faces: Vec<FaceId> = beveled.faces.keys().copied().collect();
        let report =
            smart_unwrap_and_pack(&mut beveled, &faces, &SmartUvOptions::default()).unwrap();
        validate(&beveled).unwrap();

        assert_eq!(report.overlap_count, 0, "{report:?}");
        assert_eq!(report.out_of_tile_count, 0, "{report:?}");
        assert!(report.utilization > 0.4, "utilization too low: {report:?}");
        assert!(
            report.density_ratio < 1.05,
            "texel density not uniform: {report:?}"
        );
        assert!(report.seam_edge_count > 0, "{report:?}");
        assert!(report.chart_count >= 6, "{report:?}");

        // Also verify GameOperation::Edit::SmartUnwrapPack round-trip via game::plan.
        let planned = crate::game::plan(
            &beveled,
            &GameOperation::Edit {
                faces: faces.clone(),
                edit: Edit::SmartUnwrapPack {
                    angle_limit_deg: 45.0,
                    margin: 0.02,
                    texel_density: None,
                    texture_size: 1024,
                },
            },
        )
        .unwrap();
        let evaluated = evaluate_reference(&planned).unwrap();
        let inspected = inspect_smart_uv_report(&evaluated, &faces, 1024);
        assert_eq!(inspected.overlap_count, 0, "{inspected:?}");
        assert_eq!(inspected.out_of_tile_count, 0, "{inspected:?}");
        assert!(inspected.utilization > 0.4, "{inspected:?}");
        assert!(inspected.density_ratio < 1.05, "{inspected:?}");
        assert!(inspected.seam_edge_count > 0, "{inspected:?}");
    }
}
