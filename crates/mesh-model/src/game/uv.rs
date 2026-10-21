use super::*;
fn channel(c: u32) -> Result<(), ModelError> {
    if c > 1 {
        Err(unsupported("UV channels are 0 and 1"))
    } else {
        Ok(())
    }
}
fn get(m: &PolyMesh, id: FaceId, c: u32) -> Result<Vec<[f32; 2]>, ModelError> {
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
fn set(m: &mut PolyMesh, id: FaceId, c: u32, uv: Vec<[f32; 2]>) {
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
    channel(c)?;
    if !padding.is_finite() || !(0.0..0.25).contains(&padding) {
        return Err(invalid("UV padding must be in 0..0.25"));
    }
    if unwrap {
        for &id in fs {
            let f = &m.faces[&id];
            face_projection(m, f)?; // Face-chart unwrap is intentionally planar.
            let n = normal(m, f)?;
            let origin = m.vertices[&f.vertices[0]];
            let u = unit(sub(m.vertices[&f.vertices[1]], origin))?;
            let v = unit(cross(n, u))?;
            let uv = f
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
        let uv = get(m, id, c)?;
        for (i, j) in f.boundary_corner_pairs()? {
            let pair = key([f.vertices[i], f.vertices[j]]);
            let ends = if pair[0] == f.vertices[i] {
                [uv[i], uv[j]]
            } else {
                [uv[j], uv[i]]
            };
            if let Some((other, old)) = edges.insert(pair, (id, ends))
                && !unwrap
                && !seams.contains(&pair)
                && old == ends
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
                    if pending.remove(n) {
                        todo.push(*n);
                    }
                }
            }
        }
        islands.push(island);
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
        for e in m.edges.values_mut() {
            if pairs.contains(&key(e.vertices)) {
                e.seam = true;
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
