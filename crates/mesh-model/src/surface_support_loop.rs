//! Intrinsic parallel cuts in a compatible faceted quad collar.
//! Each source triangle is partitioned, so its represented surface is retained.
use super::*;

type Incidence = BTreeMap<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>;

#[derive(Clone)]
struct Developed {
    owner: FaceId,
    vertices: [VertexId; 4],
    xy: [[f64; 2]; 4],
    triangles: Vec<[usize; 3]>,
    diagonal: [usize; 2],
}
#[derive(Clone)]
struct Sample {
    vertex: VertexId,
    weights: [f64; 4],
}

fn length(a: [f32; 3], b: [f32; 3]) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}
fn point(source: &PolyMesh, vertices: [VertexId; 4], weights: [f64; 4]) -> [f64; 3] {
    std::array::from_fn(|k| {
        (0..4)
            .map(|j| f64::from(source.vertices[&vertices[j]][k]) * weights[j])
            .sum()
    })
}
fn weights(a: usize, b: usize, t: f64) -> [f64; 4] {
    let mut w = [0.; 4];
    w[a] += 1. - t;
    w[b] += t;
    w
}

/// Unfold using edge lengths of the selected source triangles, not a bilinear patch.
fn develop(
    source: &PolyMesh,
    owner: FaceId,
    a: VertexId,
    b: VertexId,
) -> Result<Developed, ModelError> {
    let f = &source.faces[&owner];
    let root = f.vertices.iter().position(|&v| v == a).unwrap();
    let indices: [usize; 4] = std::array::from_fn(|i| (root + i) % 4);
    let vertices = indices.map(|i| f.vertices[i]);
    if vertices[1] != b {
        return Err(unsupported(
            "surface support loop has inconsistent side winding",
        ));
    }
    let triangles = face_triangles(source, f)?
        .into_iter()
        .map(|t| t.map(|i| indices.iter().position(|&j| j == i).unwrap()))
        .collect::<Vec<_>>();
    let shared = (0..4)
        .filter(|i| triangles.iter().all(|t| t.contains(i)))
        .collect::<Vec<_>>();
    let diagonal = [shared[0], shared[1]];
    let mut xy = [[0.; 2]; 4];
    xy[1][0] = length(source.vertices[&a], source.vertices[&b]);
    let mut known = [true, true, false, false];
    for _ in 0..2 {
        let t = triangles
            .iter()
            .find(|t| t.iter().filter(|&&i| known[i]).count() == 2)
            .ok_or_else(|| unsupported("surface support loop cannot develop selected quad"))?;
        let start = (0..3)
            .find(|&i| known[t[i]] && known[t[(i + 1) % 3]])
            .unwrap();
        let [u, v, w] = [t[start], t[(start + 1) % 3], t[(start + 2) % 3]];
        let uv = length(source.vertices[&vertices[u]], source.vertices[&vertices[v]]);
        let uw = length(source.vertices[&vertices[u]], source.vertices[&vertices[w]]);
        let vw = length(source.vertices[&vertices[v]], source.vertices[&vertices[w]]);
        let x = (uw * uw + uv * uv - vw * vw) / (2. * uv);
        let h2 = uw * uw - x * x;
        if !h2.is_finite() || h2 <= 0. {
            return Err(unsupported(
                "surface support loop has degenerate developed triangle",
            ));
        }
        let direction = [(xy[v][0] - xy[u][0]) / uv, (xy[v][1] - xy[u][1]) / uv];
        xy[w] = [
            xy[u][0] + direction[0] * x - direction[1] * h2.sqrt(),
            xy[u][1] + direction[1] * x + direction[0] * h2.sqrt(),
        ];
        known[w] = true;
    }
    Ok(Developed {
        owner,
        vertices,
        xy,
        triangles,
        diagonal,
    })
}

fn interpolate<const N: usize>(
    values: &[[f32; N]],
    samples: &[Sample],
    indices: [usize; 4],
) -> Result<Vec<[f32; N]>, ModelError> {
    let scale = values
        .iter()
        .flatten()
        .map(|v| f64::from(v.abs()))
        .fold(1., f64::max);
    samples
        .iter()
        .map(|s| {
            let p: [f64; N] = std::array::from_fn(|k| {
                (0..4)
                    .map(|j| f64::from(values[indices[j]][k]) * s.weights[j])
                    .sum()
            });
            let q = p.map(|v| v as f32);
            if p.iter()
                .zip(q)
                .any(|(p, q)| !q.is_finite() || (p - f64::from(q)).abs() > scale * 2e-6)
            {
                return Err(unsupported(
                    "surface support loop exceeds channel-relative attribute precision",
                ));
            }
            Ok(q)
        })
        .collect()
}

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    side_faces: &[FaceId],
    distance: f32,
    miter_limit: f32,
) -> Result<OperationPlan, ModelError> {
    if !distance.is_finite()
        || distance <= 0.
        || !miter_limit.is_finite()
        || !(1.0..=64.0).contains(&miter_limit)
    {
        return Err(invalid(
            "surface support loop requires positive finite distance and miter limit in [1,64]",
        ));
    }
    let count = edges.len();
    if !(3..=256).contains(&count)
        || edges.iter().collect::<BTreeSet<_>>().len() != count
        || side_faces.len() != count
        || side_faces.iter().collect::<BTreeSet<_>>().len() != count
    {
        return Err(invalid(
            "surface support loop requires 3..256 distinct edges and equally many distinct side faces",
        ));
    }
    if source.faces.len().saturating_add(3 * count) > 4096
        || source.vertices.len().saturating_add(2 * count) > 16384
        || source.edges.len().saturating_add(5 * count) > 32768
    {
        return Err(unsupported(
            "surface support loop source plus candidate exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let triangles = source.faces.values().fold(0usize, |n, f| {
        n.saturating_add(
            f.vertices
                .len()
                .saturating_add(f.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    });
    if triangles.saturating_add(4 * count) > 16384 {
        return Err(unsupported(
            "surface support loop source plus candidate exceeds 16384 triangles",
        ));
    }
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("surface support loop requires live edges"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let sides = select_faces(source, side_faces)?;
    let mut incidence = Incidence::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            let [a, b] = [f.vertices[i], f.vertices[j]];
            incidence.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeSet::new();
    let mut used = BTreeSet::new();
    for pair in &selected {
        let entries = incidence
            .get(pair)
            .ok_or_else(|| invalid("surface support loop edge has no incident face"))?;
        if entries.len() != 2 || entries[0].1 != entries[1].2 || entries[0].2 != entries[1].1 {
            return Err(unsupported(
                "surface support loop requires internal oriented manifold edges",
            ));
        }
        let chosen = entries
            .iter()
            .filter(|(f, _, _)| sides.contains(f))
            .collect::<Vec<_>>();
        if chosen.len() != 1 || !used.insert(chosen[0].0) {
            return Err(unsupported(
                "surface support loop requires exactly one distinct side face per root edge",
            ));
        }
        let &(owner, a, b) = chosen[0];
        if next.insert(a, (b, owner)).is_some() || !previous.insert(b) {
            return Err(unsupported(
                "surface support loop branches or has mixed winding",
            ));
        }
    }
    if used != sides || next.keys().any(|v| !previous.contains(v)) {
        return Err(unsupported(
            "surface support loop requires one closed loop and its incident side faces",
        ));
    }
    let start = *next.first_key_value().unwrap().0;
    let mut cursor = start;
    let mut ordered = vec![];
    while let Some((b, owner)) = next.remove(&cursor) {
        ordered.push((cursor, b, owner));
        cursor = b;
    }
    if !next.is_empty() || cursor != start {
        return Err(unsupported(
            "surface support loop requires one simple connected closed loop",
        ));
    }
    let roots = ordered.iter().map(|t| t.0).collect::<BTreeSet<_>>();
    let mut outer = BTreeMap::new();
    for &(a, b, owner) in &ordered {
        let f = &source.faces[&owner];
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(unsupported(
                "surface support loop requires unholed quad side faces",
            ));
        }
        let i = f.vertices.iter().position(|&v| v == a).unwrap();
        if f.vertices[(i + 1) % 4] != b {
            return Err(unsupported(
                "surface support loop has inconsistent side winding",
            ));
        }
        for (root, far) in [(a, f.vertices[(i + 3) % 4]), (b, f.vertices[(i + 2) % 4])] {
            if roots.contains(&far) || outer.insert(root, far).is_some_and(|old| old != far) {
                return Err(unsupported(
                    "surface support loop requires one conforming quad collar",
                ));
            }
        }
    }
    if outer.values().collect::<BTreeSet<_>>().len() != outer.len() {
        return Err(unsupported(
            "surface support loop outer boundary must be simple",
        ));
    }
    for (&a, &b) in &outer {
        let entries = &incidence[&key([a, b])];
        if entries.len() != 2 || entries.iter().any(|e| !sides.contains(&e.0)) {
            return Err(unsupported(
                "surface support loop rails require exactly two selected incident faces",
            ));
        }
    }
    boundary_extrude::source_budget(source)?;
    let developed = ordered
        .iter()
        .map(|&(a, b, f)| develop(source, f, a, b))
        .collect::<Result<Vec<_>, _>>()?;
    let d = f64::from(distance);
    let mut feature = d;
    let mut cuts = BTreeMap::<[VertexId; 2], (f64, [f64; 3])>::new();
    let mut hits = vec![];
    for f in &developed {
        feature = feature.min(length(
            source.vertices[&f.vertices[0]],
            source.vertices[&f.vertices[1]],
        ));
        // Both rails and the stored diagonal must cross the parallel in their interiors.
        for [i, j] in [[0, 3], [1, 2], f.diagonal] {
            let (i, j) = if f.xy[i][1] < f.xy[j][1] {
                (i, j)
            } else {
                (j, i)
            };
            if f.xy[i][1] > 0. || f.xy[j][1] <= d {
                return Err(unsupported(
                    "surface support loop reaches or leaves its developed collar",
                ));
            }
            let t = (d - f.xy[i][1]) / (f.xy[j][1] - f.xy[i][1]);
            if !t.is_finite() || t <= 0. || t >= 1. {
                return Err(unsupported("surface support loop has invalid intersection"));
            }
            let a = f.vertices[i];
            let b = f.vertices[j];
            let w = weights(i, j, t);
            let p = point(source, f.vertices, w);
            let span = length(source.vertices[&a], source.vertices[&b]);
            feature = feature.min(span * t).min(span * (1. - t));
            let fraction = if a < b { t } else { 1. - t };
            hits.push((key([a, b]), fraction, p));
            cuts.entry(key([a, b])).or_insert((fraction, p));
            if key([a, b]) != key(f.diagonal.map(|i| f.vertices[i]))
                && span * t > d * f64::from(miter_limit) * (1. + 1e-12)
            {
                return Err(unsupported(
                    "surface support loop exceeds explicit miter limit",
                ));
            }
        }
    }
    // Include both pieces of the parallel in the final feature scale.
    for f in &developed {
        let mut p = vec![];
        for pair in [[0, 3], [1, 2], f.diagonal] {
            p.push(cuts[&key(pair.map(|i| f.vertices[i]))].1);
        }
        for i in 0..2 {
            let delta: [f64; 3] = std::array::from_fn(|k| p[i][k] - p[2][k]);
            feature = feature.min(dot(delta, delta).sqrt());
        }
    }
    // Triangle altitudes bound thin source facets and thin partition remainders,
    // including cancellation near a diagonal endpoint. This precedes f32 placement.
    for f in &developed {
        for t in &f.triangles {
            for inside in [true, false] {
                let mut polygon = vec![];
                for k in 0..3 {
                    let a = t[k];
                    let b = t[(k + 1) % 3];
                    if (f.xy[a][1] < d) == inside {
                        polygon.push(source.vertices[&f.vertices[a]].map(f64::from));
                    }
                    if (f.xy[a][1] < d) != (f.xy[b][1] < d) {
                        polygon.push(cuts[&key([f.vertices[a], f.vertices[b]])].1);
                    }
                }
                for k in 1..polygon.len() - 1 {
                    let delta = |a: usize, b: usize| {
                        std::array::from_fn::<_, 3, _>(|j| polygon[a][j] - polygon[b][j])
                    };
                    let e = delta(k, 0);
                    let g = delta(k + 1, 0);
                    let h = delta(k + 1, k);
                    let n = cross(e, g);
                    let longest = dot(e, e).sqrt().max(dot(g, g).sqrt()).max(dot(h, h).sqrt());
                    feature = feature.min(dot(n, n).sqrt() / longest);
                }
            }
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "surface support loop has collapsed final feature",
        ));
    }
    for (pair, t, p) in &hits {
        let (_, q) = cuts[pair];
        let delta: [f64; 3] = std::array::from_fn(|k| p[k] - q[k]);
        if dot(delta, delta).sqrt() > feature * 2e-6
            || (t - cuts[pair].0).abs()
                * length(source.vertices[&pair[0]], source.vertices[&pair[1]])
                > feature * 2e-6
        {
            return Err(unsupported(
                "surface support loop incompatible developed rail intersections",
            ));
        }
    }
    // Keep original operands in the conditioning audit, before cancellation/interpolation.
    for f in &developed {
        if f.vertices
            .iter()
            .flat_map(|v| source.vertices[v])
            .any(|v| f64::from(v).abs() > feature * 1e8)
            || f.xy.iter().flatten().any(|v| v.abs() > feature * 1e8)
        {
            return Err(unsupported(
                "surface support loop exceeds final feature-relative operand conditioning bound",
            ));
        }
    }
    let mut mesh = source.clone();
    let mut cut_ids = BTreeMap::new();
    for (&pair, &(_, p)) in &cuts {
        cut_ids.insert(
            pair,
            add_vertex(&mut mesh, boundary_extrude::represented(p, feature)?)?,
        );
    }
    let mut strip = vec![];
    let mut modified = vec![];
    let mut provenance = BTreeMap::new();
    let mut loop_pairs = BTreeSet::new();
    let mut diagonal_pairs = BTreeSet::new();
    for f in &developed {
        let parent = &source.faces[&f.owner];
        let indices = f
            .vertices
            .map(|v| parent.vertices.iter().position(|&p| p == v).unwrap());
        mesh.faces.remove(&f.owner);
        mesh.game_attributes.uv1.remove(&f.owner);
        mesh.game_attributes.colors.remove(&f.owner);
        let diag = f.diagonal.map(|i| f.vertices[i]);
        let mid = cut_ids[&key(diag)];
        diagonal_pairs.insert(key([diag[0], mid]));
        diagonal_pairs.insert(key([mid, diag[1]]));
        for &t in &f.triangles {
            let original = t.map(|i| source.vertices[&f.vertices[i]]);
            let e = sub(original[1], original[0]);
            let g = sub(original[2], original[0]);
            let normal = cross(e, g);
            let normal_squared = dot(normal, normal);
            let yg = f.xy[t[2]][1] - f.xy[t[0]][1];
            let ye = f.xy[t[1]][1] - f.xy[t[0]][1];
            let gn = cross(g, normal);
            let ne = cross(normal, e);
            let gradient: [f64; 3] =
                std::array::from_fn(|k| (ye * gn[k] + yg * ne[k]) / normal_squared);
            for inside in [true, false] {
                let mut samples = vec![];
                for k in 0..3 {
                    let a = t[k];
                    let b = t[(k + 1) % 3];
                    let keep = if inside {
                        f.xy[a][1] < d
                    } else {
                        f.xy[a][1] > d
                    };
                    if keep {
                        samples.push(Sample {
                            vertex: f.vertices[a],
                            weights: weights(a, a, 0.),
                        });
                    }
                    if (f.xy[a][1] < d) != (f.xy[b][1] < d) {
                        let pair = key([f.vertices[a], f.vertices[b]]);
                        let fraction = cuts[&pair].0;
                        let fraction = if f.vertices[a] < f.vertices[b] {
                            fraction
                        } else {
                            1. - fraction
                        };
                        let w = weights(a, b, fraction);
                        // Audit physical distance using each triangle's isometry, and its
                        // represented point against the exact source-edge interpolation.
                        let y = (0..4).map(|j| w[j] * f.xy[j][1]).sum::<f64>();
                        let precise = point(source, f.vertices, w);
                        let represented = mesh.vertices[&cut_ids[&pair]].map(f64::from);
                        let residual: [f64; 3] =
                            std::array::from_fn(|k| precise[k] - represented[k]);
                        let from_origin: [f64; 3] =
                            std::array::from_fn(|k| represented[k] - f64::from(original[0][k]));
                        let represented_y = f.xy[t[0]][1] + dot(gradient, from_origin);
                        if (y - d).abs() > feature * 2e-6
                            || (represented_y - d).abs() > feature * 2e-6
                            || dot(normal, from_origin).abs()
                                > normal_squared.sqrt() * feature * 2e-6
                            || dot(residual, residual).sqrt() > feature * 2e-6
                        {
                            return Err(unsupported(
                                "surface support loop exceeds final feature-relative surface/distance residual",
                            ));
                        }
                        samples.push(Sample {
                            vertex: cut_ids[&pair],
                            weights: w,
                        });
                    }
                }
                if !(3..=4).contains(&samples.len()) {
                    return Err(unsupported(
                        "surface support loop has invalid triangle partition",
                    ));
                }
                let id = add_face(
                    &mut mesh,
                    samples.iter().map(|s| s.vertex).collect(),
                    interpolate(&parent.corner_uvs, &samples, indices)?,
                    parent.material,
                )?;
                mesh.faces.get_mut(&id).unwrap().shading = parent.shading;
                if let Some(values) = source.game_attributes.uv1.get(&f.owner) {
                    mesh.game_attributes
                        .uv1
                        .insert(id, interpolate(values, &samples, indices)?);
                }
                if let Some(values) = source.game_attributes.colors.get(&f.owner) {
                    mesh.game_attributes
                        .colors
                        .insert(id, interpolate(values, &samples, indices)?);
                }
                for tri in face_triangles(&mesh, &mesh.faces[&id])? {
                    let p = tri.map(|i| mesh.vertices[&mesh.faces[&id].vertices[i]]);
                    if dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), normal) <= 0. {
                        return Err(unsupported(
                            "surface support loop inverts a source triangle partition",
                        ));
                    }
                }
                let intersections = samples
                    .iter()
                    .filter(|s| !source.vertices.contains_key(&s.vertex))
                    .map(|s| s.vertex)
                    .collect::<Vec<_>>();
                if intersections.len() != 2 {
                    return Err(unsupported(
                        "surface support loop requires two intersections per source triangle",
                    ));
                }
                loop_pairs.insert(key([intersections[0], intersections[1]]));
                provenance.insert(id, vec![f.owner]);
                if inside {
                    strip.push(id)
                } else {
                    modified.push(id)
                }
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    for (&root, &far) in &outer {
        let pair = key([root, far]);
        let mid = cut_ids[&pair];
        let old = source
            .edges
            .values()
            .find(|e| key(e.vertices) == pair)
            .unwrap();
        for e in mesh
            .edges
            .values_mut()
            .filter(|e| [key([root, mid]), key([mid, far])].contains(&key(e.vertices)))
        {
            e.seam = old.seam;
            e.crease = old.crease;
        }
    }
    let mut result = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("strip".into(), strip), ("modified".into(), modified)]),
        provenance,
    )?;
    boundary_extrude::install_edge_role(&mut result, "root", &selected);
    boundary_extrude::install_edge_role(&mut result, "loop", &loop_pairs);
    boundary_extrude::install_edge_role(&mut result, "source_diagonals", &diagonal_pairs);
    result
        .vertex_roles
        .insert("loop".into(), cut_ids.values().copied().collect());
    Ok(result)
}
