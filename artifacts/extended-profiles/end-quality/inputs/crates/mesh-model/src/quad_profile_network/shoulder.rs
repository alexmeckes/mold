use super::*;

/// Quad-fill the annular shoulder using a coarse triangulation and shared edge
/// midpoint subdivision. Original odd boundary vertices are retained exactly;
/// unsupported parity or strongly bent odd stations reject during face audits.
pub(super) fn shoulder_quads(
    mesh: &mut PolyMesh,
    boundary: &[VertexId],
    inner: &[VertexId],
    mouth: bool,
    project: &impl Fn(VertexId) -> [f64; 2],
    add: &mut impl FnMut(&mut PolyMesh, &Point) -> Result<VertexId, ModelError>,
) -> Result<Vec<[VertexId; 4]>, ModelError> {
    let n = boundary.len();
    let origin = mesh.vertices[&boundary[0]].map(f64::from);
    // project() addresses source vertices only; derive generated chart positions
    // with the same source-plane affine chart from three noncollinear boundary points.
    let a = boundary[0];
    let distance = |v: VertexId| {
        let d = sub(project(v), project(a));
        d[0] * d[0] + d[1] * d[1]
    };
    let b = boundary
        .iter()
        .copied()
        .max_by(|a, b| distance(*a).total_cmp(&distance(*b)))
        .ok_or_else(|| unsupported("network shoulder boundary is empty"))?;
    let frame_area = |v: VertexId| area(project(a), project(b), project(v)).abs();
    let c = boundary
        .iter()
        .copied()
        .max_by(|a, b| frame_area(*a).total_cmp(&frame_area(*b)))
        .ok_or_else(|| unsupported("network shoulder boundary is empty"))?;
    if distance(b) == 0. || frame_area(c) <= distance(b) * 1e-12 {
        return Err(unsupported("network shoulder has no stable boundary frame"));
    }
    let pa = project(a);
    let pb = project(b);
    let pc = project(c);
    let ab = std::array::from_fn(|k| f64::from(mesh.vertices[&b][k]) - origin[k]);
    let ac = std::array::from_fn(|k| f64::from(mesh.vertices[&c][k]) - origin[k]);
    let aa = dot(ab, ab);
    let bb = dot(ab, ac);
    let cc = dot(ac, ac);
    let det = aa * cc - bb * bb;
    if !det.is_finite() || det <= aa * cc * 1e-12 {
        return Err(unsupported(
            "network shoulder boundary frame is nearly collinear",
        ));
    }
    let chart = |v: VertexId| {
        let d = std::array::from_fn(|k| f64::from(mesh.vertices[&v][k]) - origin[k]);
        let da = dot(d, ab);
        let dc = dot(d, ac);
        let u = (da * cc - dc * bb) / det;
        let w = (dc * aa - da * bb) / det;
        [
            pa[0] + u * (pb[0] - pa[0]) + w * (pc[0] - pa[0]),
            pa[1] + u * (pb[1] - pa[1]) + w * (pc[1] - pa[1]),
        ]
    };
    let mut perimeter_mid = BTreeMap::new();
    let mut install = |ring: &[VertexId], skip: usize| {
        for i in (skip..ring.len()).step_by(2) {
            perimeter_mid.insert(
                key([ring[i], ring[(i + 2) % ring.len()]]),
                ring[(i + 1) % ring.len()],
            );
        }
    };
    install(boundary, if mouth { 4 } else { 0 });
    install(inner, if mouth { 4 } else { 0 });
    let (ids, ranges) = if mouth {
        let mut ids = (4..n).step_by(2).map(|i| boundary[i]).collect::<Vec<_>>();
        ids.push(boundary[0]);
        ids.push(inner[0]);
        ids.extend((4..n).step_by(2).rev().map(|i| inner[i]));
        let len = ids.len();
        (ids, std::iter::once(0..len).collect())
    } else {
        let mut ids = (0..n).step_by(2).map(|i| boundary[i]).collect::<Vec<_>>();
        let outer = ids.len();
        ids.extend((0..inner.len()).step_by(2).rev().map(|i| inner[i]));
        let len = ids.len();
        (ids, vec![0..outer, outer..len])
    };
    let qs = ids.iter().map(|v| chart(*v)).collect::<Vec<_>>();
    let points = qs
        .iter()
        .map(|q| [(q[0] + q[1] * 0.125) as f32, q[1] as f32])
        .collect::<Vec<_>>();
    let mut triangles = profile::triangulate_boundaries(&points, &ranges, 1.)?;
    improve_triangulation(&qs, &mut triangles);
    let mut mids = perimeter_mid;
    let mut quads = vec![];
    for tri in triangles {
        let vs = tri.map(|i| ids[i]);
        let q = Point {
            q: std::array::from_fn(|k| {
                (qs[tri[0]][k] + qs[tri[1]][k]) * 0.375 + qs[tri[2]][k] * 0.25
            }),
            z: 0.,
        };
        let center = add(mesh, &q)?;
        for j in 0..3 {
            let a = vs[j];
            let b = vs[(j + 1) % 3];
            let pair = key([a, b]);
            if let std::collections::btree_map::Entry::Vacant(e) = mids.entry(pair) {
                let qa = qs[tri[j]];
                let qb = qs[tri[(j + 1) % 3]];
                e.insert(add(
                    mesh,
                    &Point {
                        q: mix(qa, qb, 0.5),
                        z: 0.,
                    },
                )?);
            }
        }
        for j in 0..3 {
            quads.push([
                vs[j],
                mids[&key([vs[j], vs[(j + 1) % 3]])],
                center,
                mids[&key([vs[(j + 2) % 3], vs[j]])],
            ]);
        }
    }
    Ok(quads)
}

/// Bounded local constrained flips improve the finite shoulder mesh. Exterior
/// and hole edges have one incident triangle and are never changed.
fn improve_triangulation(points: &[[f64; 2]], triangles: &mut [[usize; 3]]) {
    let quality = |t: [usize; 3]| {
        let p = t.map(|i| points[i]);
        let twice_area = area(p[0], p[1], p[2]);
        let lengths = (0..3)
            .map(|i| {
                let d = sub(p[i], p[(i + 1) % 3]);
                d[0] * d[0] + d[1] * d[1]
            })
            .sum::<f64>();
        if twice_area <= 0. {
            0.
        } else {
            twice_area / lengths
        }
    };
    for _ in 0..256 {
        let mut incidence = BTreeMap::<(usize, usize), Vec<(usize, usize, usize, usize)>>::new();
        for (i, t) in triangles.iter().enumerate() {
            for j in 0..3 {
                let a = t[j];
                let b = t[(j + 1) % 3];
                incidence
                    .entry((a.min(b), a.max(b)))
                    .or_default()
                    .push((i, a, b, t[(j + 2) % 3]));
            }
        }
        let mut changed = false;
        for uses in incidence.values() {
            let [(i, a, b, c), (j, _, _, d)] = uses.as_slice() else {
                continue;
            };
            let first = [*c, *d, *b];
            let second = [*d, *c, *a];
            let old = quality(triangles[*i]).min(quality(triangles[*j]));
            let new = quality(first).min(quality(second));
            if new > old + 1e-12 {
                triangles[*i] = first;
                triangles[*j] = second;
                changed = true;
                break;
            }
        }
        if !changed {
            break;
        }
    }
}
