use super::*;

/// Quad-fill the annular shoulder using a coarse triangulation and shared edge
/// midpoint subdivision. Original odd boundary vertices are retained exactly;
/// unsupported parity or strongly bent odd stations reject during face audits.
#[allow(clippy::too_many_arguments)]
pub(super) fn shoulder_quads(
    mesh: &mut PolyMesh,
    boundary: &[VertexId],
    inner: &[VertexId],
    project: &impl Fn(VertexId) -> [f64; 2],
    circular_collar: bool,
    curved_caps: bool,
    guides: &[[f64; 2]],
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
    if let Some(center) = kernel_center(&outside, &inside).filter(|_| concave && circular_collar) {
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
    let mut qs = ids.iter().map(|v| chart(*v)).collect::<Vec<_>>();
    let points = qs
        .iter()
        .map(|q| [(q[0] + q[1] * 0.125) as f32, q[1] as f32])
        .collect::<Vec<_>>();
    let mut triangles = profile::triangulate_boundaries(&points, &ranges, 1.)?;
    insert_guides(mesh, &mut ids, &mut qs, &mut triangles, guides, add)?;
    improve_triangulation(&qs, &mut triangles);
    let curved = curved_caps
        && improve_curved_triangulation(&ids, &qs, &perimeter_mid, &chart, &mut triangles)?;
    let perimeter = perimeter_mid.clone();
    let mut mids = perimeter_mid;
    for tri in triangles {
        let vs = tri.map(|i| ids[i]);
        let q = if curved {
            Point {
                q: curved_quality_center(
                    tri.map(|i| qs[i]),
                    std::array::from_fn(|j| {
                        perimeter
                            .get(&key([vs[j], vs[(j + 1) % 3]]))
                            .map(|v| chart(*v))
                            .unwrap_or_else(|| mix(qs[tri[j]], qs[tri[(j + 1) % 3]], 0.5))
                    }),
                ),
                z: 0.,
            }
        } else if !guides.is_empty() {
            Point {
                q: quality_center(tri.map(|i| qs[i])),
                z: 0.,
            }
        } else if concave && circular_collar {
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

/// Midpoint subdivision of a simple coarse polygon, retaining all supplied
/// perimeter midpoint stations exactly (including the two mouth joins).
pub(super) fn polygon_quads(
    mesh: &mut PolyMesh,
    coarse: &[VertexId],
    mut mids: BTreeMap<[VertexId; 2], VertexId>,
    chart: &impl Fn(VertexId) -> [f64; 2],
    curved_caps: bool,
    guides: &[[f64; 2]],
    add: &mut impl FnMut(&mut PolyMesh, &Point) -> Result<VertexId, ModelError>,
) -> Result<Vec<[VertexId; 4]>, ModelError> {
    let mut ids = coarse.to_vec();
    let mut qs = coarse.iter().map(|v| chart(*v)).collect::<Vec<_>>();
    let points = qs
        .iter()
        .map(|q| [q[0] as f32, q[1] as f32])
        .collect::<Vec<_>>();
    let ranges = std::iter::once(0..points.len()).collect::<Vec<_>>();
    let mut triangles = profile::triangulate_boundaries(&points, &ranges, 1.)?;
    insert_guides(mesh, &mut ids, &mut qs, &mut triangles, guides, add)?;
    improve_triangulation(&qs, &mut triangles);
    let curved =
        curved_caps && improve_curved_triangulation(&ids, &qs, &mids, chart, &mut triangles)?;
    let perimeter = mids.clone();
    let mut quads = Vec::new();
    for tri in triangles {
        let vs = tri.map(|i| ids[i]);
        let q = if curved {
            curved_quality_center(
                tri.map(|i| qs[i]),
                std::array::from_fn(|j| {
                    perimeter
                        .get(&key([vs[j], vs[(j + 1) % 3]]))
                        .map(|v| chart(*v))
                        .unwrap_or_else(|| mix(qs[tri[j]], qs[tri[(j + 1) % 3]], 0.5))
                }),
            )
        } else if guides.is_empty() {
            std::array::from_fn(|k| (qs[tri[0]][k] + qs[tri[1]][k]) * 0.375 + qs[tri[2]][k] * 0.25)
        } else {
            quality_center(tri.map(|i| qs[i]))
        };
        let center = add(mesh, &Point { q, z: 0. })?;
        for j in 0..3 {
            let a = vs[j];
            let b = vs[(j + 1) % 3];
            if let std::collections::btree_map::Entry::Vacant(e) = mids.entry(key([a, b])) {
                e.insert(add(
                    mesh,
                    &Point {
                        q: mix(qs[tri[j]], qs[tri[(j + 1) % 3]], 0.5),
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

/// Insert hard interior chart guides into every containing triangle. A guide on
/// an internal diagonal splits both owners; boundary/near-vertex guides reject.
fn insert_guides(
    mesh: &mut PolyMesh,
    ids: &mut Vec<VertexId>,
    points: &mut Vec<[f64; 2]>,
    triangles: &mut Vec<[usize; 3]>,
    guides: &[[f64; 2]],
    add: &mut impl FnMut(&mut PolyMesh, &Point) -> Result<VertexId, ModelError>,
) -> Result<(), ModelError> {
    let scale = points
        .iter()
        .flat_map(|a| {
            points.iter().map(move |b| {
                let d = sub(*a, *b);
                d[0].hypot(d[1])
            })
        })
        .fold(0., f64::max);
    for q in guides {
        if points.iter().any(|p| {
            let d = sub(*p, *q);
            d[0].hypot(d[1]) <= scale * 1e-9
        }) {
            return Err(unsupported(
                "junction shoulder guide collides with another chart station",
            ));
        }
        let mut incidence = BTreeMap::<(usize, usize), usize>::new();
        for tri in triangles.iter() {
            for i in 0..3 {
                let (a, b) = (tri[i], tri[(i + 1) % 3]);
                *incidence.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        for ((a, b), count) in incidence {
            if count == 1 {
                let d = sub(points[b], points[a]);
                let length = d[0].hypot(d[1]);
                let t = ((q[0] - points[a][0]) * d[0] + (q[1] - points[a][1]) * d[1])
                    / (length * length);
                if (-1e-9..=1. + 1e-9).contains(&t)
                    && area(points[a], points[b], *q).abs() / length <= scale * 1e-9
                {
                    return Err(unsupported(
                        "junction shoulder guide touches a constrained boundary",
                    ));
                }
            }
        }
        let hits = triangles
            .iter()
            .enumerate()
            .filter(|(_, tri)| {
                weights(*q, tri.map(|i| points[i]))
                    .iter()
                    .all(|v| *v >= -1e-10)
            })
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        if !(1..=2).contains(&hits.len()) {
            return Err(unsupported(
                "junction shoulder guide is outside or ambiguously covered by shoulder chart",
            ));
        }
        let shared = if hits.len() == 2 {
            let common = triangles[hits[0]]
                .iter()
                .filter(|v| triangles[hits[1]].contains(v))
                .copied()
                .collect::<Vec<_>>();
            if common.len() != 2
                || area(points[common[0]], points[common[1]], *q).abs() > scale * scale * 1e-12
            {
                return Err(unsupported(
                    "junction shoulder guide is ambiguously near an internal diagonal",
                ));
            }
            Some((common[0].min(common[1]), common[0].max(common[1])))
        } else {
            None
        };
        let mut next = Vec::new();
        let index = points.len();
        for (owner, tri) in triangles.iter().enumerate() {
            if hits.contains(&owner) {
                for i in 0..3 {
                    let (a, b) = (tri[i], tri[(i + 1) % 3]);
                    if shared == Some((a.min(b), a.max(b))) {
                        continue;
                    }
                    if area(points[a], points[b], *q) <= scale * scale * 1e-12 {
                        return Err(unsupported(
                            "junction shoulder guide leaves a degenerate child triangle",
                        ));
                    }
                    next.push([a, b, index]);
                }
            } else {
                next.push(*tri);
            }
        }
        ids.push(add(mesh, &Point { q: *q, z: 0. })?);
        points.push(*q);
        *triangles = next;
    }
    Ok(())
}

/// Choose the best finite all-quad midpoint subdivision of a triangle. These
/// samples are intentional f64 barycentric placements, never f32-rounded targets.
pub(super) fn quality_center(p: [[f64; 2]; 3]) -> [f64; 2] {
    quality_center_with_mids(p, std::array::from_fn(|i| mix(p[i], p[(i + 1) % 3], 0.5)))
}
fn midpoint_quad_feature(p: [[f64; 2]; 3], mids: [[f64; 2]; 3], center: [f64; 2]) -> f64 {
    let altitude = |t: [[f64; 2]; 3]| {
        let a = area(t[0], t[1], t[2]);
        if a <= 0. {
            return 0.;
        }
        (0..3)
            .map(|i| {
                let d = sub(t[(i + 1) % 3], t[i]);
                a / d[0].hypot(d[1])
            })
            .fold(f64::INFINITY, f64::min)
    };
    let quality = |center: [f64; 2]| {
        (0..3)
            .map(|i| {
                let q = [p[i], mids[i], center, mids[(i + 2) % 3]];
                altitude([q[0], q[1], q[2]])
                    .min(altitude([q[0], q[2], q[3]]))
                    .max(altitude([q[1], q[2], q[3]]).min(altitude([q[1], q[3], q[0]])))
            })
            .fold(f64::INFINITY, f64::min)
    };
    quality(center)
}
fn curved_quality_center(p: [[f64; 2]; 3], mids: [[f64; 2]; 3]) -> [f64; 2] {
    quality_center_impl(p, mids, true)
}
fn quality_center_with_mids(p: [[f64; 2]; 3], mids: [[f64; 2]; 3]) -> [f64; 2] {
    quality_center_impl(p, mids, false)
}
fn quality_center_impl(p: [[f64; 2]; 3], mids: [[f64; 2]; 3], dyadic_only: bool) -> [f64; 2] {
    let quality = |center| midpoint_quad_feature(p, mids, center);
    let mut best = std::array::from_fn(|k| (p[0][k] + p[1][k]) * 0.375 + p[2][k] * 0.25);
    let mut score = quality(best);
    let lengths = std::array::from_fn::<_, 3, _>(|i| {
        let d = sub(p[(i + 1) % 3], p[(i + 2) % 3]);
        d[0].hypot(d[1])
    });
    let sum = lengths.iter().sum::<f64>();
    let incenter = std::array::from_fn(|k| (0..3).map(|i| p[i][k] * lengths[i] / sum).sum());
    let mut candidates = Vec::new();
    if !dyadic_only {
        candidates.push(incenter);
        let hex = (0..3).flat_map(|i| [p[i], mids[i]]).collect::<Vec<_>>();
        if let Some(center) = kernel_center(&hex, &hex) {
            candidates.push(center);
        }
    }
    for a in 1..15 {
        for b in 1..16 - a {
            candidates.push(std::array::from_fn(|k| {
                (p[0][k] * f64::from(a) + p[1][k] * f64::from(b) + p[2][k] * f64::from(16 - a - b))
                    / 16.
            }));
        }
    }
    for q in candidates {
        let s = quality(q);
        if s > score {
            best = q;
            score = s;
        }
    }
    best
}

/// Preserve constrained rim edges while rejecting triangles whose actual curved
/// edge sample reverses an adjacent corner. Straight legacy rims stay exact.
fn improve_curved_triangulation(
    ids: &[VertexId],
    points: &[[f64; 2]],
    perimeter: &BTreeMap<[VertexId; 2], VertexId>,
    chart: &impl Fn(VertexId) -> [f64; 2],
    triangles: &mut [[usize; 3]],
) -> Result<bool, ModelError> {
    let mut curved = BTreeMap::new();
    for (pair, mid) in perimeter {
        let (Some(a), Some(b)) = (
            ids.iter().position(|v| *v == pair[0]),
            ids.iter().position(|v| *v == pair[1]),
        ) else {
            continue;
        };
        let q = chart(*mid);
        let straight = mix(points[a], points[b], 0.5);
        if q != straight {
            curved.insert((a.min(b), a.max(b)), q);
        }
    }
    if curved.is_empty() {
        return Ok(false);
    }
    let quality = |tri: [usize; 3]| {
        let p = tri.map(|i| points[i]);
        let span = (0..3)
            .map(|i| {
                let d = sub(p[i], p[(i + 1) % 3]);
                d[0] * d[0] + d[1] * d[1]
            })
            .sum::<f64>();
        let coarse = area(p[0], p[1], p[2]) / span;
        if coarse <= 0. {
            return f64::NEG_INFINITY;
        }
        let m = std::array::from_fn::<_, 3, _>(|i| {
            let (a, b) = (tri[i], tri[(i + 1) % 3]);
            curved
                .get(&(a.min(b), a.max(b)))
                .copied()
                .unwrap_or_else(|| mix(p[i], p[(i + 1) % 3], 0.5))
        });
        let corner = (0..3)
            .map(|i| area(p[i], m[i], m[(i + 2) % 3]) / span)
            .fold(coarse, f64::min);
        if corner <= 0. {
            return corner;
        }
        let center = curved_quality_center(p, m);
        corner.min(midpoint_quad_feature(p, m, center) / span.sqrt())
    };
    for _ in 0..256 {
        let mut incidence = BTreeMap::<(usize, usize), Vec<(usize, usize, usize, usize)>>::new();
        for (i, t) in triangles.iter().enumerate() {
            for j in 0..3 {
                let (a, b) = (t[j], t[(j + 1) % 3]);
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
    if triangles.iter().any(|t| quality(*t) <= 1e-12) {
        return Err(unsupported(
            "curved shoulder rim cannot retain positive constrained triangle corners",
        ));
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guide_on_internal_diagonal_splits_both_owners_without_slivers() {
        let mut mesh = PolyMesh::default();
        let mut points = vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]];
        let mut ids = points
            .iter()
            .map(|q| add_vertex(&mut mesh, [q[0] as f32, q[1] as f32, 0.]).unwrap())
            .collect();
        let mut triangles = vec![[0, 1, 2], [0, 2, 3]];
        let mut add =
            |m: &mut PolyMesh, p: &Point| add_vertex(m, [p.q[0] as f32, p.q[1] as f32, 0.]);
        insert_guides(
            &mut mesh,
            &mut ids,
            &mut points,
            &mut triangles,
            &[[1., 1.]],
            &mut add,
        )
        .unwrap();
        assert_eq!(triangles.len(), 4);
        assert_eq!(points.len(), 5);
        let mut uses = BTreeMap::new();
        let mut total = 0.;
        for tri in &triangles {
            total += area(points[tri[0]], points[tri[1]], points[tri[2]]);
            assert!(tri.contains(&4));
            for i in 0..3 {
                let (a, b) = (tri[i], tri[(i + 1) % 3]);
                *uses.entry((a.min(b), a.max(b))).or_insert(0) += 1;
            }
        }
        assert_eq!(total, 8.);
        assert_eq!(uses.values().filter(|n| **n == 1).count(), 4);
        assert!(uses.values().all(|n| *n <= 2));
    }
    #[test]
    fn guide_ambiguously_near_internal_diagonal_rejects_before_allocating() {
        let mut mesh = PolyMesh::default();
        let mut points = vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]];
        let mut ids = points
            .iter()
            .map(|q| add_vertex(&mut mesh, [q[0] as f32, q[1] as f32, 0.]).unwrap())
            .collect();
        let mut triangles = vec![[0, 1, 2], [0, 2, 3]];
        let original = mesh.clone();
        let mut add =
            |m: &mut PolyMesh, p: &Point| add_vertex(m, [p.q[0] as f32, p.q[1] as f32, 0.]);
        let error = insert_guides(
            &mut mesh,
            &mut ids,
            &mut points,
            &mut triangles,
            &[[1., 1. + 1e-10]],
            &mut add,
        )
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("ambiguously near an internal diagonal"),
            "{error}"
        );
        assert_eq!(mesh, original);
        assert_eq!(triangles, vec![[0, 1, 2], [0, 2, 3]]);
    }
}
