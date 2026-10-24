use super::*;

/// Strict f64 ears retain every boundary vertex, including collinear rail
/// samples. A diagonal cannot pass through an unconsumed boundary station.
fn triangulate(points: &[[f64; 2]]) -> Result<Vec<[usize; 3]>, ModelError> {
    let mut remaining = (0..points.len()).collect::<Vec<_>>();
    let mut triangles = Vec::new();
    while remaining.len() > 3 {
        let candidate = (0..remaining.len())
            .filter_map(|i| {
                let t = [
                    remaining[(i + remaining.len() - 1) % remaining.len()],
                    remaining[i],
                    remaining[(i + 1) % remaining.len()],
                ];
                let [a, b, c] = t.map(|j| points[j]);
                let twice = area(a, b, c);
                let span = [sub(a, b), sub(b, c), sub(c, a)]
                    .iter()
                    .map(|d| d[0] * d[0] + d[1] * d[1])
                    .sum::<f64>();
                if twice <= span * 1e-12 {
                    return None;
                }
                if remaining.iter().any(|j| {
                    !t.contains(j) && {
                        let p = points[*j];
                        area(a, b, p) >= -span * 1e-14
                            && area(b, c, p) >= -span * 1e-14
                            && area(c, a, p) >= -span * 1e-14
                    }
                }) {
                    return None;
                }
                Some((twice / span, i, t))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
        let Some((_, i, t)) = candidate else {
            return Err(unsupported(
                "extended floor polygon has no positive noncrossing ear",
            ));
        };
        triangles.push(t);
        remaining.remove(i);
    }
    let t = [remaining[0], remaining[1], remaining[2]];
    if area(points[t[0]], points[t[1]], points[t[2]]) <= 0. {
        return Err(unsupported("extended floor triangulation degenerates"));
    }
    triangles.push(t);
    Ok(triangles)
}

/// Oblique caps use six strictly convex quads around two bounded interior
/// controls. The seven-corner structured fallback uses triangle-midpoint
/// quads. Both retain every cap boundary edge and authored inset row.
#[allow(clippy::too_many_arguments)]
pub(super) fn cap_quads(
    mesh: &mut PolyMesh,
    poly: &[usize],
    local: &[Point],
    vertices: &[VertexId],
    midpoints: &BTreeMap<(usize, usize), VertexId>,
    controls: &EndBlend,
    add: &mut impl FnMut(&mut PolyMesh, &Point) -> Result<VertexId, ModelError>,
) -> Result<end_blend::BlendQuads, ModelError> {
    let mut points = Vec::new();
    let mut ring = Vec::new();
    for j in 0..poly.len() {
        let a = poly[j];
        let b = poly[(j + 1) % poly.len()];
        points.push(local[a].clone());
        points.push(Point {
            q: mix(local[a].q, local[b].q, 0.5),
            z: (local[a].z + local[b].z) * 0.5,
        });
        ring.push(vertices[a]);
        ring.push(midpoints[&if a < b { (a, b) } else { (b, a) }]);
    }
    let center = Point {
        q: mix(points[0].q, points[poly.len()].q, 0.5),
        z: (points[0].z + points[poly.len()].z) * 0.5,
    };
    let mut inner = points.clone();
    let mut quads = Vec::new();
    for &fraction in &controls.row_spacing {
        inner = points
            .iter()
            .map(|p| Point {
                q: mix(p.q, center.q, fraction),
                z: p.z + (center.z - p.z) * fraction,
            })
            .collect();
        let next = inner
            .iter()
            .map(|p| add(mesh, p))
            .collect::<Result<Vec<_>, _>>()?;
        for j in 0..ring.len() {
            quads.push([
                ring[j],
                ring[(j + 1) % ring.len()],
                next[(j + 1) % ring.len()],
                next[j],
            ]);
        }
        ring = next;
    }
    if poly.len() == 5 {
        // Four true rectangle corners each consume their adjacent boundary
        // edges. The remaining root edges connect separately to the two
        // interior controls, so no quad has three collinear rail corners.
        let mut poles = Vec::new();
        let placement = 0.25 + 0.5 * controls.pole;
        for tip in [4, 6] {
            poles.push(add(
                mesh,
                &Point {
                    q: mix(inner[0].q, inner[tip].q, placement),
                    z: inner[0].z + (inner[tip].z - inner[0].z) * placement,
                },
            )?);
        }
        let [left, right] = [poles[0], poles[1]];
        quads.extend([
            [ring[1], ring[2], ring[3], left],
            [ring[3], ring[4], ring[5], left],
            [ring[0], ring[1], left, ring[5]],
            [ring[0], ring[5], right, ring[9]],
            [ring[5], ring[6], ring[7], right],
            [ring[7], ring[8], ring[9], right],
        ]);
        return Ok(end_blend::BlendQuads { quads, poles });
    }
    // Triangulate the coarse alternating boundary: its retained odd vertices
    // are already the exact edge midpoints needed by the quad conversion.
    let coarse = (0..ring.len())
        .step_by(2)
        .map(|j| inner[j].q)
        .collect::<Vec<_>>();
    let triangles = triangulate(&coarse)?;
    let mut mids = BTreeMap::new();
    for j in 0..poly.len() {
        mids.insert(
            (j.min((j + 1) % poly.len()), j.max((j + 1) % poly.len())),
            ring[2 * j + 1],
        );
    }
    let mut poles = Vec::new();
    for tri in triangles {
        let ps = tri.map(|i| &inner[2 * i]);
        let weights = [
            0.25 + controls.pole * 0.25,
            0.5 - controls.pole * 0.25,
            0.25,
        ];
        let point = Point {
            q: std::array::from_fn(|k| (0..3).map(|j| ps[j].q[k] * weights[j]).sum()),
            z: (0..3).map(|j| ps[j].z * weights[j]).sum(),
        };
        let c = add(mesh, &point)?;
        poles.push(c);
        for j in 0..3 {
            let a = tri[j];
            let b = tri[(j + 1) % 3];
            let pair = (a.min(b), a.max(b));
            if let std::collections::btree_map::Entry::Vacant(e) = mids.entry(pair) {
                e.insert(add(
                    mesh,
                    &Point {
                        q: mix(inner[2 * a].q, inner[2 * b].q, 0.5),
                        z: (inner[2 * a].z + inner[2 * b].z) * 0.5,
                    },
                )?);
            }
        }
        for j in 0..3 {
            let a = tri[j];
            let b = tri[(j + 1) % 3];
            let d = tri[(j + 2) % 3];
            quads.push([
                ring[2 * a],
                mids[&(a.min(b), a.max(b))],
                c,
                mids[&(a.min(d), a.max(d))],
            ]);
        }
    }
    Ok(end_blend::BlendQuads { quads, poles })
}

pub(super) fn precision_context(
    mesh: &PolyMesh,
    targets: &BTreeMap<VertexId, [f64; 3]>,
    faces: &[FaceId],
) -> String {
    let position = |v: VertexId| {
        targets
            .get(&v)
            .copied()
            .unwrap_or(mesh.vertices[&v].map(f64::from))
    };
    let difference = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
    let mut minimum = (f64::INFINITY, faces[0]);
    for id in faces {
        let f = &mesh.faces[id];
        if let Ok(triangles) = face_triangles(mesh, f) {
            for triangle in triangles {
                let p = triangle.map(|i| position(f.vertices[i]));
                let n = cross(difference(p[1], p[0]), difference(p[2], p[0]));
                let twice = dot(n, n).sqrt();
                for i in 0..3 {
                    let d = difference(p[(i + 1) % 3], p[i]);
                    let altitude = twice / dot(d, d).sqrt();
                    if altitude < minimum.0 {
                        minimum = (altitude, *id);
                    }
                }
            }
        }
    }
    format!(
        "; minimum triangle altitude {} on face {} positions {:?}",
        minimum.0,
        minimum.1.0,
        mesh.faces[&minimum.1]
            .vertices
            .iter()
            .map(|v| position(*v))
            .collect::<Vec<_>>()
    )
}

pub(super) fn represented_convex(
    q: [VertexId; 4],
    mesh: &PolyMesh,
    origin: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
) -> bool {
    let p = q.map(|v| {
        let d = std::array::from_fn(|k| f64::from(mesh.vertices[&v][k]) - origin[k]);
        [dot(d, x), dot(d, y)]
    });
    let span = p
        .iter()
        .flat_map(|a| {
            p.iter().map(move |b| {
                let d = sub(*a, *b);
                d[0] * d[0] + d[1] * d[1]
            })
        })
        .fold(0., f64::max);
    (0..4).all(|i| area(p[i], p[(i + 1) % 4], p[(i + 2) % 4]) >= -64. * f64::EPSILON * span)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn six_quad_core_retains_ten_edges_and_strict_convexity_across_pole_range() {
        for angle in [0f64, 0.37] {
            for pole in [0.25, 0.375, 0.5, 0.75] {
                for rows in [vec![], vec![0.25, 0.5]] {
                    let local = [[0., 0.], [0., 0.5], [-1., 0.5], [-1., -0.5], [0., -0.5]]
                        .map(|q| Point { q, z: 0. })
                        .to_vec();
                    let mut mesh = PolyMesh::default();
                    let (c, s) = (angle.cos(), angle.sin());
                    let mut add = |m: &mut PolyMesh, p: &Point| {
                        add_vertex(
                            m,
                            [
                                (p.q[0] * c - p.q[1] * s) as f32,
                                (p.q[0] * s + p.q[1] * c) as f32,
                                0.,
                            ],
                        )
                    };
                    let verts = local
                        .iter()
                        .map(|p| add(&mut mesh, p).unwrap())
                        .collect::<Vec<_>>();
                    let mut mids = BTreeMap::new();
                    let mut boundary = Vec::new();
                    for j in 0..5 {
                        let k = (j + 1) % 5;
                        let v = add(
                            &mut mesh,
                            &Point {
                                q: mix(local[j].q, local[k].q, 0.5),
                                z: 0.,
                            },
                        )
                        .unwrap();
                        mids.insert((j.min(k), j.max(k)), v);
                        boundary.extend([verts[j], v]);
                    }
                    let controls = EndBlend {
                        row_spacing: rows,
                        tip_slope: 0.,
                        body_slope: 0.,
                        pole,
                    };
                    let result = cap_quads(
                        &mut mesh,
                        &[0, 1, 2, 3, 4],
                        &local,
                        &verts,
                        &mids,
                        &controls,
                        &mut add,
                    )
                    .unwrap();
                    assert_eq!(result.quads.len(), 6 + 10 * controls.row_spacing.len());
                    assert_eq!(result.poles.len(), 2);
                    let mut uses = BTreeMap::new();
                    for q in result.quads {
                        let points = q.map(|v| mesh.vertices[&v]);
                        for j in 0..4 {
                            assert!(
                                area(
                                    [f64::from(points[j][0]), f64::from(points[j][1])],
                                    [
                                        f64::from(points[(j + 1) % 4][0]),
                                        f64::from(points[(j + 1) % 4][1])
                                    ],
                                    [
                                        f64::from(points[(j + 2) % 4][0]),
                                        f64::from(points[(j + 2) % 4][1])
                                    ]
                                ) > 1e-8
                            );
                        }
                        assert!(represented_convex(
                            q,
                            &mesh,
                            [0.; 3],
                            [c, s, 0.],
                            [-s, c, 0.]
                        ));
                        for j in 0..4 {
                            *uses.entry(key([q[j], q[(j + 1) % 4]])).or_insert(0usize) += 1;
                        }
                    }
                    assert!(uses.values().all(|n| *n == 1 || *n == 2));
                    let actual = uses
                        .into_iter()
                        .filter(|(_, n)| *n == 1)
                        .map(|(e, _)| e)
                        .collect::<BTreeSet<_>>();
                    let expected = (0..10)
                        .map(|j| key([boundary[j], boundary[(j + 1) % 10]]))
                        .collect::<BTreeSet<_>>();
                    assert_eq!(actual, expected);
                }
            }
        }
    }
}
