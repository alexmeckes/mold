use super::*;
fn select(m: &PolyMesh, s: &BoundarySelector) -> Result<Vec<VertexId>, ModelError> {
    if !s.max_distance.is_finite() || s.max_distance <= 0. || s.near.iter().any(|x| !x.is_finite())
    {
        return Err(invalid("finite boundary query required"));
    }
    let loops = edit::boundary_loops(m, &m.faces.keys().copied().collect::<Vec<_>>())?;
    let mut ranked = loops
        .into_iter()
        .map(|r| {
            let center: [f32; 3] = std::array::from_fn(|k| {
                r.iter().map(|v| m.vertices[v][k] as f64).sum::<f64>() as f32 / r.len() as f32
            });
            let d = sub(center, s.near);
            (dot(d, d), r)
        })
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    if ranked.is_empty()
        || ranked[0].0 > (s.max_distance as f64).powi(2)
        || ranked.len() > 1 && (ranked[0].0 - ranked[1].0).abs() <= 1e-10 * (1. + ranked[0].0)
    {
        return Err(invalid("boundary query absent or ambiguous"));
    }
    Ok(ranked.remove(0).1)
}
fn quad(m: &mut PolyMesh, vs: Vec<VertexId>, mat: u32) -> Result<FaceId, ModelError> {
    let f = add_face(m, vs, vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]], mat)?;
    m.faces.get_mut(&f).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    Ok(f)
}
pub(super) fn bridge(
    m: &mut PolyMesh,
    a: &BoundarySelector,
    b: &BoundarySelector,
    segments: u32,
    twist: u32,
    mat: u32,
) -> Result<Vec<FaceId>, ModelError> {
    let a = select(m, a)?;
    let mut b = select(m, b)?;
    if a.len() != b.len()
        || a.iter().any(|v| b.contains(v))
        || !(1..=64).contains(&segments)
        || a.len() * segments as usize > 8192
    {
        return Err(invalid(
            "quad bridge requires disjoint equal loops and segments 1..64, faces <=8192",
        ));
    }
    if twist as usize >= b.len() {
        return Err(invalid("twist must be less than boundary length"));
    }
    b.reverse();
    b.rotate_left(twist as usize);
    let mut rings = vec![a.clone()];
    for i in 1..segments {
        let t = i as f32 / segments as f32;
        let mut r = vec![];
        for j in 0..a.len() {
            r.push(add_vertex(
                m,
                std::array::from_fn(|k| m.vertices[&a[j]][k] * (1. - t) + m.vertices[&b[j]][k] * t),
            )?);
        }
        rings.push(r);
    }
    rings.push(b);
    let mut fs = vec![];
    for i in 0..segments as usize {
        for j in 0..a.len() {
            let n = (j + 1) % a.len();
            fs.push(quad(
                m,
                vec![rings[i][n], rings[i][j], rings[i + 1][j], rings[i + 1][n]],
                mat,
            )?);
        }
    }
    Ok(fs)
}
pub(super) fn fill(
    m: &mut PolyMesh,
    s: &BoundarySelector,
    cols: u32,
    rows: u32,
    mat: u32,
) -> Result<Vec<FaceId>, ModelError> {
    if !(1..=64).contains(&cols) || !(1..=64).contains(&rows) {
        return Err(invalid("grid dimensions 1..64 required"));
    }
    let mut ring = select(m, s)?;
    ring.reverse();
    let nx = cols as usize;
    let ny = rows as usize;
    if ring.len() != 2 * (nx + ny) {
        return Err(invalid("grid perimeter must equal 2*(columns+rows)"));
    }
    // Choose four corners consistent with the requested side sample counts.
    let mut turns = vec![];
    for i in 0..ring.len() {
        let p = m.vertices[&ring[i]];
        let a = unit(sub(m.vertices[&ring[(i + ring.len() - 1) % ring.len()]], p))?;
        let b = unit(sub(m.vertices[&ring[(i + 1) % ring.len()]], p))?;
        turns.push(1. + dot(a, b));
    }
    let mut best = (f64::NEG_INFINITY, 0);
    for i in 0..ring.len() {
        let score = [0, nx, nx + ny, 2 * nx + ny]
            .iter()
            .map(|d| turns[(i + d) % ring.len()])
            .sum::<f64>();
        if score > best.0 + 1e-6 {
            best = (score, i);
        }
    }
    ring.rotate_left(best.1);
    let mut grid = vec![vec![ring[0]; nx + 1]; ny + 1];
    let mut k = 0;
    for value in grid[0].iter_mut().take(nx) {
        *value = ring[k];
        k += 1;
    }
    for row in grid.iter_mut().take(ny) {
        row[nx] = ring[k];
        k += 1;
    }
    for x in (1..=nx).rev() {
        grid[ny][x] = ring[k];
        k += 1;
    }
    for y in (1..=ny).rev() {
        grid[y][0] = ring[k];
        k += 1;
    }
    let corners = [
        m.vertices[&grid[0][0]],
        m.vertices[&grid[0][nx]],
        m.vertices[&grid[ny][nx]],
        m.vertices[&grid[ny][0]],
    ];
    for y in 1..ny {
        for x in 1..nx {
            let u = x as f32 / nx as f32;
            let v = y as f32 / ny as f32;
            let p = std::array::from_fn(|k| {
                (1. - v) * m.vertices[&grid[0][x]][k]
                    + v * m.vertices[&grid[ny][x]][k]
                    + (1. - u) * m.vertices[&grid[y][0]][k]
                    + u * m.vertices[&grid[y][nx]][k]
                    - ((1. - u) * (1. - v) * corners[0][k]
                        + u * (1. - v) * corners[1][k]
                        + u * v * corners[2][k]
                        + (1. - u) * v * corners[3][k])
            });
            grid[y][x] = add_vertex(m, p)?;
        }
    }
    let mut fs = vec![];
    for y in 0..ny {
        for x in 0..nx {
            fs.push(quad(
                m,
                vec![
                    grid[y][x],
                    grid[y][x + 1],
                    grid[y + 1][x + 1],
                    grid[y + 1][x],
                ],
                mat,
            )?);
        }
    }
    Ok(fs)
}
