use super::*;

/// Quad-fill the annular shoulder using a coarse triangulation and shared edge
/// midpoint subdivision. Original odd boundary vertices are retained exactly;
/// unsupported parity or strongly bent odd stations reject during face audits.
pub(super) fn shoulder_quads(
    mesh: &mut PolyMesh,
    boundary: &[VertexId],
    inner: &[VertexId],
    project: &impl Fn(VertexId) -> [f64; 2],
    add: &mut impl FnMut(&mut PolyMesh, &Point) -> Result<VertexId, ModelError>,
) -> Result<Vec<[VertexId; 4]>, ModelError> {
    let n = boundary.len();
    let mut chart_points = boundary
        .iter()
        .chain(inner)
        .map(|v| (*v, project(*v)))
        .collect::<BTreeMap<_, _>>();
    let outside = boundary
        .iter()
        .step_by(2)
        .map(|v| project(*v))
        .collect::<Vec<_>>();
    let inside = inner
        .iter()
        .step_by(2)
        .map(|v| project(*v))
        .collect::<Vec<_>>();
    let mut fill_inner = inner.to_vec();
    let mut quads = Vec::new();
    let span = inside
        .iter()
        .flat_map(|a| {
            inside.iter().map(move |b| {
                let d = sub(*a, *b);
                d[0] * d[0] + d[1] * d[1]
            })
        })
        .fold(0., f64::max);
    let concave = (0..inside.len()).any(|i| {
        area(
            inside[(i + inside.len() - 1) % inside.len()],
            inside[i],
            inside[(i + 1) % inside.len()],
        ) < -span * 1e-12
    });
    if let Some(center) = kernel_center(&outside, &inside).filter(|_| concave) {
        let outer_radius = (0..outside.len())
            .map(|i| {
                let a = outside[i];
                let b = outside[(i + 1) % outside.len()];
                let d = sub(b, a);
                area(a, b, center) / d[0].hypot(d[1])
            })
            .fold(f64::INFINITY, f64::min);
        let inner_radius = inside
            .iter()
            .map(|q| {
                let d = sub(*q, center);
                d[0].hypot(d[1])
            })
            .fold(0., f64::max);
        if inner_radius < outer_radius * (1. - 1e-6) {
            let radius = (outer_radius + inner_radius) * 0.5;
            let coarse = inside
                .iter()
                .map(|q| {
                    let d = sub(*q, center);
                    let length = d[0].hypot(d[1]);
                    std::array::from_fn(|k| center[k] + d[k] * radius / length)
                })
                .collect::<Vec<[f64; 2]>>();
            let mut ring = Vec::new();
            for i in 0..coarse.len() {
                for q in [
                    coarse[i],
                    mix(coarse[i], coarse[(i + 1) % coarse.len()], 0.5),
                ] {
                    let v = add(mesh, &Point { q, z: 0. })?;
                    chart_points.insert(v, q);
                    ring.push(v);
                }
            }
            for i in 0..ring.len() {
                let j = (i + 1) % ring.len();
                quads.push([inner[i], ring[i], ring[j], inner[j]]);
            }
            fill_inner = ring;
        }
    }
    let inner = &fill_inner;
    let chart = |v: VertexId| chart_points[&v];
    let mut perimeter_mid = BTreeMap::new();
    let mut install = |ring: &[VertexId], skip: usize| {
        for i in (skip..ring.len()).step_by(2) {
            perimeter_mid.insert(
                key([ring[i], ring[(i + 2) % ring.len()]]),
                ring[(i + 1) % ring.len()],
            );
        }
    };
    install(boundary, 0);
    install(inner, 0);
    let mut ids = (0..n).step_by(2).map(|i| boundary[i]).collect::<Vec<_>>();
    let outer = ids.len();
    ids.extend((0..inner.len()).step_by(2).rev().map(|i| inner[i]));
    let ranges = vec![0..outer, outer..ids.len()];
    let qs = ids.iter().map(|v| chart(*v)).collect::<Vec<_>>();
    let points = qs
        .iter()
        .map(|q| [(q[0] + q[1] * 0.125) as f32, q[1] as f32])
        .collect::<Vec<_>>();
    let mut triangles = profile::triangulate_boundaries(&points, &ranges, 1.)?;
    improve_triangulation(&qs, &mut triangles);
    let mut mids = perimeter_mid;
    for tri in triangles {
        let vs = tri.map(|i| ids[i]);
        let q = if concave {
            let lengths = std::array::from_fn::<_, 3, _>(|j| {
                let d = sub(qs[tri[(j + 1) % 3]], qs[tri[(j + 2) % 3]]);
                d[0].hypot(d[1])
            });
            let sum = lengths.iter().sum::<f64>();
            Point {
                q: std::array::from_fn(|k| (0..3).map(|j| qs[tri[j]][k] * lengths[j] / sum).sum()),
                z: 0.,
            }
        } else {
            Point {
                q: std::array::from_fn(|k| {
                    (qs[tri[0]][k] + qs[tri[1]][k]) * 0.375 + qs[tri[2]][k] * 0.25
                }),
                z: 0.,
            }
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

/// A bounded common visibility kernel keeps the radial collar inside both rims.
pub(super) fn kernel_center(outside: &[[f64; 2]], inside: &[[f64; 2]]) -> Option<[f64; 2]> {
    let mut lower = outside[0];
    let mut upper = outside[0];
    for p in outside.iter().chain(inside) {
        for k in 0..2 {
            lower[k] = lower[k].min(p[k]);
            upper[k] = upper[k].max(p[k]);
        }
    }
    let scale = (upper[0] - lower[0]).powi(2) + (upper[1] - lower[1]).powi(2);
    let mut kernel = vec![lower, [upper[0], lower[1]], upper, [lower[0], upper[1]]];
    for ring in [outside, inside] {
        for i in 0..ring.len() {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            let old = std::mem::take(&mut kernel);
            for j in 0..old.len() {
                let p = old[j];
                let q = old[(j + 1) % old.len()];
                let ap = area(a, b, p);
                let aq = area(a, b, q);
                if ap >= 0. {
                    kernel.push(p);
                }
                if (ap < 0.) != (aq < 0.) {
                    kernel.push(mix(p, q, ap / (ap - aq)));
                }
            }
            if kernel.len() < 3 {
                return None;
            }
        }
    }
    if polygon_area(&kernel) <= scale * 1e-12 {
        return None;
    }
    let center =
        std::array::from_fn(|k| kernel.iter().map(|p| p[k]).sum::<f64>() / kernel.len() as f64);
    if [outside, inside].iter().any(|ring| {
        (0..ring.len()).any(|i| area(ring[i], ring[(i + 1) % ring.len()], center) <= scale * 1e-12)
    }) {
        return None;
    }
    Some(center)
}

/// Bounded local constrained flips improve the finite shoulder mesh. Exterior
/// and hole edges have one incident triangle and are never changed.
pub(super) fn improve_triangulation(points: &[[f64; 2]], triangles: &mut [[usize; 3]]) {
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
