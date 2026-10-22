//! Bounded disk parameterization using a convex boundary and uniform positive
//! harmonic weights. This is a Tutte-style map, not an angle-preserving LSCM map.
use super::*;
pub(super) struct Chart {
    pub faces: Vec<FaceId>,
    pub corners: Vec<(FaceId, usize)>,
    pub nodes: Vec<usize>,
    pub triangles: Vec<[usize; 3]>,
    pub triangle_faces: Vec<FaceId>,
    pub positions: Vec<[f32; 3]>,
}
fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}
pub(super) fn charts(
    m: &PolyMesh,
    fs: &[FaceId],
    channel: Option<u32>,
) -> Result<Vec<Chart>, ModelError> {
    validate(m)?;
    if fs.is_empty()
        || fs.len() > 2048
        || fs.iter().copied().collect::<BTreeSet<_>>().len() != fs.len()
        || fs.iter().any(|f| !m.faces.contains_key(f))
    {
        return Err(invalid("UV selection requires 1..2048 unique live faces"));
    }
    if channel.is_some_and(|c| c > 1) {
        return Err(invalid("UV channel must be 0 or 1"));
    }
    let fs = fs.iter().copied().collect::<BTreeSet<_>>();
    let seams = m
        .edges
        .values()
        .filter(|e| e.seam)
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    let mut corners = vec![];
    let mut ids = BTreeMap::new();
    let mut edges = BTreeMap::<[VertexId; 2], Vec<(FaceId, usize, usize)>>::new();
    for &id in &fs {
        let f = &m.faces[&id];
        if channel == Some(1) && !m.game_attributes.uv1.contains_key(&id) {
            return Err(invalid("diagnostics selected face missing UV1"));
        }
        for i in 0..f.vertices.len() {
            ids.insert((id, i), corners.len());
            corners.push((id, i));
        }
        for (i, j) in f.boundary_corner_pairs()? {
            edges
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push((id, i, j));
        }
    }
    let mut parent = (0..corners.len()).collect::<Vec<_>>();
    let mut face_neighbors = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for (edge, ends) in edges {
        if ends.len() > 2 {
            return Err(invalid("UV charts require manifold edges"));
        }
        if ends.len() != 2 || seams.contains(&edge) {
            continue;
        }
        let (a, i, j) = ends[0];
        let (b, k, l) = ends[1];
        let fa = &m.faces[&a];
        let fb = &m.faces[&b];
        let other = if fa.vertices[i] == fb.vertices[k] {
            [k, l]
        } else {
            [l, k]
        };
        let uv = |id: FaceId, c: usize| {
            if channel == Some(1) {
                m.game_attributes.uv1[&id][c]
            } else {
                m.faces[&id].corner_uvs[c]
            }
        };
        if channel.is_some() && (uv(a, i) != uv(b, other[0]) || uv(a, j) != uv(b, other[1])) {
            continue;
        }
        for (x, y) in [
            (ids[&(a, i)], ids[&(b, other[0])]),
            (ids[&(a, j)], ids[&(b, other[1])]),
        ] {
            let x = find(&mut parent, x);
            let y = find(&mut parent, y);
            parent[y] = x;
        }
        face_neighbors.entry(a).or_default().push(b);
        face_neighbors.entry(b).or_default().push(a);
    }
    let mut pending = fs;
    let mut result = vec![];
    let mut total = 0;
    while let Some(first) = pending.pop_first() {
        let mut faces = vec![first];
        let mut next = 0;
        while next < faces.len() {
            for &f in face_neighbors.get(&faces[next]).into_iter().flatten() {
                if pending.remove(&f) {
                    faces.push(f);
                }
            }
            next += 1;
        }
        faces.sort();
        let mut chart = Chart {
            faces: faces.clone(),
            corners: vec![],
            nodes: vec![],
            triangles: vec![],
            triangle_faces: vec![],
            positions: vec![],
        };
        let mut local = BTreeMap::new();
        let mut corner_nodes = BTreeMap::new();
        for id in faces {
            let f = &m.faces[&id];
            for i in 0..f.vertices.len() {
                let root = find(&mut parent, ids[&(id, i)]);
                let n = *local.entry(root).or_insert_with(|| {
                    chart.positions.push(m.vertices[&f.vertices[i]]);
                    chart.positions.len() - 1
                });
                chart.corners.push((id, i));
                chart.nodes.push(n);
                corner_nodes.insert((id, i), n);
            }
            for t in face_triangles(m, f)? {
                chart.triangles.push(t.map(|i| corner_nodes[&(id, i)]));
                chart.triangle_faces.push(id);
                total += 1;
                if total > 2048 {
                    return Err(unsupported("UV operation triangle budget 2048"));
                }
            }
        }
        result.push(chart);
    }
    Ok(result)
}
pub(super) fn flatten(c: &Chart) -> Result<Vec<[f64; 2]>, ModelError> {
    let n = c.positions.len();
    if n > 512 {
        return Err(unsupported("disk chart vertex budget 512"));
    }
    let mut edges = BTreeMap::<[usize; 2], Vec<[usize; 2]>>::new();
    let mut neighbors = vec![BTreeSet::new(); n];
    for t in &c.triangles {
        for i in 0..3 {
            let e = [t[i], t[(i + 1) % 3]];
            let mut k = e;
            k.sort();
            edges.entry(k).or_default().push(e);
            neighbors[e[0]].insert(e[1]);
            neighbors[e[1]].insert(e[0]);
        }
    }
    if n as isize - edges.len() as isize + c.triangles.len() as isize != 1 {
        return Err(unsupported(
            "unwrap requires disk charts; mark seams to open closed or holed surfaces",
        ));
    }
    let mut boundary = BTreeMap::new();
    for e in edges.values() {
        if e.len() == 1 {
            if boundary.insert(e[0][0], e[0][1]).is_some() {
                return Err(invalid("nonmanifold disk boundary"));
            }
        } else if e.len() != 2 || e[0] != [e[1][1], e[1][0]] {
            return Err(invalid(
                "disk triangles require consistent manifold winding",
            ));
        }
    }
    let start = *boundary
        .keys()
        .next()
        .ok_or_else(|| invalid("disk needs a boundary"))?;
    let mut ring = vec![start];
    let mut at = boundary[&start];
    while at != start {
        if ring.contains(&at) || ring.len() >= boundary.len() {
            return Err(invalid("disk needs one simple boundary"));
        }
        ring.push(at);
        at = *boundary
            .get(&at)
            .ok_or_else(|| invalid("open disk boundary"))?;
    }
    if ring.len() != boundary.len() || ring.len() < 3 {
        return Err(invalid("disk needs one simple boundary"));
    }
    let lengths = (0..ring.len())
        .map(|i| {
            let d = sub(
                c.positions[ring[i]],
                c.positions[ring[(i + 1) % ring.len()]],
            );
            dot(d, d).sqrt()
        })
        .collect::<Vec<_>>();
    let perimeter = lengths.iter().sum::<f64>();
    if !perimeter.is_finite() || perimeter <= 0. || lengths.iter().any(|&l| l <= perimeter * 1e-12)
    {
        return Err(invalid("degenerate disk boundary"));
    }
    let mut uv = vec![[0.; 2]; n];
    let mut distance = 0.;
    for (i, &v) in ring.iter().enumerate() {
        let angle = std::f64::consts::TAU * distance / perimeter;
        uv[v] = [angle.cos(), angle.sin()];
        distance += lengths[i];
    }
    let interior = (0..n)
        .filter(|i| !boundary.contains_key(i))
        .collect::<Vec<_>>();
    let indices = interior
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i))
        .collect::<BTreeMap<_, _>>();
    let count = interior.len();
    let mut a = vec![vec![0.; count + 2]; count];
    for (i, &v) in interior.iter().enumerate() {
        a[i][i] = neighbors[v].len() as f64;
        for &w in &neighbors[v] {
            if let Some(&j) = indices.get(&w) {
                a[i][j] -= 1.;
            } else {
                a[i][count] += uv[w][0];
                a[i][count + 1] += uv[w][1];
            }
        }
    }
    // Deterministic Gaussian elimination with partial pivoting, two RHS columns.
    for i in 0..count {
        let pivot = (i..count)
            .max_by(|&j, &k| a[j][i].abs().total_cmp(&a[k][i].abs()))
            .unwrap();
        a.swap(i, pivot);
        let value = a[i][i];
        if !value.is_finite() || value.abs() < 1e-12 {
            return Err(invalid("singular disk harmonic system"));
        }
        for item in &mut a[i][i..] {
            *item /= value;
        }
        let (above, below) = a.split_at_mut(i + 1);
        let pivot = &above[i];
        for row in below {
            let factor = row[i];
            for (item, &p) in row[i..].iter_mut().zip(&pivot[i..]) {
                *item -= factor * p;
            }
        }
    }
    for i in (0..count).rev() {
        for k in 0..2 {
            let value = a[i][count + k]
                - (i + 1..count)
                    .map(|j| a[i][j] * uv[interior[j]][k])
                    .sum::<f64>();
            uv[interior[i]][k] = value;
        }
    }
    for &v in &interior {
        for (k, &coordinate) in uv[v].iter().enumerate() {
            let average =
                neighbors[v].iter().map(|&w| uv[w][k]).sum::<f64>() / neighbors[v].len() as f64;
            if !coordinate.is_finite() || (average - coordinate).abs() > 1e-9 {
                return Err(invalid("disk harmonic solve residual exceeds 1e-9"));
            }
        }
    }
    for t in &c.triangles {
        let [a, b, c] = t.map(|i| uv[i]);
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if !area.is_finite() || area <= 1e-12 {
            return Err(unsupported(
                "disk parameterization folds or collapses a triangle",
            ));
        }
    }
    Ok(uv)
}
/// Existing seams and selection boundaries define charts. This direct helper
/// does not modify seams; the public game planner marks resulting UV discontinuities.
/// UVs are packed in deterministic square cells with equal chart scale. Channels
/// other than the requested channel and all mesh attributes remain untouched.
pub fn unwrap(
    m: &mut PolyMesh,
    fs: &[FaceId],
    channel: u32,
    padding: f32,
) -> Result<(), ModelError> {
    if channel > 1 || !padding.is_finite() || !(0.0..0.25).contains(&padding) {
        return Err(invalid("disk UV needs channel 0/1 and padding 0..0.25"));
    }
    let charts = charts(m, fs, None)?;
    let cells = (charts.len() as f64).sqrt().ceil() as usize;
    let cell = 1. / cells as f64;
    if 2. * padding as f64 >= cell {
        return Err(invalid("disk chart padding consumes packing cell"));
    }
    let mut updates = BTreeMap::<FaceId, Vec<[f32; 2]>>::new();
    for (i, c) in charts.iter().enumerate() {
        let uv = flatten(c)?;
        let packed = uv
            .iter()
            .map(|uv| {
                std::array::from_fn::<_, 2, _>(|k| {
                    let origin = if k == 0 { i % cells } else { i / cells };
                    (origin as f64 * cell
                        + padding as f64
                        + (uv[k] + 1.) * 0.5 * (cell - 2. * padding as f64))
                        as f32
                })
            })
            .collect::<Vec<_>>();
        for t in &c.triangles {
            let [a, b, c] = t.map(|v| packed[v].map(f64::from));
            if (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) <= 0. {
                return Err(unsupported(
                    "represented f32 UV triangle collapses or folds",
                ));
            }
        }
        for (&(id, corner), &node) in c.corners.iter().zip(&c.nodes) {
            let target = updates
                .entry(id)
                .or_insert_with(|| vec![[0.; 2]; m.faces[&id].vertices.len()]);
            target[corner] = packed[node];
        }
    }
    for (id, uv) in updates {
        if channel == 0 {
            m.faces.get_mut(&id).unwrap().corner_uvs = uv;
        } else {
            m.game_attributes.uv1.insert(id, uv);
        }
    }
    Ok(())
}
