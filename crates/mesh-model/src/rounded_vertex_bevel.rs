//! Sampled quadratic rounding of isolated convex trihedral corners.
//!
//! In unit incident-edge coordinates the analytic patch is
//! `p = origin + width * sum(e[i] * bary[i]^2)`, `sum(bary) = 1`.
//! Boundary parabolas lie in, and are tangent to, their retained source planes.
//! This is an affine quadratic corner patch, not a spherical-radius fillet.
use super::*;

fn difference(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn normalized(v: [f64; 3]) -> Result<[f64; 3], ModelError> {
    let length = dot(v, v).sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(unsupported(
            "rounded vertex bevel has a degenerate direction",
        ));
    }
    Ok(v.map(|x| x / length))
}
fn checked_channels<const N: usize>(
    expected: [f64; N],
    scale: f64,
) -> Result<[f32; N], ModelError> {
    let values = expected.map(|x| x as f32);
    if (0..N).any(|k| {
        !values[k].is_finite() || (f64::from(values[k]) - expected[k]).abs() > scale.max(1.) * 1e-6
    }) {
        return Err(unsupported(
            "rounded vertex bevel attribute interpolation exceeds finite channel-relative f32 audit 1e-6",
        ));
    }
    Ok(values)
}
fn interpolate<const N: usize>(
    origin: [f32; N],
    a: [f32; N],
    b: [f32; N],
    u: f64,
    v: f64,
) -> Result<[f32; N], ModelError> {
    let scale = origin
        .iter()
        .chain(&a)
        .chain(&b)
        .map(|x| f64::from(*x).abs())
        .fold(0., f64::max);
    checked_channels(
        std::array::from_fn(|k| {
            f64::from(origin[k])
                + u * (f64::from(a[k]) - f64::from(origin[k]))
                + v * (f64::from(b[k]) - f64::from(origin[k]))
        }),
        scale,
    )
}
fn sample_point(origin: [f64; 3], directions: [[f64; 3]; 3], w: f64, b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| {
        origin[k] + w * (0..3).map(|j| directions[j][k] * b[j] * b[j]).sum::<f64>()
    })
}

pub(crate) fn build(
    source: &PolyMesh,
    vertices: &[VertexId],
    width: f32,
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    if vertices.is_empty()
        || vertices.len() > 32
        || vertices.iter().collect::<BTreeSet<_>>().len() != vertices.len()
        || !width.is_finite()
        || width <= 0.
        || !(2..=16).contains(&segments)
    {
        return Err(invalid(
            "rounded vertex bevel requires 1..32 unique vertices, positive finite width and 2..16 segments",
        ));
    }
    // Reject resource bounds before source validation, spatial construction or cloning.
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "rounded vertex bevel source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let mut source_triangles = 0usize;
    for f in source.faces.values() {
        if f.vertices.len() > 1024 || f.hole_starts.len() > 16 {
            return Err(unsupported(
                "rounded vertex bevel source boundary budget exceeded",
            ));
        }
        source_triangles += f.vertices.len().saturating_sub(2) + 2 * f.hole_starts.len();
        if source_triangles > 16384 {
            return Err(unsupported(
                "rounded vertex bevel source exceeds 16384 triangles",
            ));
        }
    }
    let n = segments as usize;
    // Each retained face replaces one corner by n+1 boundary samples, adding
    // n triangles to its planar triangulation, in addition to n² patch faces.
    let added = vertices.len() * (n * n + 3 * n);
    if source_triangles + added > 32768
        || source.faces.len() + vertices.len() * n * n > 16384
        || source.vertices.len() + vertices.len() * (n + 1) * (n + 2) / 2 > 32768
    {
        return Err(unsupported(
            "rounded vertex bevel estimated output exceeds 16384 faces, 32768 vertices or 32768 triangles",
        ));
    }
    validate(source)?;
    solid_orientation::certify(source)?;
    let selected = vertices.iter().copied().collect::<BTreeSet<_>>();
    if selected.iter().any(|v| !source.vertices.contains_key(v)) {
        return Err(invalid(
            "rounded vertex bevel selection contains an unknown vertex",
        ));
    }
    if source
        .faces
        .values()
        .any(|f| f.vertices.iter().filter(|v| selected.contains(v)).count() > 1)
    {
        return Err(unsupported(
            "rounded vertex bevel requires disjoint source-face neighborhoods",
        ));
    }
    let w = f64::from(width);
    let mut mesh = source.clone();
    let mut provenance = BTreeMap::new();
    let mut modified = vec![];
    let mut rounded = vec![];
    let mut samples = vec![];
    let mut boundary = BTreeSet::new();
    let mut trimmed = BTreeSet::new();
    let mut policies = BTreeMap::new();
    for &vertex in &selected {
        let origin = source.vertices[&vertex].map(f64::from);
        let parents = source
            .faces
            .iter()
            .filter(|(_, f)| f.vertices.contains(&vertex))
            .map(|(&id, _)| id)
            .collect::<Vec<_>>();
        if parents.len() != 3 {
            return Err(unsupported(
                "rounded vertex bevel requires exactly three incident faces and edges",
            ));
        }
        let mut next = BTreeMap::new();
        let mut face_neighbors = BTreeMap::new();
        for &id in &parents {
            let f = &source.faces[&id];
            if !f.hole_starts.is_empty() || f.quad_diagonal.is_some() || f.vertices.len() + n > 64 {
                return Err(unsupported(
                    "rounded vertex bevel incident faces require ordinary polygons without holes or stored quad diagonals and at most 64 output corners",
                ));
            }
            face_projection(source, f)?;
            let i = f.vertices.iter().position(|v| *v == vertex).unwrap();
            let previous = f.vertices[(i + f.vertices.len() - 1) % f.vertices.len()];
            let following = f.vertices[(i + 1) % f.vertices.len()];
            if next.insert(following, previous).is_some() {
                return Err(unsupported(
                    "rounded vertex bevel fan branches or has inconsistent winding",
                ));
            }
            face_neighbors.insert(id, (previous, following));
        }
        let start = *next.keys().next().unwrap();
        let mut ring = [start; 3];
        for i in 1..3 {
            ring[i] = *next
                .get(&ring[i - 1])
                .ok_or_else(|| unsupported("rounded vertex bevel fan is open"))?;
        }
        if ring.iter().collect::<BTreeSet<_>>().len() != 3 || next.get(&ring[2]) != Some(&start) {
            return Err(unsupported(
                "rounded vertex bevel requires one closed trihedral fan",
            ));
        }
        let mut lengths = [0.; 3];
        let mut directions = [[0.; 3]; 3];
        for j in 0..3 {
            let d = difference(source.vertices[&ring[j]].map(f64::from), origin);
            lengths[j] = dot(d, d).sqrt();
            if !lengths[j].is_finite() || w >= lengths[j] * 0.25 {
                return Err(unsupported(
                    "rounded vertex bevel width must be less than one quarter every incident edge length",
                ));
            }
            directions[j] = normalized(d)?;
        }
        let determinant = dot(directions[0], cross(directions[1], directions[2]));
        if !determinant.is_finite() || determinant.abs() < 0.1 {
            return Err(unsupported(
                "rounded vertex bevel trihedral fan is ill-conditioned (unit-edge determinant below 0.1)",
            ));
        }
        let reciprocal = [
            cross(directions[1], directions[2]),
            cross(directions[2], directions[0]),
            cross(directions[0], directions[1]),
        ]
        .map(|p| p.map(|x| x / determinant));
        let coordinates = |p: [f64; 3]| reciprocal.map(|r| dot(r, difference(p, origin)) / w);
        // The retained source polygons must contain a full corner wedge, with
        // every other source corner beyond the edit's containing tetrahedron.
        for &id in &parents {
            let (previous, following) = face_neighbors[&id];
            let i = ring.iter().position(|v| *v == previous).unwrap();
            let j = ring.iter().position(|v| *v == following).unwrap();
            let f = &source.faces[&id];
            let face_normal = normalized(cross(
                sub(source.vertices[&previous], source.vertices[&vertex]),
                sub(source.vertices[&following], source.vertices[&vertex]),
            ))?;
            // Global face planarity scales with the whole polygon extent. A
            // distant source corner must also honor the local rounding scale,
            // otherwise the claimed source-plane tangent join is undefined.
            if f.vertices.iter().any(|v| {
                dot(
                    difference(source.vertices[v].map(f64::from), origin),
                    face_normal,
                )
                .abs()
                    > w * 2e-6
            }) {
                return Err(unsupported(
                    "rounded vertex bevel incident face exceeds width-relative local-plane residual 2e-6",
                ));
            }
            let missing = (0..3).find(|k| *k != i && *k != j).unwrap();
            // previous -> corner -> following gives inward cross product.
            if dot(face_normal, directions[missing]) <= 1e-7 {
                return Err(unsupported(
                    "rounded vertex bevel requires an outward convex incident fan",
                ));
            }
            for v in f.vertices.iter().filter(|v| **v != vertex) {
                let c = coordinates(source.vertices[v].map(f64::from));
                if c[i] < -1e-6 || c[j] < -1e-6 || c.iter().sum::<f64>() <= 1.00001 {
                    return Err(unsupported(
                        "rounded vertex bevel reaches a nonlocal source-face corner or concave fan",
                    ));
                }
            }
        }
        let extrema = (0..3)
            .map(|j| {
                sample_point(
                    origin,
                    directions,
                    w,
                    std::array::from_fn(|k| if k == j { 1. } else { 0. }),
                )
            })
            .chain(std::iter::once(origin))
            .collect::<Vec<_>>();
        let lo: [f64; 3] =
            std::array::from_fn(|k| extrema.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
        let hi: [f64; 3] = std::array::from_fn(|k| {
            extrema
                .iter()
                .map(|p| p[k])
                .fold(f64::NEG_INFINITY, f64::max)
        });
        // Conservative locality certificate: no remote face's box may touch the
        // containing tetrahedron's box. It intentionally rejects ambiguous reach.
        for (&id, f) in &source.faces {
            if parents.contains(&id) {
                continue;
            }
            if (0..3).all(|k| {
                let min = f
                    .vertices
                    .iter()
                    .map(|v| f64::from(source.vertices[v][k]))
                    .fold(f64::INFINITY, f64::min);
                let max = f
                    .vertices
                    .iter()
                    .map(|v| f64::from(source.vertices[v][k]))
                    .fold(f64::NEG_INFINITY, f64::max);
                max >= lo[k] - w * 1e-6 && min <= hi[k] + w * 1e-6
            }) {
                return Err(unsupported(
                    "rounded vertex bevel local support box reaches a remote source face",
                ));
            }
        }
        let colored = parents
            .iter()
            .filter(|id| source.game_attributes.colors.contains_key(id))
            .count();
        if colored != 0 && colored != 3 {
            return Err(unsupported(
                "rounded vertex bevel requires colors on every incident face or none",
            ));
        }
        let has_uv1 = parents
            .iter()
            .any(|id| source.game_attributes.uv1.contains_key(id));
        let color_origin: [f64; 4] = std::array::from_fn(|k| {
            if colored == 0 {
                0.
            } else {
                parents
                    .iter()
                    .map(|id| {
                        let f = &source.faces[id];
                        f64::from(
                            source.game_attributes.colors[id]
                                [f.vertices.iter().position(|v| *v == vertex).unwrap()][k],
                        )
                    })
                    .sum::<f64>()
                    / 3.
            }
        });
        let color_slopes: [[f64; 4]; 3] = std::array::from_fn(|j| {
            std::array::from_fn(|k| {
                if colored == 0 {
                    0.
                } else {
                    parents
                        .iter()
                        .filter(|id| source.faces[id].vertices.contains(&ring[j]))
                        .map(|id| {
                            let f = &source.faces[id];
                            let c = &source.game_attributes.colors[id];
                            (f64::from(
                                c[f.vertices.iter().position(|v| *v == ring[j]).unwrap()][k],
                            ) - f64::from(
                                c[f.vertices.iter().position(|v| *v == vertex).unwrap()][k],
                            )) * w
                                / lengths[j]
                        })
                        .sum::<f64>()
                        / 2.
                }
            })
        });
        let mut lattice = BTreeMap::new();
        let mut barycentrics = BTreeMap::new();
        for a in 0..=n {
            for b in 0..=n - a {
                let c = n - a - b;
                let bary = [
                    a as f64 / n as f64,
                    b as f64 / n as f64,
                    c as f64 / n as f64,
                ];
                let expected = sample_point(origin, directions, w, bary);
                let point = expected.map(|x| x as f32);
                if (0..3).any(|k| {
                    !point[k].is_finite()
                        || (f64::from(point[k]) - expected[k]).abs()
                            > (w * 1e-6).min(w / (n * n) as f64 * 1e-3)
                }) {
                    return Err(unsupported(
                        "rounded vertex bevel exceeds width-relative f32 rounding audit 1e-6",
                    ));
                }
                let id = add_vertex(&mut mesh, point)?;
                lattice.insert((a, b), id);
                barycentrics.insert(id, bary);
                samples.push(id);
            }
        }
        let endpoint = |j: usize| match j {
            0 => lattice[&(n, 0)],
            1 => lattice[&(0, n)],
            _ => lattice[&(0, 0)],
        };
        for (j, &neighbor) in ring.iter().enumerate() {
            let old = source
                .edges
                .values()
                .find(|e| key(e.vertices) == key([vertex, neighbor]))
                .ok_or_else(|| invalid("rounded vertex bevel incident edge is absent"))?;
            let pair = key([endpoint(j), neighbor]);
            policies.insert(pair, (old.seam, old.crease));
            trimmed.insert(pair);
        }
        for &id in &parents {
            let old = &source.faces[&id];
            let (previous, following) = face_neighbors[&id];
            let p = ring.iter().position(|v| *v == previous).unwrap();
            let q = ring.iter().position(|v| *v == following).unwrap();
            let index = old.vertices.iter().position(|v| *v == vertex).unwrap();
            let ip = old.vertices.iter().position(|v| *v == previous).unwrap();
            let iq = old.vertices.iter().position(|v| *v == following).unwrap();
            let mut face = old.clone();
            face.vertices.clear();
            face.corner_uvs.clear();
            face.quad_diagonal = None;
            let mut uv1 = source.game_attributes.uv1.get(&id).map(|_| vec![]);
            let mut colors = source.game_attributes.colors.get(&id).map(|_| vec![]);
            let mut path = vec![];
            for i in 0..old.vertices.len() {
                if i == index {
                    for step in 0..=n {
                        let mut counts = [0; 3];
                        counts[p] = n - step;
                        counts[q] = step;
                        let v = lattice[&(counts[0], counts[1])];
                        let b = barycentrics[&v];
                        let u = w * b[p] * b[p] / lengths[p];
                        let t = w * b[q] * b[q] / lengths[q];
                        face.vertices.push(v);
                        path.push(v);
                        face.corner_uvs.push(interpolate(
                            old.corner_uvs[index],
                            old.corner_uvs[ip],
                            old.corner_uvs[iq],
                            u,
                            t,
                        )?);
                        if let Some(values) = &mut uv1 {
                            let src = &source.game_attributes.uv1[&id];
                            values.push(interpolate(src[index], src[ip], src[iq], u, t)?);
                        }
                        if let Some(values) = &mut colors {
                            let src = &source.game_attributes.colors[&id];
                            values.push(interpolate(src[index], src[ip], src[iq], u, t)?);
                        }
                    }
                } else {
                    face.vertices.push(old.vertices[i]);
                    face.corner_uvs.push(old.corner_uvs[i]);
                    if let Some(values) = &mut uv1 {
                        values.push(source.game_attributes.uv1[&id][i]);
                    }
                    if let Some(values) = &mut colors {
                        values.push(source.game_attributes.colors[&id][i]);
                    }
                }
            }
            for pair in path.windows(2) {
                let pair = key([pair[0], pair[1]]);
                boundary.insert(pair);
                policies.insert(pair, (true, 0.));
            }
            mesh.faces.insert(id, face);
            if let Some(values) = uv1 {
                mesh.game_attributes.uv1.insert(id, values);
            }
            if let Some(values) = colors {
                mesh.game_attributes.colors.insert(id, values);
            }
            provenance.insert(id, vec![id]);
            modified.push(id);
        }
        // The lattice's (a,b) orientation follows e0,e1,e2, already in cap order.
        for a in 0..n {
            for b in 0..n - a {
                let mut triangles =
                    vec![[lattice[&(a, b)], lattice[&(a + 1, b)], lattice[&(a, b + 1)]]];
                if a + b + 1 < n {
                    triangles.push([
                        lattice[&(a + 1, b)],
                        lattice[&(a + 1, b + 1)],
                        lattice[&(a, b + 1)],
                    ]);
                }
                for triangle in triangles {
                    let uv = triangle
                        .iter()
                        .map(|v| {
                            let b = barycentrics[v];
                            [b[0] as f32, b[1] as f32]
                        })
                        .collect::<Vec<_>>();
                    let face = add_face(
                        &mut mesh,
                        triangle.to_vec(),
                        uv.clone(),
                        source.faces[&parents[0]].material,
                    )?;
                    mesh.faces.get_mut(&face).unwrap().shading = FaceShading::Smooth;
                    if has_uv1 {
                        mesh.game_attributes.uv1.insert(face, uv);
                    }
                    if colored != 0 {
                        let values = triangle
                            .iter()
                            .map(|v| {
                                let b = barycentrics[v];
                                let expected = std::array::from_fn(|k| {
                                    color_origin[k]
                                        + (0..3)
                                            .map(|j| color_slopes[j][k] * b[j] * b[j])
                                            .sum::<f64>()
                                });
                                let scale = color_origin
                                    .iter()
                                    .chain(color_slopes.iter().flatten())
                                    .map(|x| x.abs())
                                    .fold(0., f64::max);
                                checked_channels(expected, scale)
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        mesh.game_attributes.colors.insert(face, values);
                    }
                    provenance.insert(face, parents.clone());
                    rounded.push(face);
                }
            }
        }
    }
    for vertex in selected {
        mesh.vertices.remove(&vertex);
    }
    rebuild_edges(&mut mesh)?;
    for e in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(e.vertices)) {
            e.seam = seam;
            e.crease = crease;
        }
    }
    validate(&mesh)?;
    if triangulate(&mesh)?.mesh.triangles.len() > 32768 {
        return Err(unsupported(
            "rounded vertex bevel output exceeds 32768 triangles",
        ));
    }
    solid_orientation::certify(&mesh)?;
    let mut faces = modified.clone();
    faces.extend(&rounded);
    let mut result = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), faces),
            ("modified_faces".into(), modified),
            ("bevel_faces".into(), rounded),
        ]),
        provenance,
    )?;
    result.vertex_roles.insert("cut_vertices".into(), samples);
    for (name, pairs) in [("bevel_boundary", boundary), ("trimmed_edges", trimmed)] {
        result.edge_roles.insert(
            name.into(),
            result
                .topology
                .edges
                .iter()
                .filter(|(_, e)| pairs.contains(&key(e.vertices)))
                .map(|(&id, _)| id)
                .collect(),
        );
    }
    Ok(result)
}
