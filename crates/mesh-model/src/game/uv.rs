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

fn turn2d(a: [f64; 2], b: [f64; 2], p: [f64; 2]) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}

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

fn clip_poly2d(mut subject: Vec<[f64; 2]>, clip: &[[f64; 2]]) -> Vec<[f64; 2]> {
    for i in 0..clip.len() {
        let a = clip[i];
        let b = clip[(i + 1) % clip.len()];
        let old = std::mem::take(&mut subject);
        if old.is_empty() {
            break;
        }
        let mut p = *old.last().unwrap();
        let mut dp = turn2d(a, b, p);
        for q in old {
            let dq = turn2d(a, b, q);
            if (dp >= 0.0) != (dq >= 0.0) {
                let denom = dp - dq;
                if denom.abs() > 0.0 {
                    let t = dp / denom;
                    subject.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
                }
            }
            if dq >= 0.0 {
                subject.push(q);
            }
            p = q;
            dp = dq;
        }
    }
    subject
}

fn ccw2d(mut t: [[f64; 2]; 3]) -> [[f64; 2]; 3] {
    if turn2d(t[0], t[1], t[2]) < 0.0 {
        t.swap(1, 2);
    }
    t
}

fn tri_bounds2d(t: &[[f64; 2]; 3]) -> ([f64; 2], [f64; 2]) {
    let mut lo = [f64::INFINITY; 2];
    let mut hi = [f64::NEG_INFINITY; 2];
    for p in t {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

fn tris_overlap_2d(a: [[f64; 2]; 3], b: [[f64; 2]; 3]) -> bool {
    let (alo, ahi) = tri_bounds2d(&a);
    let (blo, bhi) = tri_bounds2d(&b);
    if ahi[0] <= blo[0] || bhi[0] <= alo[0] || ahi[1] <= blo[1] || bhi[1] <= alo[1] {
        return false;
    }
    let a = ccw2d(a);
    let b = ccw2d(b);
    let aa = poly_area2d(&a);
    let ba = poly_area2d(&b);
    if aa <= 0.0 || ba <= 0.0 {
        return false;
    }
    let inter = poly_area2d(&clip_poly2d(a.to_vec(), &b));
    inter > aa.min(ba) * 1e-8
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
    corner_uvs: BTreeMap<FaceId, Vec<[f64; 2]>>,
    width: f64,
    height: f64,
    first_face: FaceId,
}

type ChartBasis = ([f64; 3], [f64; 3], [f64; 3]);

fn project_chart_basis(
    mesh: &PolyMesh,
    chart_faces: &[FaceId],
    geoms: &BTreeMap<FaceId, FaceGeom>,
) -> Result<ChartBasis, ModelError> {
    let mut n_sum = [0.0_f64; 3];
    for &fid in chart_faces {
        let g = &geoms[&fid];
        for (acc, &nk) in n_sum.iter_mut().zip(g.normal.iter()) {
            *acc += nk * g.area;
        }
    }
    let chart_n = unit(n_sum)?;

    // Choose tangent U aligned to the longest projected edge in the chart for neat axis-alignment.
    let mut best_edge: Option<(f64, [VertexId; 2], [f64; 3])> = None;
    for &fid in chart_faces {
        let f = &mesh.faces[&fid];
        for (i, j) in f.boundary_corner_pairs()? {
            let va = f.vertices[i];
            let vb = f.vertices[j];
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
        }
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

fn try_project_chart(
    mesh: &PolyMesh,
    chart_faces: &[FaceId],
    geoms: &BTreeMap<FaceId, FaceGeom>,
) -> Result<Option<ProjectedChart>, ModelError> {
    let Ok((chart_n, u_axis, v_axis)) = project_chart_basis(mesh, chart_faces, geoms) else {
        return Ok(None);
    };
    if chart_faces
        .iter()
        .any(|fid| dot(geoms[fid].normal, chart_n) < 0.25)
    {
        return Ok(None);
    }

    let mut raw_uvs = BTreeMap::<FaceId, Vec<[f64; 2]>>::new();
    let mut projected_tris: Vec<(FaceId, [[f64; 2]; 3])> = Vec::new();
    let mut total_world_area = 0.0_f64;
    let mut total_uv_area = 0.0_f64;

    for &fid in chart_faces {
        let f = &mesh.faces[&fid];
        let g = &geoms[&fid];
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
            projected_tris.push((fid, t2));
        }
        raw_uvs.insert(fid, uvs);
    }

    // Zero-overlap check across distinct faces inside the same chart.
    if chart_faces.len() > 1 {
        for i in 0..projected_tris.len() {
            for j in (i + 1)..projected_tris.len() {
                if projected_tris[i].0 == projected_tris[j].0 {
                    continue;
                }
                if tris_overlap_2d(projected_tris[i].1, projected_tris[j].1) {
                    return Ok(None);
                }
            }
        }
    }

    if total_uv_area <= 0.0 || !total_uv_area.is_finite() {
        return Ok(None);
    }
    let area_fix = (total_world_area / total_uv_area).sqrt();
    let mut all_pts = Vec::new();
    for uvs in raw_uvs.values_mut() {
        for p in uvs.iter_mut() {
            p[0] *= area_fix;
            p[1] *= area_fix;
            all_pts.push(*p);
        }
    }

    // Orient chart via minimum-area bounding box (testing canonical 0/90 deg + convex hull edges).
    let hull = convex_hull_2d(&all_pts);
    let mut candidate_angles = vec![0.0_f64, std::f64::consts::FRAC_PI_2];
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
    for uvs in raw_uvs.values_mut() {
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
    for uvs in raw_uvs.values_mut() {
        for p in uvs.iter_mut() {
            p[0] -= min_u;
            p[1] -= min_v;
        }
    }
    // Normalize to landscape (width >= height) via orientation-preserving +90 deg CCW rotation.
    if height > width {
        for uvs in raw_uvs.values_mut() {
            for p in uvs.iter_mut() {
                let u = p[0];
                let v = p[1];
                p[0] = height - v;
                p[1] = u;
            }
        }
        std::mem::swap(&mut width, &mut height);
    }

    let mut faces = chart_faces.to_vec();
    faces.sort();
    let first_face = faces[0];
    Ok(Some(ProjectedChart {
        faces,
        corner_uvs: raw_uvs,
        width: width.max(1e-12),
        height: height.max(1e-12),
        first_face,
    }))
}

fn project_chart_or_split(
    mesh: &PolyMesh,
    chart_faces: Vec<FaceId>,
    geoms: &BTreeMap<FaceId, FaceGeom>,
    out: &mut Vec<ProjectedChart>,
) -> Result<(), ModelError> {
    if let Some(chart) = try_project_chart(mesh, &chart_faces, geoms)? {
        out.push(chart);
        return Ok(());
    }
    if chart_faces.len() == 1 {
        return Err(invalid("degenerate face cannot be UV unwrapped"));
    }

    // Try splitting by strict coplanarity first.
    let mut groups: Vec<Vec<FaceId>> = Vec::new();
    let mut remaining: BTreeSet<FaceId> = chart_faces.iter().copied().collect();
    while let Some(seed) = remaining.pop_first() {
        let n_seed = geoms[&seed].normal;
        let mut group = vec![seed];
        let mut to_take = Vec::new();
        for &fid in &remaining {
            if dot(n_seed, geoms[&fid].normal) >= 1.0 - 1e-4 {
                to_take.push(fid);
            }
        }
        for fid in to_take {
            remaining.remove(&fid);
            group.push(fid);
        }
        groups.push(group);
    }

    if groups.len() > 1 {
        for g in groups {
            project_chart_or_split(mesh, g, geoms, out)?;
        }
        return Ok(());
    }

    // Otherwise split along longest centroid spread axis.
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for &fid in &chart_faces {
        let c = geoms[&fid].centroid;
        for k in 0..3 {
            lo[k] = lo[k].min(c[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let axis = (0..3)
        .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
        .unwrap();
    let mut sorted = chart_faces;
    sorted.sort_by(|a, b| {
        geoms[a].centroid[axis]
            .total_cmp(&geoms[b].centroid[axis])
            .then(a.cmp(b))
    });
    let mid = sorted.len() / 2;
    let right = sorted.split_off(mid);
    project_chart_or_split(mesh, sorted, geoms, out)?;
    project_chart_or_split(mesh, right, geoms, out)?;
    Ok(())
}

struct PackedPlacement {
    x: f64,
    y: f64,
    rotated: bool,
}

fn pack_skyline(
    charts: &[ProjectedChart],
    scale: f64,
    margin: f64,
) -> Option<Vec<PackedPlacement>> {
    let mut skyline: Vec<(f64, f64, f64)> = vec![(0.0, 1.0, 0.0)];
    let mut placements = Vec::with_capacity(charts.len());

    for chart in charts {
        let rw0 = chart.width * scale + margin;
        let rh0 = chart.height * scale + margin;
        let orientations = [(rw0, rh0, false), (rh0, rw0, true)];
        let mut best: Option<(f64, f64, f64, f64, bool)> = None;
        for &(pw, ph, rot) in &orientations {
            if pw > 1.0 || ph > 1.0 {
                continue;
            }
            for i in 0..skyline.len() {
                let x = skyline[i].0;
                if x + pw > 1.0 {
                    break;
                }
                let x_end = x + pw;
                let mut y = 0.0_f64;
                for &(sx0, sx1, sy) in &skyline[i..] {
                    if sx0 >= x_end - 1e-12 {
                        break;
                    }
                    if sx1 > x + 1e-12 {
                        y = y.max(sy);
                    }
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
        let (top, y, x, pw, rot) = best?;
        placements.push(PackedPlacement { x, y, rotated: rot });

        let x_end = (x + pw).min(1.0);
        let mut next_sky = Vec::with_capacity(skyline.len() + 2);
        let mut inserted = false;
        for (sx0, sx1, sy) in skyline {
            if sx1 <= x + 1e-12 {
                next_sky.push((sx0, sx1, sy));
            } else if sx0 >= x_end - 1e-12 {
                if !inserted {
                    next_sky.push((x, x_end, top));
                    inserted = true;
                }
                next_sky.push((sx0, sx1, sy));
            } else {
                if sx0 < x - 1e-12 {
                    next_sky.push((sx0, x, sy));
                }
                if !inserted {
                    next_sky.push((x, x_end, top));
                    inserted = true;
                }
                if sx1 > x_end + 1e-12 {
                    next_sky.push((x_end, sx1, sy));
                }
            }
        }
        if !inserted {
            next_sky.push((x, x_end, top));
        }
        let mut merged: Vec<(f64, f64, f64)> = Vec::with_capacity(next_sky.len());
        for seg in next_sky {
            if seg.1 - seg.0 <= 1e-12 {
                continue;
            }
            if let Some(last) = merged.last_mut()
                && (last.2 - seg.2).abs() <= 1e-12
            {
                last.1 = seg.1;
            } else {
                merged.push(seg);
            }
        }
        skyline = merged;
    }
    Some(placements)
}

fn count_uv_overlaps(tris: &[[[f64; 2]; 3]]) -> usize {
    if tris.len() < 2 {
        return 0;
    }
    const GRID: usize = 16;
    let mut cells: Vec<Vec<usize>> = vec![Vec::new(); GRID * GRID + 1];
    let overflow = GRID * GRID;
    let mut tri_bounds = Vec::with_capacity(tris.len());
    for (idx, t) in tris.iter().enumerate() {
        let (lo, hi) = tri_bounds2d(t);
        tri_bounds.push((lo, hi));
        if lo[0] < -1e-6 || hi[0] > 1.0 + 1e-6 || lo[1] < -1e-6 || hi[1] > 1.0 + 1e-6 {
            cells[overflow].push(idx);
        } else {
            let x0 = ((lo[0].clamp(0.0, 1.0) * GRID as f64).floor() as usize).min(GRID - 1);
            let x1 = ((hi[0].clamp(0.0, 1.0) * GRID as f64).floor() as usize).min(GRID - 1);
            let y0 = ((lo[1].clamp(0.0, 1.0) * GRID as f64).floor() as usize).min(GRID - 1);
            let y1 = ((hi[1].clamp(0.0, 1.0) * GRID as f64).floor() as usize).min(GRID - 1);
            for gy in y0..=y1 {
                for gx in x0..=x1 {
                    cells[gy * GRID + gx].push(idx);
                }
            }
        }
    }
    let mut checked = BTreeSet::<(usize, usize)>::new();
    let mut overlaps = 0usize;
    let mut test_pair = |a: usize, b: usize| {
        let pair = if a < b { (a, b) } else { (b, a) };
        if checked.insert(pair) {
            let (alo, ahi) = tri_bounds[pair.0];
            let (blo, bhi) = tri_bounds[pair.1];
            if ahi[0] > blo[0]
                && bhi[0] > alo[0]
                && ahi[1] > blo[1]
                && bhi[1] > alo[1]
                && tris_overlap_2d(tris[pair.0], tris[pair.1])
            {
                overlaps += 1;
            }
        }
    };
    for cell in &cells[..overflow] {
        for i in 0..cell.len() {
            for j in (i + 1)..cell.len() {
                test_pair(cell[i], cell[j]);
            }
        }
    }
    if !cells[overflow].is_empty() {
        for &a in &cells[overflow] {
            for b in 0..tris.len() {
                if a != b {
                    test_pair(a, b);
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
    if faces.is_empty() || faces.iter().collect::<BTreeSet<_>>().len() != faces.len() {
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

    let mut geoms = BTreeMap::<FaceId, FaceGeom>::new();
    let mut edge_faces = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for &fid in faces {
        let f = mesh
            .faces
            .get(&fid)
            .ok_or_else(|| invalid("unknown selected face"))?;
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
        for (i, j) in f.boundary_corner_pairs()? {
            edge_faces
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(fid);
        }
        geoms.insert(
            fid,
            FaceGeom {
                normal: n,
                area,
                centroid,
                tris,
                tri_world_areas,
                material: f.material,
            },
        );
    }

    let mut adjacency = BTreeMap::<FaceId, BTreeSet<FaceId>>::new();
    for incident in edge_faces.values() {
        if incident.len() == 2 {
            let a = incident[0];
            let b = incident[1];
            if a != b && geoms[&a].material == geoms[&b].material {
                adjacency.entry(a).or_default().insert(b);
                adjacency.entry(b).or_default().insert(a);
            }
        }
    }

    // Deterministic seed order: largest area first (tie-break by FaceId).
    let mut seed_order: Vec<FaceId> = faces.to_vec();
    seed_order.sort_by(|a, b| geoms[b].area.total_cmp(&geoms[a].area).then(a.cmp(b)));

    let cos_limit = f64::from(options.angle_limit_deg).to_radians().cos() + 1e-6;
    let mut assigned = BTreeSet::<FaceId>::new();
    let mut raw_charts: Vec<Vec<FaceId>> = Vec::new();

    for seed in seed_order {
        if !assigned.insert(seed) {
            continue;
        }
        let n_seed = geoms[&seed].normal;
        let mat_seed = geoms[&seed].material;
        let mut chart_faces = vec![seed];
        let mut n_sum = [
            n_seed[0] * geoms[&seed].area,
            n_seed[1] * geoms[&seed].area,
            n_seed[2] * geoms[&seed].area,
        ];
        let mut frontier = BTreeSet::<FaceId>::new();
        if let Some(nbs) = adjacency.get(&seed) {
            for &nb in nbs {
                if !assigned.contains(&nb) {
                    frontier.insert(nb);
                }
            }
        }
        while let Some(cand) = frontier.pop_first() {
            if assigned.contains(&cand) {
                continue;
            }
            let cg = &geoms[&cand];
            if cg.material != mat_seed || dot(n_seed, cg.normal) < cos_limit {
                continue;
            }
            let adjacent_ok = adjacency.get(&cand).is_some_and(|nbs| {
                nbs.iter().any(|nb| {
                    chart_faces.contains(nb) && dot(geoms[nb].normal, cg.normal) >= cos_limit
                })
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
            if dot(cg.normal, trial_n) < 0.25
                || chart_faces
                    .iter()
                    .any(|cf| dot(geoms[cf].normal, trial_n) < 0.25)
            {
                continue;
            }
            assigned.insert(cand);
            chart_faces.push(cand);
            n_sum = trial_sum;
            if let Some(nbs) = adjacency.get(&cand) {
                for &nb in nbs {
                    if !assigned.contains(&nb) {
                        frontier.insert(nb);
                    }
                }
            }
        }
        raw_charts.push(chart_faces);
    }

    let mut charts: Vec<ProjectedChart> = Vec::new();
    for raw in raw_charts {
        project_chart_or_split(mesh, raw, &geoms, &mut charts)?;
    }

    // Sort charts deterministically descending by height, then width, then first FaceId.
    charts.sort_by(|a, b| {
        b.height
            .total_cmp(&a.height)
            .then(b.width.total_cmp(&a.width))
            .then(a.first_face.cmp(&b.first_face))
    });

    let margin = f64::from(options.margin);
    let half_m = margin * 0.5;
    let sum_bbox_area: f64 = charts.iter().map(|c| c.width * c.height).sum();
    let max_any_dim: f64 = charts
        .iter()
        .map(|c| c.width.max(c.height))
        .fold(0.0_f64, f64::max);
    if sum_bbox_area <= 0.0 || max_any_dim <= 0.0 || margin >= 1.0 {
        return Err(invalid("degenerate UV charts or excessive margin"));
    }

    let mut s_hi = (1.0 / sum_bbox_area)
        .sqrt()
        .min((1.0 - margin) / max_any_dim);
    if !s_hi.is_finite() || s_hi <= 0.0 {
        return Err(invalid("margin exceeds available UV tile space"));
    }

    let mut s_lo = 0.0_f64;
    for _ in 0..32 {
        let mid = 0.5 * (s_lo + s_hi);
        if pack_skyline(&charts, mid, margin).is_some() {
            s_lo = mid;
        } else {
            s_hi = mid;
        }
    }
    if s_lo <= 0.0 {
        return Err(invalid(
            "unable to pack UV charts within tile with requested margin",
        ));
    }
    let s_max = s_lo * (1.0 - 1e-6);
    let packed_scale = match options.texel_density {
        Some(td) => (f64::from(td) / f64::from(options.texture_size)).min(s_max),
        None => s_max,
    };
    let placements = pack_skyline(&charts, packed_scale, margin)
        .or_else(|| pack_skyline(&charts, s_lo, margin))
        .ok_or_else(|| invalid("skyline UV packing failed at computed scale"))?;

    // Write packed corner_uvs.
    let mut chart_of = BTreeMap::<FaceId, usize>::new();
    for (ci, (chart, place)) in charts.iter().zip(&placements).enumerate() {
        for &fid in &chart.faces {
            chart_of.insert(fid, ci);
            let src = &chart.corner_uvs[&fid];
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
    let touched_edges: BTreeSet<[VertexId; 2]> = edge_faces.keys().copied().collect();
    let mut incident_all = BTreeMap::<[VertexId; 2], Vec<Option<usize>>>::new();
    for (&fid, f) in &mesh.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            let ek = key([f.vertices[i], f.vertices[j]]);
            if touched_edges.contains(&ek) {
                incident_all
                    .entry(ek)
                    .or_default()
                    .push(chart_of.get(&fid).copied());
            }
        }
    }
    for e in mesh.edges.values_mut() {
        let ek = key(e.vertices);
        if let Some(owners) = incident_all.get(&ek) {
            e.seam = owners.len() != 2 || owners[0].is_none() || owners[0] != owners[1];
        }
    }

    let mut report = inspect_smart_uv_report(mesh, faces, options.texture_size);
    report.chart_count = charts.len();
    report.packed_scale = packed_scale as f32;
    Ok(report)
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
    let mut uv_tris = Vec::<[[f64; 2]; 3]>::new();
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
        if let Ok(pairs) = f.boundary_corner_pairs() {
            for (i, j) in pairs {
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
            }
        }
        if let Ok(tris) = face_triangles(mesh, f) {
            for t in tris {
                let p = t.map(|i| mesh.vertices[&f.vertices[i]]);
                let c = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                let w_area = dot(c, c).sqrt() * 0.5;
                let u = t.map(|i| f.corner_uvs[i].map(f64::from));
                let u_area = (turn2d(u[0], u[1], u[2]) * 0.5).abs();
                total_world_area += w_area;
                total_uv_area += u_area;
                total_tile_area += poly_area2d(&clip_poly2d(ccw2d(u).to_vec(), &tile));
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
