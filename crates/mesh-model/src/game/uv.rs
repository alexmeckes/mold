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
) -> ([[f64; 2]; 16], usize) {
    let mut cur = [[0.0_f64; 2]; 16];
    let mut next = [[0.0_f64; 2]; 16];
    cur[0] = subject_tri[0];
    cur[1] = subject_tri[1];
    cur[2] = subject_tri[2];
    let mut len = 3usize;
    for i in 0..clip.len() {
        if len == 0 {
            break;
        }
        let a = clip[i];
        let b = clip[(i + 1) % clip.len()];
        let mut next_len = 0usize;
        let mut p = cur[len - 1];
        let mut dp = turn2d(a, b, p);
        for &q in &cur[..len] {
            let dq = turn2d(a, b, q);
            if (dp >= 0.0) != (dq >= 0.0) {
                let denom = dp - dq;
                if denom.abs() > 0.0 && next_len < 16 {
                    let t = dp / denom;
                    next[next_len] = [p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t];
                    next_len += 1;
                }
            }
            if dq >= 0.0 && next_len < 16 {
                next[next_len] = q;
                next_len += 1;
            }
            p = q;
            dp = dq;
        }
        cur = next;
        len = next_len;
    }
    (cur, len)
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

#[derive(Default)]
struct FaceGeom {
    normal: [f64; 3],
    area: f64,
    centroid: [f64; 3],
    tris: Vec<[usize; 3]>,
    tri_world_areas: Vec<f64>,
    material: u32,
}

struct ProjectedChart {
    faces: Vec<FaceId>,
    face_indices: Vec<usize>,
    corner_uvs: Vec<Vec<[f64; 2]>>,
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
    mesh: &PolyMesh,
    chart_faces: &[usize],
    sorted_faces: &[FaceId],
    geoms: &[FaceGeom],
) -> Result<ChartBasis, ModelError> {
    let mut n_sum = [0.0_f64; 3];
    for &idx in chart_faces {
        let g = &geoms[idx];
        for (acc, &nk) in n_sum.iter_mut().zip(g.normal.iter()) {
            *acc += nk * g.area;
        }
    }
    let chart_n = unit(n_sum)?;

    // Choose tangent U aligned to the longest projected edge in the chart for neat axis-alignment.
    let mut best_edge: Option<(f64, [VertexId; 2], [f64; 3])> = None;
    for &idx in chart_faces {
        let f = &mesh.faces[&sorted_faces[idx]];
        f.for_each_boundary_edge(|[va, vb]| {
            let ek = key([va, vb]);
            let d = sub(mesh.vertices[&ek[1]], mesh.vertices[&ek[0]]);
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
        })?;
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
    let mut cells: Vec<Vec<u32>> = vec![Vec::new(); grid_n * grid_n];
    let mut overflow: Vec<u32> = Vec::new();
    let mut seen: Vec<u32> = vec![0; n];
    for i in 0..n {
        let fi = projected_tris[i].0;
        let ti = &tris[i];
        let x0 = grid_coord_2d(ti.lo[0], gmin[0], inv_u, max_idx);
        let x1 = grid_coord_2d(ti.hi[0], gmin[0], inv_u, max_idx).max(x0);
        let y0 = grid_coord_2d(ti.lo[1], gmin[1], inv_v, max_idx);
        let y1 = grid_coord_2d(ti.hi[1], gmin[1], inv_v, max_idx).max(y0);
        let cell_count = (x1 - x0 + 1) * (y1 - y0 + 1);
        if cell_count > 64 {
            for j in 0..i {
                if projected_tris[j].0 != fi && uv_tris_overlap(&tris[j], ti) {
                    return true;
                }
            }
            overflow.push(i as u32);
        } else {
            let stamp = (i as u32) + 1;
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    for &ju in &cells[row + gx] {
                        let j = ju as usize;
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
                if projected_tris[j].0 != fi && uv_tris_overlap(&tris[j], ti) {
                    return true;
                }
            }
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    cells[row + gx].push(i as u32);
                }
            }
        }
    }
    false
}

fn try_project_chart(
    mesh: &PolyMesh,
    chart_faces: &[usize],
    sorted_faces: &[FaceId],
    geoms: &[FaceGeom],
) -> Result<Option<ProjectedChart>, ModelError> {
    let Ok((chart_n, u_axis, v_axis)) = project_chart_basis(mesh, chart_faces, sorted_faces, geoms)
    else {
        return Ok(None);
    };
    if chart_faces
        .iter()
        .any(|&idx| dot(geoms[idx].normal, chart_n) < 0.25)
    {
        return Ok(None);
    }

    let mut raw_uvs: Vec<(usize, Vec<[f64; 2]>)> = Vec::with_capacity(chart_faces.len());
    let mut projected_tris: Vec<(usize, [[f64; 2]; 3])> = Vec::with_capacity(chart_faces.len() * 2);
    let mut total_world_area = 0.0_f64;
    let mut total_uv_area = 0.0_f64;

    for &idx in chart_faces {
        let f = &mesh.faces[&sorted_faces[idx]];
        let g = &geoms[idx];
        let uvs: Vec<[f64; 2]> = f
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v].map(f64::from);
                [dot(p, u_axis), dot(p, v_axis)]
            })
            .collect();
        for (ti, &tri) in g.tris.iter().enumerate() {
            let t2 = [uvs[tri[0]], uvs[tri[1]], uvs[tri[2]]];
            let signed_area = turn2d(t2[0], t2[1], t2[2]) * 0.5;
            let world_area = g.tri_world_areas[ti];
            if !signed_area.is_finite() || signed_area <= world_area * 1e-12 {
                return Ok(None);
            }
            total_world_area += world_area;
            total_uv_area += signed_area;
            projected_tris.push((idx, t2));
        }
        raw_uvs.push((idx, uvs));
    }

    // Zero-overlap check across distinct faces inside the same chart.
    if chart_faces.len() > 1 && has_chart_internal_overlap(&projected_tris) {
        return Ok(None);
    }

    if total_uv_area <= 0.0 || !total_uv_area.is_finite() {
        return Ok(None);
    }
    // Sort by dense face index (= ascending FaceId) to match BTreeMap iteration order bit-for-bit.
    raw_uvs.sort_unstable_by_key(|(idx, _)| *idx);

    let area_fix = (total_world_area / total_uv_area).sqrt();
    let mut all_pts = Vec::with_capacity(chart_faces.len() * 4);
    for (_, uvs) in &mut raw_uvs {
        for p in uvs.iter_mut() {
            p[0] *= area_fix;
            p[1] *= area_fix;
            all_pts.push(*p);
        }
    }

    // Orient chart via minimum-area bounding box (testing canonical 0/90 deg + convex hull edges).
    let hull = convex_hull_2d(&all_pts);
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
    for (_, uvs) in &mut raw_uvs {
        for p in uvs.iter_mut() {
            let ru = p[0] * c + p[1] * s;
            let rv = -p[0] * s + p[1] * c;
            p[0] = ru;
            p[1] = rv;
            min_u = min_u.min(ru);
            max_u = max_u.max(ru);
            min_v = min_v.min(rv);
            max_v = max_v.max(rv);
        }
    }
    let mut width = max_u - min_u;
    let mut height = max_v - min_v;
    for (_, uvs) in &mut raw_uvs {
        for p in uvs.iter_mut() {
            p[0] -= min_u;
            p[1] -= min_v;
        }
    }
    // Normalize to landscape (width >= height) via orientation-preserving +90 deg CCW rotation.
    if height > width {
        for (_, uvs) in &mut raw_uvs {
            for p in uvs.iter_mut() {
                let u = p[0];
                let v = p[1];
                p[0] = height - v;
                p[1] = u;
            }
        }
        std::mem::swap(&mut width, &mut height);
    }

    let mut faces = Vec::with_capacity(raw_uvs.len());
    let mut face_indices = Vec::with_capacity(raw_uvs.len());
    let mut corner_uvs = Vec::with_capacity(raw_uvs.len());
    for (idx, uvs) in raw_uvs {
        faces.push(sorted_faces[idx]);
        face_indices.push(idx);
        corner_uvs.push(uvs);
    }
    let first_face = faces[0];
    Ok(Some(ProjectedChart {
        faces,
        face_indices,
        corner_uvs,
        width: width.max(1e-12),
        height: height.max(1e-12),
        first_face,
    }))
}

fn project_chart_or_split(
    mesh: &PolyMesh,
    chart_faces: Vec<usize>,
    sorted_faces: &[FaceId],
    geoms: &[FaceGeom],
    out: &mut Vec<ProjectedChart>,
) -> Result<(), ModelError> {
    if let Some(chart) = try_project_chart(mesh, &chart_faces, sorted_faces, geoms)? {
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
        let n_seed = geoms[seed].normal;
        let mut group = vec![seed];
        for j in (i + 1)..rem.len() {
            if !taken[j] && dot(n_seed, geoms[rem[j]].normal) >= 1.0 - 1e-4 {
                taken[j] = true;
                group.push(rem[j]);
            }
        }
        groups.push(group);
    }

    if groups.len() > 1 {
        for g in groups {
            project_chart_or_split(mesh, g, sorted_faces, geoms, out)?;
        }
        return Ok(());
    }

    // Otherwise split along longest centroid spread axis.
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &idx in &chart_faces {
        let c = geoms[idx].centroid;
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
        geoms[a].centroid[axis]
            .total_cmp(&geoms[b].centroid[axis])
            .then(a.cmp(&b))
    });
    let mid = sorted.len() / 2;
    let right = sorted.split_off(mid);
    project_chart_or_split(mesh, sorted, sorted_faces, geoms, out)?;
    project_chart_or_split(mesh, right, sorted_faces, geoms, out)?;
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
    next_sky: Vec<(f64, f64, f64)>,
    merged: Vec<(f64, f64, f64)>,
}

fn pack_skyline_core(
    charts: &[ProjectedChart],
    scale: f64,
    margin: f64,
    scratch: &mut SkylineScratch,
    mut out: Option<&mut Vec<PackedPlacement>>,
) -> bool {
    scratch.skyline.clear();
    scratch.skyline.push((0.0, 1.0, 0.0));
    if let Some(placements) = out.as_deref_mut() {
        placements.clear();
        placements.reserve(charts.len());
    }

    for chart in charts {
        let rw0 = chart.width * scale + margin;
        let rh0 = chart.height * scale + margin;
        let orientations = [(rw0, rh0, false), (rh0, rw0, true)];
        let mut best: Option<(f64, f64, f64, f64, bool)> = None;
        for &(pw, ph, rot) in &orientations {
            if pw > 1.0 || ph > 1.0 {
                continue;
            }
            let sky = &scratch.skyline;
            for i in 0..sky.len() {
                let x = sky[i].0;
                if x + pw > 1.0 {
                    break;
                }
                let x_end = x + pw;
                let mut y = 0.0_f64;
                let max_top = best.map_or(1.0, |(bt, ..)| (bt + 2e-12).min(1.0));
                let mut pruned = false;
                for &(sx0, sx1, sy) in &sky[i..] {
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
        scratch.next_sky.clear();
        let mut inserted = false;
        for &(sx0, sx1, sy) in &scratch.skyline {
            if sx1 <= x + 1e-12 {
                scratch.next_sky.push((sx0, sx1, sy));
            } else if sx0 >= x_end - 1e-12 {
                if !inserted {
                    scratch.next_sky.push((x, x_end, top));
                    inserted = true;
                }
                scratch.next_sky.push((sx0, sx1, sy));
            } else {
                if sx0 < x - 1e-12 {
                    scratch.next_sky.push((sx0, x, sy));
                }
                if !inserted {
                    scratch.next_sky.push((x, x_end, top));
                    inserted = true;
                }
                if sx1 > x_end + 1e-12 {
                    scratch.next_sky.push((x_end, sx1, sy));
                }
            }
        }
        if !inserted {
            scratch.next_sky.push((x, x_end, top));
        }
        scratch.merged.clear();
        for &seg in &scratch.next_sky {
            if seg.1 - seg.0 <= 1e-12 {
                continue;
            }
            if let Some(last) = scratch.merged.last_mut()
                && (last.2 - seg.2).abs() <= 1e-12
            {
                last.1 = seg.1;
            } else {
                scratch.merged.push(seg);
            }
        }
        std::mem::swap(&mut scratch.skyline, &mut scratch.merged);
    }
    true
}

fn pack_skyline(
    charts: &[ProjectedChart],
    scale: f64,
    margin: f64,
    scratch: &mut SkylineScratch,
) -> Option<Vec<PackedPlacement>> {
    let mut placements = Vec::with_capacity(charts.len());
    if pack_skyline_core(charts, scale, margin, scratch, Some(&mut placements)) {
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

    let mut cells: Vec<Vec<u32>> = vec![Vec::new(); grid_n * grid_n];
    let mut overflow: Vec<u32> = Vec::new();
    let mut seen: Vec<u32> = vec![0; n];
    let mut overlaps = 0usize;

    for i in 0..n {
        let ti = &uv_tris[i];
        let x0 = grid_coord_2d(ti.lo[0], gmin[0], inv_u, max_idx);
        let x1 = grid_coord_2d(ti.hi[0], gmin[0], inv_u, max_idx).max(x0);
        let y0 = grid_coord_2d(ti.lo[1], gmin[1], inv_v, max_idx);
        let y1 = grid_coord_2d(ti.hi[1], gmin[1], inv_v, max_idx).max(y0);
        let cell_count = (x1 - x0 + 1) * (y1 - y0 + 1);
        if cell_count > 64 {
            for tj in uv_tris.iter().take(i) {
                if uv_tris_overlap(tj, ti) {
                    overlaps += 1;
                }
            }
            overflow.push(i as u32);
        } else {
            let stamp = (i as u32) + 1;
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    for &ju in &cells[row + gx] {
                        let j = ju as usize;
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
                if uv_tris_overlap(&uv_tris[j], ti) {
                    overlaps += 1;
                }
            }
            for gy in y0..=y1 {
                let row = gy * grid_n;
                for gx in x0..=x1 {
                    cells[row + gx].push(i as u32);
                }
            }
        }
    }
    overlaps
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
    let mut sorted_faces = faces.to_vec();
    sorted_faces.sort_unstable();
    if sorted_faces.windows(2).any(|w| w[0] == w[1]) {
        return Err(invalid("smart UV unwrap requires nonempty unique faces"));
    }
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
    let face_idx_map = FaceIdxMap::new(&sorted_faces);
    let mut geoms: Vec<FaceGeom> = (0..face_count).map(|_| FaceGeom::default()).collect();
    let mut edge_face_pairs: Vec<([VertexId; 2], usize)> = Vec::with_capacity(face_count * 4);

    for &fid in faces {
        let f = mesh
            .faces
            .get(&fid)
            .ok_or_else(|| invalid("unknown selected face"))?;
        let idx = face_idx_map.get(fid).unwrap();
        let tris = face_triangles(mesh, f)?;
        let mut n_sum = [0.0_f64; 3];
        let mut area = 0.0_f64;
        let mut tri_world_areas = Vec::with_capacity(tris.len());
        for &t in &tris {
            let p = t.map(|i| mesh.vertices[&f.vertices[i]]);
            let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let a = dot(c, c).sqrt() * 0.5;
            if !a.is_finite() || a <= 0.0 {
                return Err(invalid("smart UV unwrap requires nondegenerate faces"));
            }
            for k in 0..3 {
                n_sum[k] += c[k];
            }
            area += a;
            tri_world_areas.push(a);
        }
        let n = unit(n_sum)?;
        let mut centroid = [0.0_f64; 3];
        for &v in &f.vertices {
            let p = mesh.vertices[&v];
            for k in 0..3 {
                centroid[k] += f64::from(p[k]);
            }
        }
        let inv_v = 1.0 / f.vertices.len() as f64;
        for c in &mut centroid {
            *c *= inv_v;
        }
        f.for_each_boundary_edge(|e| {
            edge_face_pairs.push((key(e), idx));
        })?;
        geoms[idx] = FaceGeom {
            normal: n,
            area,
            centroid,
            tris,
            tri_world_areas,
            material: f.material,
        };
    }

    edge_face_pairs.sort_unstable_by_key(|x| x.0);
    let mut adjacency: Vec<Vec<usize>> = vec![Vec::new(); face_count];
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
                if a != b && geoms[a].material == geoms[b].material {
                    adjacency[a].push(b);
                    adjacency[b].push(a);
                }
            }
        }
    }
    for nbs in &mut adjacency {
        if nbs.len() > 1 {
            nbs.sort_unstable();
            nbs.dedup();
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
        for &nb in &adjacency[seed] {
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
            let adjacent_ok = adjacency[cand].iter().any(|&nb| {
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
            for &nb in &adjacency[cand] {
                if !assigned[nb] && !in_frontier[nb] {
                    in_frontier[nb] = true;
                    frontier.push(std::cmp::Reverse(nb));
                }
            }
        }
        raw_charts.push(chart_faces);
    }

    let mut charts: Vec<ProjectedChart> = Vec::with_capacity(raw_charts.len());
    for raw in raw_charts {
        project_chart_or_split(mesh, raw, &sorted_faces, &geoms, &mut charts)?;
    }

    // Sort charts deterministically descending by height, then width, then first FaceId.
    charts.sort_by(|a, b| {
        b.height
            .total_cmp(&a.height)
            .then(b.width.total_cmp(&a.width))
            .then(a.first_face.cmp(&b.first_face))
    });

    let requested_margin = f64::from(options.margin);
    let sum_bbox_area: f64 = charts.iter().map(|c| c.width * c.height).sum();
    let max_any_dim: f64 = charts
        .iter()
        .map(|c| c.width.max(c.height))
        .fold(0.0_f64, f64::max);
    if sum_bbox_area <= 0.0 || max_any_dim <= 0.0 || requested_margin >= 1.0 {
        return Err(invalid("degenerate UV charts or excessive margin"));
    }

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
            let max_grid_margin = 0.35 / (charts.len() as f64).sqrt().max(1.0);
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
        s_lo = 0.0;
        for _ in 0..32 {
            let mid = 0.5 * (s_lo + s_hi);
            if pack_skyline_core(&charts, mid, margin, &mut sky_scratch, None) {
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
    let placements = pack_skyline(&charts, packed_scale, margin, &mut sky_scratch)
        .or_else(|| pack_skyline(&charts, s_lo, margin, &mut sky_scratch))
        .ok_or_else(|| invalid("skyline UV packing failed at computed scale"))?;

    // Write packed corner_uvs.
    let mut chart_of: Vec<Option<usize>> = vec![None; face_count];
    for (ci, (chart, place)) in charts.iter().zip(&placements).enumerate() {
        for ((&fid, &fidx), src) in chart
            .faces
            .iter()
            .zip(&chart.face_indices)
            .zip(&chart.corner_uvs)
        {
            chart_of[fidx] = Some(ci);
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
                out_uv.push([fu, fv]);
            }
            mesh.faces.get_mut(&fid).unwrap().corner_uvs = out_uv;
        }
    }

    // Mark exact chart-boundary seams and clear interior seams.
    let mut edge_seams: Vec<([VertexId; 2], bool)> =
        Vec::with_capacity(edge_face_pairs.len() / 2 + 1);
    if face_count == mesh.faces.len() {
        let mut i = 0usize;
        while i < edge_face_pairs.len() {
            let ek = edge_face_pairs[i].0;
            let start = i;
            i += 1;
            while i < edge_face_pairs.len() && edge_face_pairs[i].0 == ek {
                i += 1;
            }
            let is_seam = if i - start == 2 {
                let c0 = chart_of[edge_face_pairs[start].1];
                let c1 = chart_of[edge_face_pairs[start + 1].1];
                c0.is_none() || c0 != c1
            } else {
                true
            };
            edge_seams.push((ek, is_seam));
        }
    } else {
        let mut touched_edges: Vec<[VertexId; 2]> =
            Vec::with_capacity(edge_face_pairs.len() / 2 + 1);
        for &(ek, _) in &edge_face_pairs {
            if touched_edges.last() != Some(&ek) {
                touched_edges.push(ek);
            }
        }
        let mut incident_all: Vec<([VertexId; 2], Option<usize>)> =
            Vec::with_capacity(touched_edges.len() * 2);
        for (&fid, f) in &mesh.faces {
            let owner = face_idx_map.get(fid).and_then(|idx| chart_of[idx]);
            f.for_each_boundary_edge(|e| {
                let ek = key(e);
                if touched_edges.binary_search(&ek).is_ok() {
                    incident_all.push((ek, owner));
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
            edge_seams.push((ek, is_seam));
        }
    }

    let mut seam_edge_count = 0usize;
    for e in mesh.edges.values_mut() {
        let ek = key(e.vertices);
        if let Ok(pos) = edge_seams.binary_search_by_key(&ek, |x| x.0) {
            let is_seam = edge_seams[pos].1;
            e.seam = is_seam;
            if is_seam {
                seam_edge_count += 1;
            }
        }
    }

    // Compute exact SmartUvReport directly from retained face triangulations & world areas.
    let tile = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut uv_tris = Vec::<[[f64; 2]; 3]>::with_capacity(face_count * 2);
    let mut total_tile_area = 0.0_f64;
    let mut min_td = f64::INFINITY;
    let mut max_td = 0.0_f64;
    let mut out_of_tile_count = 0usize;
    let tex_f = f64::from(options.texture_size);

    for &fid in faces {
        let idx = face_idx_map.get(fid).unwrap();
        let f = &mesh.faces[&fid];
        let g = &geoms[idx];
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
        for (ti, &t) in g.tris.iter().enumerate() {
            let w_area = g.tri_world_areas[ti];
            let u = t.map(|i| f.corner_uvs[i].map(f64::from));
            let u_area = (turn2d(u[0], u[1], u[2]) * 0.5).abs();
            total_tile_area += tri_tile_area(u, u_area, &tile);
            if w_area > 0.0 && w_area.is_finite() && u_area.is_finite() {
                let td = (u_area / w_area).sqrt() * tex_f;
                min_td = min_td.min(td);
                max_td = max_td.max(td);
            }
            uv_tris.push(u);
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
