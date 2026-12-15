use super::*;
fn positive(x: f32) -> Result<(), ModelError> {
    if !x.is_finite() || x <= 0. {
        Err(invalid("dimensions must be finite and positive"))
    } else {
        Ok(())
    }
}
fn segments(n: u32, min: u32, max: u32) -> Result<(), ModelError> {
    if n < min || n > max {
        Err(unsupported("surface sampling budget exceeded"))
    } else {
        Ok(())
    }
}
fn face(m: &mut PolyMesh, vs: Vec<VertexId>, mat: u32) -> Result<FaceId, ModelError> {
    let uv = vs
        .iter()
        .enumerate()
        .map(|(i, _)| match i {
            0 => [0., 0.],
            1 => [1., 0.],
            2 => [1., 1.],
            _ => [0., 1.],
        })
        .collect();
    add_face(m, vs, uv, mat)
}
type BuildRoles = (
    BTreeMap<String, Vec<FaceId>>,
    BTreeMap<String, Vec<VertexId>>,
);
pub(super) fn create(
    m: &mut PolyMesh,
    s: &Surface,
    origin: [f32; 3],
    mat: u32,
) -> Result<BuildRoles, ModelError> {
    if origin.iter().any(|x| !x.is_finite()) {
        return Err(invalid("nonfinite origin"));
    }
    let start = m.next_id;
    let mut roles = BTreeMap::new();
    let mut vertex_roles = BTreeMap::new();
    match s {
        Surface::SphericalCap {
            rim_diameter,
            rise,
            segments,
            rings,
            capped,
        } => {
            return spherical_cap::append(
                m,
                *rim_diameter,
                *rise,
                *segments,
                *rings,
                *capped,
                mat,
                origin,
            );
        }
        Surface::QuadSphere { radii, divisions } => {
            roles = quad_sphere::append(m, *radii, *divisions, mat, origin)?;
            return Ok((roles, vertex_roles));
        }
        Surface::RoundedBox {
            size,
            radius,
            segments,
        } => {
            roles = rounded_box::append(m, *size, *radius, *segments, mat, origin)?;
            roles.insert(
                "faces".into(),
                m.faces.keys().filter(|f| f.0 >= start).copied().collect(),
            );
            return Ok((roles, vertex_roles));
        }
        Surface::Heightfield {
            size,
            divisions,
            heights,
            diagonal,
            base,
        } => {
            (roles, vertex_roles) =
                heightfield::append(m, *size, *divisions, heights, *diagonal, *base, mat)?;
        }
        Surface::BezierSweep {
            control_points,
            segments,
            sides,
            radius,
            width,
            roll,
            up,
            capped,
        } => {
            curves::sweep(
                m,
                *control_points,
                *segments,
                *sides,
                *radius,
                *width,
                *roll,
                *up,
                *capped,
                mat,
            )?;
        }
        Surface::Grid { size, divisions } => {
            for &x in size {
                positive(x)?;
            }
            for &n in divisions {
                segments(n, 1, 64)?;
            }
            let [nx, ny] = divisions.map(|v| v as usize);
            let mut ids = vec![];
            for y in 0..=ny {
                for x in 0..=nx {
                    ids.push(add_vertex(
                        m,
                        [
                            (x as f32 / nx as f32 - 0.5) * size[0],
                            (y as f32 / ny as f32 - 0.5) * size[1],
                            0.,
                        ],
                    )?);
                }
            }
            for y in 0..ny {
                for x in 0..nx {
                    let a = y * (nx + 1) + x;
                    let vs = vec![ids[a], ids[a + 1], ids[a + nx + 2], ids[a + nx + 1]];
                    let uv = vs
                        .iter()
                        .map(|v| {
                            let p = m.vertices[v];
                            [p[0] / size[0] + 0.5, p[1] / size[1] + 0.5]
                        })
                        .collect();
                    add_face(m, vs, uv, mat)?;
                }
            }
        }
        Surface::SegmentedBox { size, divisions } => {
            for &x in size {
                positive(x)?;
            }
            for &n in divisions {
                segments(n, 1, 16)?;
            }
            let mut ids = BTreeMap::new();
            for z in 0..=divisions[2] {
                for y in 0..=divisions[1] {
                    for x in 0..=divisions[0] {
                        let q = [x, y, z];
                        if (0..3).any(|k| q[k] == 0 || q[k] == divisions[k]) {
                            let p = std::array::from_fn(|k| {
                                (q[k] as f32 / divisions[k] as f32 - 0.5) * size[k]
                            });
                            ids.insert(q, add_vertex(m, p)?);
                        }
                    }
                }
            }
            for axis in 0..3 {
                let u = (axis + 1) % 3;
                let v = (axis + 2) % 3;
                for side in [0, divisions[axis]] {
                    for j in 0..divisions[v] {
                        for i in 0..divisions[u] {
                            let mut vs = vec![];
                            for [a, b] in [[i, j], [i + 1, j], [i + 1, j + 1], [i, j + 1]] {
                                let mut q = [0; 3];
                                q[axis] = side;
                                q[u] = a;
                                q[v] = b;
                                vs.push(ids[&q]);
                            }
                            if side == 0 {
                                vs.reverse();
                            }
                            face(m, vs, mat)?;
                        }
                    }
                }
            }
        }
        Surface::Disc {
            radius,
            segments: n,
        }
        | Surface::Ring {
            outer_radius: radius,
            segments: n,
            ..
        } => {
            positive(*radius)?;
            segments(*n, 3, 128)?;
            let inner = match s {
                Surface::Ring { inner_radius, .. } => {
                    positive(*inner_radius)?;
                    if inner_radius >= radius {
                        return Err(invalid("inner radius must be smaller"));
                    }
                    Some(*inner_radius)
                }
                _ => None,
            };
            let mut outer = vec![];
            let mut inside = vec![];
            for i in 0..*n {
                let a = i as f64 * std::f64::consts::TAU / *n as f64;
                let (c, s) = (a.cos() as f32, a.sin() as f32);
                outer.push(add_vertex(m, [radius * c, radius * s, 0.])?);
                if let Some(r) = inner {
                    inside.push(add_vertex(m, [r * c, r * s, 0.])?);
                }
            }
            let center = if inner.is_none() {
                Some(add_vertex(m, [0.; 3])?)
            } else {
                None
            };
            for i in 0..*n as usize {
                let j = (i + 1) % *n as usize;
                let vs = if let Some(c) = center {
                    vec![c, outer[i], outer[j]]
                } else {
                    vec![inside[i], outer[i], outer[j], inside[j]]
                };
                let uv = vs
                    .iter()
                    .map(|v| {
                        let p = m.vertices[v];
                        [0.5 + p[0] / (2. * radius), 0.5 + p[1] / (2. * radius)]
                    })
                    .collect();
                add_face(m, vs, uv, mat)?;
            }
        }
        Surface::Wedge { size } => {
            for &x in size {
                positive(x)?;
            }
            let mut ids = vec![];
            for p in [
                [-0.5, -0.5, -0.5],
                [0.5, -0.5, -0.5],
                [0.5, 0.5, -0.5],
                [-0.5, 0.5, -0.5],
                [-0.5, 0.5, 0.5],
                [0.5, 0.5, 0.5],
            ] {
                ids.push(add_vertex(m, std::array::from_fn(|k| p[k] * size[k]))?);
            }
            for f in [
                vec![0, 3, 2, 1],
                vec![0, 1, 5, 4],
                vec![3, 4, 5, 2],
                vec![0, 4, 3],
                vec![1, 2, 5],
            ] {
                face(m, f.into_iter().map(|i| ids[i]).collect(), mat)?;
            }
        }
        Surface::Icosphere {
            radius,
            subdivisions,
        } => {
            positive(*radius)?;
            segments(*subdivisions, 0, 3)?;
            let t = (1. + 5f64.sqrt()) / 2.;
            let points = [
                [-1., t, 0.],
                [1., t, 0.],
                [-1., -t, 0.],
                [1., -t, 0.],
                [0., -1., t],
                [0., 1., t],
                [0., -1., -t],
                [0., 1., -t],
                [t, 0., -1.],
                [t, 0., 1.],
                [-t, 0., -1.],
                [-t, 0., 1.],
            ];
            let mut ids = vec![];
            for p in points {
                ids.push(add_vertex(m, unit(p)?.map(|x| x as f32 * radius))?);
            }
            let mut tris = vec![
                [0, 11, 5],
                [0, 5, 1],
                [0, 1, 7],
                [0, 7, 10],
                [0, 10, 11],
                [1, 5, 9],
                [5, 11, 4],
                [11, 10, 2],
                [10, 7, 6],
                [7, 1, 8],
                [3, 9, 4],
                [3, 4, 2],
                [3, 2, 6],
                [3, 6, 8],
                [3, 8, 9],
                [4, 9, 5],
                [2, 4, 11],
                [6, 2, 10],
                [8, 6, 7],
                [9, 8, 1],
            ]
            .into_iter()
            .map(|t| t.map(|i| ids[i]))
            .collect::<Vec<_>>();
            for _ in 0..*subdivisions {
                let mut mids = BTreeMap::new();
                let mut next = vec![];
                for [a, b, c] in tris {
                    let mut mid = vec![];
                    for edge in [[a, b], [b, c], [c, a]] {
                        let pair = key(edge);
                        let id = if let Some(&id) = mids.get(&pair) {
                            id
                        } else {
                            let p = std::array::from_fn(|k| {
                                (m.vertices[&pair[0]][k] as f64 + m.vertices[&pair[1]][k] as f64)
                                    * 0.5
                            });
                            let id = add_vertex(m, unit(p)?.map(|x| x as f32 * radius))?;
                            mids.insert(pair, id);
                            id
                        };
                        mid.push(id);
                    }
                    let [d, e, f] = [mid[0], mid[1], mid[2]];
                    next.extend([[a, d, f], [b, e, d], [c, f, e], [d, e, f]]);
                }
                tris = next;
            }
            for t in tris {
                let uv = t
                    .iter()
                    .map(|v| {
                        let p = m.vertices[v];
                        [p[0] / (2. * radius) + 0.5, p[1] / (2. * radius) + 0.5]
                    })
                    .collect();
                let id = add_face(m, t.to_vec(), uv, mat)?;
                m.faces.get_mut(&id).unwrap().shading = FaceShading::Smooth;
            }
        }
        Surface::Ribbon { points, width, up } => {
            positive(*width)?;
            if !(2..=128).contains(&points.len()) || points.iter().flatten().any(|x| !x.is_finite())
            {
                return Err(invalid("ribbon needs 2..128 finite path points"));
            }
            let up = unit(up.map(f64::from))?;
            let mut pairs = vec![];
            let mut length = 0.;
            let mut distances = vec![0.];
            for i in 0..points.len() {
                if i > 0 {
                    let d = sub(points[i], points[i - 1]);
                    let l = dot(d, d).sqrt();
                    if l <= 1e-12 {
                        return Err(invalid("duplicate ribbon point"));
                    }
                    length += l;
                    distances.push(length);
                }
                let tangent = if i == 0 {
                    sub(points[1], points[0])
                } else if i + 1 == points.len() {
                    sub(points[i], points[i - 1])
                } else {
                    sub(points[i + 1], points[i - 1])
                };
                let side = unit(cross(unit(tangent)?, up))?;
                let mut pair = [VertexId(0); 2];
                for (k, item) in pair.iter_mut().enumerate() {
                    *item = add_vertex(
                        m,
                        std::array::from_fn(|a| {
                            (points[i][a] as f64 + side[a] * *width as f64 * (k as f64 - 0.5))
                                as f32
                        }),
                    )?;
                }
                pairs.push(pair);
            }
            for i in 0..points.len() - 1 {
                let id = add_face(
                    m,
                    vec![pairs[i][0], pairs[i][1], pairs[i + 1][1], pairs[i + 1][0]],
                    vec![
                        [0., distances[i] as f32],
                        [1., distances[i] as f32],
                        [1., distances[i + 1] as f32],
                        [0., distances[i + 1] as f32],
                    ],
                    mat,
                )?;
                m.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            }
        }
    }
    for (&id, p) in &mut m.vertices {
        if id.0 >= start {
            for k in 0..3 {
                p[k] += origin[k];
            }
        }
    }
    roles.insert(
        "faces".into(),
        m.faces.keys().filter(|f| f.0 >= start).copied().collect(),
    );
    Ok((roles, vertex_roles))
}
