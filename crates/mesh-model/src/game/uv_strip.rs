use super::uv::{channel, get, set};
use super::*;

pub(super) fn default_rows() -> u32 {
    1
}
pub(super) fn is_default_rows(rows: &u32) -> bool {
    *rows == 1
}

/// Develop a strip or rectangular band of planar convex quads across its hinges.
#[allow(clippy::too_many_arguments)]
pub(super) fn unfold_strip(
    m: &mut PolyMesh,
    fs: &[FaceId],
    c: u32,
    texture_size: [u32; 2],
    pixels_per_unit: f64,
    start_edge: [[f64; 3]; 2],
    anchor: [f64; 3],
    seam_edge: Option<[[f64; 3]; 2]>,
    rows: u32,
    seam_path: &[[f64; 3]],
) -> Result<(), ModelError> {
    channel(c)?;
    if rows == 0
        || rows > 1024
        || rows == 1 && !seam_path.is_empty()
        || rows > 1 && seam_edge.is_some()
    {
        return Err(invalid("invalid rows or seam controls"));
    }
    if fs.is_empty() || fs.len() > 1024 {
        return Err(unsupported("unfold_uv_strip requires 1..1024 faces"));
    }
    if !pixels_per_unit.is_finite()
        || pixels_per_unit <= 0.
        || texture_size.iter().any(|&x| x == 0 || x > 65536)
        || start_edge
            .iter()
            .flatten()
            .chain(anchor.iter())
            .chain(seam_edge.iter().flatten().flatten())
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "finite controls, positive density and texture dimensions 1..65536 required",
        ));
    }
    let mut edges = BTreeMap::<[VertexId; 2], Vec<(FaceId, usize)>>::new();
    let mut vertices = BTreeSet::new();
    for &id in fs {
        let f = &m.faces[&id];
        if f.vertices.len() != 4 || f.boundary_corner_pairs()?.len() != 4 {
            return Err(invalid("unfold_uv_strip requires quads without holes"));
        }
        get(m, id, c)?;
        face_projection(m, f)?;
        let n = normal(m, f)?;
        for i in 0..4 {
            let a = m.vertices[&f.vertices[i]];
            let b = m.vertices[&f.vertices[(i + 1) % 4]];
            let d = m.vertices[&f.vertices[(i + 2) % 4]];
            if dot(cross(sub(b, a), sub(d, b)), n) <= 0. {
                return Err(invalid(
                    "unfold_uv_strip requires consistently wound convex planar quads",
                ));
            }
            vertices.insert(f.vertices[i]);
            edges
                .entry(key([f.vertices[i], f.vertices[(i + 1) % 4]]))
                .or_default()
                .push((id, i));
        }
    }
    let resolve = |p: [f64; 3]| -> Result<VertexId, ModelError> {
        let found = vertices
            .iter()
            .copied()
            .filter(|v| m.vertices[v].map(f64::from) == p)
            .collect::<Vec<_>>();
        if found.len() != 1 {
            return Err(invalid(
                "authored position must identify exactly one selected vertex",
            ));
        }
        Ok(found[0])
    };
    let a = resolve(start_edge[0])?;
    let b = resolve(start_edge[1])?;
    let start = key([a, b]);
    let Some(seed_entries) = edges.get(&start) else {
        return Err(invalid("start_edge must be a selection boundary edge"));
    };
    if a == b || seed_entries.len() != 1 {
        return Err(invalid("start_edge must be a selection boundary edge"));
    }
    let seed = seed_entries[0].0;
    let anchor_id = resolve(anchor)?;
    let seed_face = &m.faces[&seed];
    let Some(anchor_corner) = seed_face.vertices.iter().position(|&v| v == anchor_id) else {
        return Err(invalid("anchor must be a corner of the seed face"));
    };
    let anchor_uv = get(m, seed, c)?[anchor_corner];
    let seam = seam_edge
        .map(|p| -> Result<[VertexId; 2], ModelError> { Ok(key([resolve(p[0])?, resolve(p[1])?])) })
        .transpose()?;
    let mut seams = BTreeSet::new();
    if let Some(edge) = seam {
        seams.insert(edge);
    }
    if rows > 1 && !seam_path.is_empty() {
        if seam_path.len() != rows as usize + 1 {
            return Err(invalid("seam_path must contain rows + 1 positions"));
        }
        let path = seam_path
            .iter()
            .map(|&p| resolve(p))
            .collect::<Result<Vec<_>, _>>()?;
        if path.iter().copied().collect::<BTreeSet<_>>().len() != path.len() {
            return Err(invalid("seam_path must be simple"));
        }
        for pair in path.windows(2) {
            let edge = key([pair[0], pair[1]]);
            if edges.get(&edge).is_none_or(|inc| inc.len() != 2) {
                return Err(invalid("seam_path requires selected internal edges"));
            }
            seams.insert(edge);
        }
    }
    let mut adjacency = BTreeMap::<FaceId, Vec<(FaceId, [VertexId; 2])>>::new();
    let mut internal_count = 0;
    for (&edge, inc) in &edges {
        if inc.len() > 2 {
            return Err(invalid("nonmanifold strip edge"));
        }
        if inc.len() == 2 {
            internal_count += 1;
            let (f, i) = inc[0];
            let (g, j) = inc[1];
            if m.faces[&f].vertices[i] != m.faces[&g].vertices[(j + 1) % 4] {
                return Err(invalid("inconsistent strip winding"));
            }
            if !seams.contains(&edge) {
                adjacency.entry(f).or_default().push((g, edge));
                adjacency.entry(g).or_default().push((f, edge));
            }
        }
    }
    if rows == 1 {
        let cycle = internal_count == fs.len();
        if internal_count != fs.len() - 1 && !cycle {
            return Err(invalid("selection must be one path or cycle"));
        }
        if cycle != seam.is_some()
            || seam.is_some_and(|e| edges.get(&e).is_none_or(|x| x.len() != 2))
        {
            return Err(invalid(
                "exactly cycles require one selected internal seam_edge",
            ));
        }
        if vertices.len()
            != if cycle {
                2 * fs.len()
            } else {
                2 * fs.len() + 2
            }
        {
            return Err(invalid("strip has pinched or extra welded vertices"));
        }
        for &id in fs {
            let internal = edges
                .values()
                .filter(|inc| inc.len() == 2 && inc.iter().any(|x| x.0 == id))
                .flat_map(|inc| inc.iter().filter(|x| x.0 == id).map(|x| x.1))
                .collect::<Vec<_>>();
            if internal.len() > 2 || internal.len() == 2 && (internal[0] + 2) % 4 != internal[1] {
                return Err(invalid("strip interior edges must be opposite"));
            }
        }
    } else {
        validate_grid(m, fs, &edges, &adjacency, &seams, rows, seed)?;
    }
    // Face-local coordinates are carried across an oriented common edge. This
    // retains the seam's two independent corner domains, including its endpoints.
    let mut mapped = develop(
        m,
        fs,
        &adjacency,
        seed,
        anchor_id,
        a,
        b,
        (rows > 1).then_some(pixels_per_unit),
    )?;
    if rows > 1 {
        canonicalize(m, &adjacency, &mut mapped, seed, anchor_id, pixels_per_unit)?;
    }
    let output = represent_uvs(m, &mapped, anchor_uv, texture_size, pixels_per_unit)?;
    for (&edge, inc) in &edges {
        if inc.len() == 2 && !seams.contains(&edge) {
            for vertex in edge {
                let corner = |id| {
                    m.faces[&id]
                        .vertices
                        .iter()
                        .position(|&v| v == vertex)
                        .unwrap()
                };
                if output[&inc[0].0][corner(inc[0].0)].map(f32::to_bits)
                    != output[&inc[1].0][corner(inc[1].0)].map(f32::to_bits)
                {
                    return Err(invalid("represented strip is discontinuous"));
                }
            }
        }
    }
    validate_overlap(fs, &output)?;
    for (&id, uv) in &output {
        set(m, id, c, uv.clone());
    }
    for e in m.edges.values_mut() {
        let edge = key(e.vertices);
        if seams.contains(&edge) {
            e.seam = true;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn develop(
    m: &PolyMesh,
    fs: &[FaceId],
    adjacency: &BTreeMap<FaceId, Vec<(FaceId, [VertexId; 2])>>,
    seed: FaceId,
    anchor_id: VertexId,
    a: VertexId,
    b: VertexId,
    density: Option<f64>,
) -> Result<BTreeMap<FaceId, Vec<[f64; 2]>>, ModelError> {
    let mut mapped = BTreeMap::<FaceId, Vec<[f64; 2]>>::new();
    let seed_face = &m.faces[&seed];
    let n = normal(m, seed_face)?;
    let u = unit(sub(m.vertices[&b], m.vertices[&a]))?;
    let v = unit(cross(n, u))?;
    mapped.insert(
        seed,
        seed_face
            .vertices
            .iter()
            .map(|id| {
                let d = sub(m.vertices[id], m.vertices[&anchor_id]);
                [dot(d, u), dot(d, v)]
            })
            .collect(),
    );
    let mut todo = vec![seed];
    while let Some(id) = todo.pop() {
        for &(other, edge) in adjacency.get(&id).into_iter().flatten() {
            if mapped.contains_key(&other) && density.is_none() {
                continue;
            }
            let f = &m.faces[&other];
            let i = (0..4)
                .find(|&i| key([f.vertices[i], f.vertices[(i + 1) % 4]]) == edge)
                .unwrap();
            let x = f.vertices[i];
            let y = f.vertices[(i + 1) % 4];
            let prior = &m.faces[&id];
            let qx = mapped[&id][prior.vertices.iter().position(|&v| v == x).unwrap()];
            let qy = mapped[&id][prior.vertices.iter().position(|&v| v == y).unwrap()];
            let dx = qy[0] - qx[0];
            let dy = qy[1] - qx[1];
            let len = dx.hypot(dy);
            let ux = unit(sub(m.vertices[&y], m.vertices[&x]))?;
            let vy = unit(cross(normal(m, f)?, ux))?;
            let q = f
                .vertices
                .iter()
                .map(|z| {
                    let d = sub(m.vertices[z], m.vertices[&x]);
                    let along = dot(d, ux);
                    let across = dot(d, vy);
                    [
                        qx[0] + (along * dx - across * dy) / len,
                        qx[1] + (along * dy + across * dx) / len,
                    ]
                })
                .collect::<Vec<_>>();
            let mut q = q;
            q[i] = qx;
            q[(i + 1) % 4] = qy;
            if let Some(prior) = mapped.get(&other) {
                for (corner, (predicted, retained)) in q.iter().zip(prior).enumerate() {
                    check_path_agreement(
                        id,
                        other,
                        f.vertices[corner],
                        *predicted,
                        *retained,
                        density.unwrap(),
                    )?;
                }
                continue;
            }
            mapped.insert(other, q);
            todo.push(other);
        }
    }
    if mapped.len() != fs.len() {
        return Err(invalid("disconnected strip"));
    }
    Ok(mapped)
}

fn represent_uvs(
    m: &PolyMesh,
    mapped: &BTreeMap<FaceId, Vec<[f64; 2]>>,
    anchor_uv: [f32; 2],
    texture_size: [u32; 2],
    pixels_per_unit: f64,
) -> Result<BTreeMap<FaceId, Vec<[f32; 2]>>, ModelError> {
    let mut output = BTreeMap::new();
    for (&id, q) in mapped {
        let mut uv = Vec::new();
        for p in q {
            let exact = std::array::from_fn::<_, 2, _>(|k| {
                f64::from(anchor_uv[k]) + p[k] * pixels_per_unit / f64::from(texture_size[k])
            });
            let target = if p[0] == 0. && p[1] == 0. {
                anchor_uv
            } else {
                exact.map(|x| x as f32)
            };
            if (0..2).any(|k| {
                !target[k].is_finite()
                    || (f64::from(target[k]) - exact[k]).abs() * f64::from(texture_size[k]) > 1e-4
            }) {
                return Err(invalid(
                    "unfold_uv_strip target is not representable within 0.0001 pixel",
                ));
            }
            uv.push(target);
        }
        for t in face_triangles(m, &m.faces[&id])? {
            let p = t.map(|i| q[i]);
            let r = t.map(|i| uv[i].map(f64::from));
            let world = t.map(|i| m.vertices[&m.faces[&id].vertices[i]]);
            let wx = sub(world[1], world[0]);
            let wy = sub(world[2], world[0]);
            let length = dot(wx, wx).sqrt();
            let flat_x = [p[1][0] - p[0][0], p[1][1] - p[0][1]];
            let flat_length = flat_x[0].hypot(flat_x[1]);
            let direction = flat_x.map(|x| x / flat_length);
            let along = dot(wx, wy) / length;
            let cross_world = cross(wx, wy);
            let across = dot(cross_world, cross_world).sqrt() / length;
            let x = direction.map(|x| x * length * pixels_per_unit);
            let y = [
                direction[0] * along - direction[1] * across,
                direction[1] * along + direction[0] * across,
            ]
            .map(|x| x * pixels_per_unit);
            let det = x[0] * y[1] - x[1] * y[0];
            let dx = std::array::from_fn::<_, 2, _>(|k| {
                (r[1][k] - r[0][k]) * f64::from(texture_size[k]) - x[k]
            });
            let dy = std::array::from_fn::<_, 2, _>(|k| {
                (r[2][k] - r[0][k]) * f64::from(texture_size[k]) - y[k]
            });
            let area = (r[1][0] - r[0][0]) * (r[2][1] - r[0][1])
                - (r[1][1] - r[0][1]) * (r[2][0] - r[0][0]);
            let mut error = 0f64;
            for k in 0..2 {
                error = error
                    .hypot((dx[k] * y[1] - dy[k] * x[1]) / det)
                    .hypot((dy[k] * x[0] - dx[k] * y[0]) / det);
            }
            if area <= 0. || !error.is_finite() || error > 1e-4 {
                return Err(unsupported(
                    "represented UV gradient exceeds relative tolerance 1e-4 or folds",
                ));
            }
        }
        output.insert(id, uv);
    }
    Ok(output)
}

// Strictly convex, positively wound polygons overlap in area unless a supporting
// edge separates them. Use exact orientation signs for the stored f32 values.
fn validate_overlap(
    fs: &[FaceId],
    output: &BTreeMap<FaceId, Vec<[f32; 2]>>,
) -> Result<(), ModelError> {
    for q in output.values() {
        if (0..4).any(|i| orient(q[i], q[(i + 1) % 4], q[(i + 2) % 4]) <= 0) {
            return Err(invalid("represented strip quad is not strictly convex"));
        }
    }
    let bounds: Vec<_> = fs
        .iter()
        .map(|face| {
            let points = &output[face];
            [0, 1].map(|k| {
                points
                    .iter()
                    .map(|p| p[k])
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), x| {
                        (lo.min(x), hi.max(x))
                    })
            })
        })
        .collect();
    for (i, &a) in fs.iter().enumerate() {
        for j in i + 1..fs.len() {
            if (0..2).any(|k| bounds[i][k].1 <= bounds[j][k].0 || bounds[j][k].1 <= bounds[i][k].0)
            {
                continue;
            }
            let b = fs[j];
            let qa = &output[&a];
            let qb = &output[&b];
            let separated = [(qa, qb), (qb, qa)].into_iter().any(|(q, other)| {
                (0..4).any(|j| other.iter().all(|&p| orient(q[j], q[(j + 1) % 4], p) <= 0))
            });
            if !separated {
                return Err(invalid("unfolded UV faces overlap"));
            }
        }
    }
    Ok(())
}

// Embed the cut corner complex in a unit square lattice. Requiring a complete
// rectangle and a one-to-one corner incidence excludes holes and welded fans.
fn validate_grid(
    m: &PolyMesh,
    fs: &[FaceId],
    edges: &BTreeMap<[VertexId; 2], Vec<(FaceId, usize)>>,
    adjacency: &BTreeMap<FaceId, Vec<(FaceId, [VertexId; 2])>>,
    seams: &BTreeSet<[VertexId; 2]>,
    rows: u32,
    seed: FaceId,
) -> Result<(), ModelError> {
    let reject = || {
        invalid(
            "selection after cutting must be a regular rectangular grid with the requested rows",
        )
    };
    let mut grid = BTreeMap::from([(seed, [[0i32, 0], [1, 0], [1, 1], [0, 1]])]);
    let mut todo = vec![seed];
    while let Some(id) = todo.pop() {
        for &(other, edge) in adjacency.get(&id).into_iter().flatten() {
            let face = &m.faces[&other];
            let i = (0..4)
                .find(|&i| key([face.vertices[i], face.vertices[(i + 1) % 4]]) == edge)
                .unwrap();
            let prior = &m.faces[&id];
            let x = grid[&id][prior
                .vertices
                .iter()
                .position(|v| *v == face.vertices[i])
                .unwrap()];
            let y = grid[&id][prior
                .vertices
                .iter()
                .position(|v| *v == face.vertices[(i + 1) % 4])
                .unwrap()];
            let delta = [y[0] - x[0], y[1] - x[1]];
            let left = [-delta[1], delta[0]];
            let mut q = [[0; 2]; 4];
            q[i] = x;
            q[(i + 1) % 4] = y;
            q[(i + 2) % 4] = [y[0] + left[0], y[1] + left[1]];
            q[(i + 3) % 4] = [x[0] + left[0], x[1] + left[1]];
            if let Some(old) = grid.get(&other) {
                if old != &q {
                    return Err(reject());
                }
            } else {
                grid.insert(other, q);
                todo.push(other);
            }
        }
    }
    if grid.len() != fs.len() {
        return Err(reject());
    }
    let mut cells = BTreeSet::new();
    let mut at = BTreeMap::<[i32; 2], BTreeMap<VertexId, usize>>::new();
    let mut locations = BTreeMap::<VertexId, BTreeSet<[i32; 2]>>::new();
    for (&id, q) in &grid {
        let cell = [
            q.iter().map(|p| p[0]).min().unwrap(),
            q.iter().map(|p| p[1]).min().unwrap(),
        ];
        if !cells.insert(cell) {
            return Err(reject());
        }
        for (i, &p) in q.iter().enumerate() {
            let v = m.faces[&id].vertices[i];
            *at.entry(p).or_default().entry(v).or_default() += 1;
            locations.entry(v).or_default().insert(p);
        }
    }
    let lo = [0, 1].map(|k| at.keys().map(|p| p[k]).min().unwrap());
    let hi = [0, 1].map(|k| at.keys().map(|p| p[k]).max().unwrap());
    let size = [hi[0] - lo[0], hi[1] - lo[1]];
    if !size.contains(&(rows as i32)) || size[0] as usize * size[1] as usize != fs.len() {
        return Err(reject());
    }
    for (&p, vs) in &at {
        let expected = (if p[0] == lo[0] || p[0] == hi[0] { 1 } else { 2 })
            * (if p[1] == lo[1] || p[1] == hi[1] { 1 } else { 2 });
        if vs.len() != 1 || vs.values().sum::<usize>() != expected {
            return Err(reject());
        }
    }
    let seam_vertices = seams.iter().flatten().copied().collect::<BTreeSet<_>>();
    for (&v, places) in &locations {
        if places.len() != if seam_vertices.contains(&v) { 2 } else { 1 } {
            return Err(reject());
        }
        if places.len() == 2 {
            let p = places.iter().copied().collect::<Vec<_>>();
            let across = (0..2).any(|k| {
                p[0][1 - k] == p[1][1 - k]
                    && p[0][k] == lo[k]
                    && p[1][k] == hi[k]
                    && size[1 - k] == rows as i32
            });
            if !across {
                return Err(reject());
            }
        }
    }
    if !seams.is_empty() {
        // The two endpoints must lie on the original two boundary rims; all
        // intermediate path vertices are interior before the cut.
        for &v in &seam_vertices {
            let boundary = edges
                .iter()
                .filter(|(e, inc)| inc.len() == 1 && e.contains(&v))
                .count();
            let seam_degree = seams.iter().filter(|e| e.contains(&v)).count();
            if boundary != if seam_degree == 1 { 2 } else { 0 } {
                return Err(reject());
            }
        }
    }
    Ok(())
}

fn check_path_agreement(
    from: FaceId,
    to: FaceId,
    vertex: VertexId,
    first: [f64; 2],
    second: [f64; 2],
    density: f64,
) -> Result<(), ModelError> {
    const TOLERANCE_PX: f64 = 0.0001;
    let discrepancy = (first[0] - second[0]).hypot(first[1] - second[1]) * density;
    if !discrepancy.is_finite() || discrepancy > TOLERANCE_PX {
        return Err(invalid(format!(
            "UV path conflict from face {} to face {}, vertex {}: discrepancy {discrepancy} pixels exceeds tolerance {TOLERANCE_PX} pixels",
            from.0, to.0, vertex.0
        )));
    }
    Ok(())
}

fn canonicalize(
    m: &PolyMesh,
    adjacency: &BTreeMap<FaceId, Vec<(FaceId, [VertexId; 2])>>,
    mapped: &mut BTreeMap<FaceId, Vec<[f64; 2]>>,
    seed: FaceId,
    anchor: VertexId,
    density: f64,
) -> Result<(), ModelError> {
    let mut seen = BTreeSet::new();
    let faces = mapped.keys().copied().collect::<Vec<_>>();
    for face in faces {
        for corner in 0..4 {
            if seen.contains(&(face, corner)) {
                continue;
            }
            let vertex = m.faces[&face].vertices[corner];
            let mut group = Vec::new();
            let mut todo = vec![face];
            while let Some(id) = todo.pop() {
                let i = m.faces[&id]
                    .vertices
                    .iter()
                    .position(|&v| v == vertex)
                    .unwrap();
                if !seen.insert((id, i)) {
                    continue;
                }
                group.push((id, i));
                for &(other, edge) in adjacency.get(&id).into_iter().flatten() {
                    if edge.contains(&vertex) {
                        todo.push(other);
                    }
                }
            }
            // Opposite panels at a four-way junction share only a corner.
            // Check their predictions too before choosing one stored value.
            for (i, &(a, ai)) in group.iter().enumerate() {
                for &(b, bi) in &group[i + 1..] {
                    check_path_agreement(a, b, vertex, mapped[&a][ai], mapped[&b][bi], density)?;
                }
            }
            let value = if vertex == anchor && group.iter().any(|&(id, _)| id == seed) {
                [0., 0.]
            } else {
                mapped[&face][corner]
            };
            for (id, i) in group {
                mapped.get_mut(&id).unwrap()[i] = value;
            }
        }
    }
    Ok(())
}
