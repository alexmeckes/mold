//! Pinned arc-length reconstruction of planar face boundaries and quad collars.
use super::*;

fn distance(a: [f32; 3], b: [f32; 3]) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

/// Reconstruct a planar face or a one-quad-per-edge collar, retaining pin and
/// opposite-ring identities and replacing the actual selected boundary.
pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    seed: VertexId,
    pins: &[VertexId],
    count: u32,
) -> Result<OperationPlan, ModelError> {
    detailed(source, edges, seed, pins, count).map(|(plan, _)| plan)
}

pub(crate) type PreciseTargets = BTreeMap<VertexId, [f64; 3]>;

pub(crate) fn detailed(
    source: &PolyMesh,
    edges: &[EdgeId],
    seed: VertexId,
    pins: &[VertexId],
    count: u32,
) -> Result<(OperationPlan, PreciseTargets), ModelError> {
    if !(3..=64).contains(&count)
        || !(3..=64).contains(&edges.len())
        || pins.is_empty()
        || pins.len() > count as usize
        || pins.len() > 64
    {
        return Err(invalid(
            "resample boundary requires 3..64 edges/output vertices and 1..count pins",
        ));
    }
    if source.edges.len() > 32768 {
        return Err(unsupported("resample boundary source exceeds 32768 edges"));
    }
    // All source and output bounds are checked before the spatial source audit.
    boundary_extrude::source_budget(source)?;
    let selected = edges.iter().copied().collect::<BTreeSet<_>>();
    let pins_set = pins.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != edges.len() || pins_set.len() != pins.len() || !pins_set.contains(&seed) {
        return Err(invalid(
            "resample boundary requires distinct edges/pins and an explicitly pinned seed",
        ));
    }
    let mut pairs = BTreeMap::new();
    for &id in edges {
        let edge = source
            .edges
            .get(&id)
            .ok_or_else(|| invalid("missing resample boundary edge"))?;
        pairs.insert(key(edge.vertices), (edge.seam, edge.crease));
    }
    let mut owners = BTreeSet::new();
    for pair in pairs.keys() {
        let incident = source
            .faces
            .iter()
            .filter_map(|(&id, face)| {
                face.boundary_corner_pairs()
                    .ok()?
                    .into_iter()
                    .any(|(i, j)| key([face.vertices[i], face.vertices[j]]) == *pair)
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        if incident.len() != 1 {
            return Err(unsupported(
                "resample requires one incident face per selected boundary edge",
            ));
        }
        owners.insert(incident[0]);
    }
    if owners.len() != 1 {
        return collar(source, edges, seed, pins, count, &owners)
            .map(|plan| (plan, BTreeMap::new()));
    }
    let owner = *owners.first().unwrap();
    let face = &source.faces[&owner];
    if !face.hole_starts.is_empty()
        || face.quad_diagonal.is_some()
        || face.vertices.len() != edges.len()
    {
        return Err(unsupported(
            "resample requires the complete boundary of one ordinary planar face without holes",
        ));
    }
    let mut order = face.vertices.clone();
    let start = order
        .iter()
        .position(|&v| v == seed)
        .ok_or_else(|| invalid("resample seed is not on the selected boundary"))?;
    order.rotate_left(start);
    if pins_set.iter().any(|v| !order.contains(v)) {
        return Err(invalid(
            "resample pins must belong to the selected boundary",
        ));
    }
    let n = order.len();
    if (0..n).any(|i| !pairs.contains_key(&key([order[i], order[(i + 1) % n]]))) {
        return Err(invalid(
            "resample edges must be one complete simple face boundary",
        ));
    }
    let boundary = order.iter().copied().collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(&id, f)| id != owner && f.vertices.iter().any(|v| boundary.contains(v)))
    {
        return Err(unsupported(
            "resample rejects boundary vertices attached to other source faces",
        ));
    }
    let mut pin_indices = order
        .iter()
        .enumerate()
        .filter_map(|(i, v)| pins_set.contains(v).then_some(i))
        .collect::<Vec<_>>();
    pin_indices.push(n);
    let lengths = (0..n)
        .map(|i| {
            distance(
                source.vertices[&order[i]],
                source.vertices[&order[(i + 1) % n]],
            )
        })
        .collect::<Vec<_>>();
    let spans = pin_indices
        .windows(2)
        .map(|w| lengths[w[0]..w[1]].iter().sum::<f64>())
        .collect::<Vec<_>>();
    if spans.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return Err(unsupported(
            "resample requires positive finite pin-span lengths",
        ));
    }
    // Reserve one edge per pin interval, then distribute remaining edges by
    // largest remainder. Equal remainders follow seed-relative source winding.
    let remaining = count as usize - spans.len();
    let total = spans.iter().sum::<f64>();
    let quotas = spans
        .iter()
        .map(|s| *s / total * remaining as f64)
        .collect::<Vec<_>>();
    let mut allocations = quotas
        .iter()
        .map(|q| 1 + q.floor() as usize)
        .collect::<Vec<_>>();
    let mut ranked = (0..spans.len()).collect::<Vec<_>>();
    ranked.sort_by(|&a, &b| {
        (quotas[b] - quotas[b].floor())
            .total_cmp(&(quotas[a] - quotas[a].floor()))
            .then(a.cmp(&b))
    });
    let missing = count as usize - allocations.iter().sum::<usize>();
    for &i in ranked.iter().take(missing) {
        allocations[i] += 1;
    }
    let mut mesh = source.clone();
    let mut precise_targets = BTreeMap::new();
    let mut output = vec![];
    let mut weights = vec![];
    let mut inserted = vec![];
    let mut distances = vec![];
    let mut cumulative = vec![0.];
    for length in &lengths {
        cumulative.push(cumulative.last().unwrap() + length);
    }
    let corner = |v| face.vertices.iter().position(|&q| q == v).unwrap();
    for (span, w) in pin_indices.windows(2).enumerate() {
        for j in 0..allocations[span] {
            let goal = cumulative[w[0]] + spans[span] * j as f64 / allocations[span] as f64;
            distances.push(goal);
            if j == 0 {
                output.push(order[w[0]]);
                weights.push(vec![(corner(order[w[0]]), 1.)]);
                continue;
            }
            let k = cumulative.partition_point(|&d| d <= goal).min(n) - 1;
            let t = (goal - cumulative[k]) / lengths[k];
            let a = order[k];
            let b = order[(k + 1) % n];
            // Exact existing samples retain their identity as well as pins.
            if t <= 1e-12 {
                output.push(a);
                weights.push(vec![(corner(a), 1.)]);
            } else {
                let p = std::array::from_fn(|axis| {
                    f64::from(source.vertices[&a][axis])
                        + (f64::from(source.vertices[&b][axis])
                            - f64::from(source.vertices[&a][axis]))
                            * t
                });
                let feature = (spans[span] / allocations[span] as f64).min(lengths[k]);
                let id = add_vertex(&mut mesh, boundary_extrude::represented(p, feature)?)?;
                precise_targets.insert(id, p);
                output.push(id);
                inserted.push(id);
                weights.push(vec![(corner(a), 1. - t), (corner(b), t)]);
            }
        }
    }
    let out = mesh.faces.get_mut(&owner).unwrap();
    out.vertices = output.clone();
    out.corner_uvs = weights
        .iter()
        .map(|w| interpolate(&face.corner_uvs, w))
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(values) = source.game_attributes.uv1.get(&owner) {
        mesh.game_attributes.uv1.insert(
            owner,
            weights
                .iter()
                .map(|w| interpolate(values, w))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    if let Some(values) = source.game_attributes.colors.get(&owner) {
        mesh.game_attributes.colors.insert(
            owner,
            weights
                .iter()
                .map(|w| interpolate(values, w))
                .collect::<Result<Vec<_>, _>>()?,
        );
    }
    let used = output.iter().copied().collect::<BTreeSet<_>>();
    for id in boundary.difference(&used) {
        mesh.vertices.remove(id);
    }
    rebuild_edges(&mut mesh)?;
    let mut policies = BTreeMap::new();
    for i in 0..output.len() {
        let begin = distances[i];
        let end = if i + 1 == output.len() {
            total
        } else {
            distances[i + 1]
        };
        let covered = (0..n)
            .filter(|&k| {
                cumulative[k] < end - total * 1e-12 && cumulative[k + 1] > begin + total * 1e-12
            })
            .map(|k| pairs[&key([order[k], order[(k + 1) % n]])])
            .collect::<Vec<_>>();
        if covered.is_empty() || covered.iter().any(|p| *p != covered[0]) {
            return Err(unsupported(
                "resample cannot merge conflicting boundary seam/crease policies; pin the policy transitions",
            ));
        }
        policies.insert(key([output[i], output[(i + 1) % output.len()]]), covered[0]);
    }
    for edge in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = policies.get(&key(edge.vertices)) {
            edge.seam = seam;
            edge.crease = crease;
        }
    }
    audit(&mesh, &precise_targets, &[owner])?;
    let normal = |mesh: &PolyMesh, f: &PolyFace| {
        let origin = mesh.vertices[&f.vertices[0]];
        f.vertices[1..].windows(2).fold([0.; 3], |mut n, pair| {
            let m = cross(
                sub(mesh.vertices[&pair[0]], origin),
                sub(mesh.vertices[&pair[1]], origin),
            );
            for k in 0..3 {
                n[k] += m[k];
            }
            n
        })
    };
    if dot(normal(source, face), normal(&mesh, &mesh.faces[&owner])) <= 0. {
        return Err(unsupported(
            "resample boundary reverses source face winding",
        ));
    }
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), vec![owner]),
            ("resampled_faces".into(), vec![owner]),
        ]),
        BTreeMap::from([(owner, vec![owner])]),
    )?;
    plan.vertex_roles.insert("loop".into(), output);
    plan.vertex_roles.insert(
        "pins".into(),
        pin_indices[..pin_indices.len() - 1]
            .iter()
            .map(|&i| order[i])
            .collect(),
    );
    plan.vertex_roles.insert("inserted".into(), inserted);
    boundary_extrude::install_edge_role(&mut plan, "loop", &policies.keys().copied().collect());
    Ok((plan, precise_targets))
}

pub(crate) fn interpolate<const N: usize>(
    values: &[[f32; N]],
    weights: &[(usize, f64)],
) -> Result<[f32; N], ModelError> {
    if weights
        .iter()
        .all(|&(i, _)| values[i] == values[weights[0].0])
    {
        return Ok(values[weights[0].0]);
    }
    let precise = std::array::from_fn::<_, N, _>(|k| {
        weights
            .iter()
            .map(|&(i, w)| f64::from(values[i][k]) * w)
            .sum::<f64>()
    });
    let represented = precise.map(|v| v as f32);
    for k in 0..N {
        let scale = weights
            .iter()
            .map(|&(i, _)| f64::from(values[i][k]).abs())
            .fold(0., f64::max);
        if !represented[k].is_finite()
            || (precise[k] - f64::from(represented[k])).abs() > scale * 2e-6
        {
            return Err(unsupported(
                "resample field interpolation exceeds finite channel-relative f32 bound",
            ));
        }
        // Affine operands of opposite signs can leave a result smaller than
        // f64 can establish reliably. Exact zero from two dyadic endpoints
        // with equal weights remains an exact, meaningful interpolation.
        let operand = weights
            .iter()
            .map(|&(i, w)| (f64::from(values[i][k]) * w).abs())
            .sum::<f64>();
        let exact_zero = weights.len() == 2
            && weights[0].1 == weights[1].1
            && values[weights[0].0][k] == -values[weights[1].0][k];
        if operand > precise[k].abs() * 1e8 && !exact_zero && operand > 0. {
            return Err(unsupported(
                "resample field interpolation has unresolved cancellation",
            ));
        }
    }
    Ok(represented)
}

pub(crate) fn audit(
    mesh: &PolyMesh,
    targets: &PreciseTargets,
    faces: &[FaceId],
) -> Result<(), ModelError> {
    let position = |v: VertexId| {
        targets
            .get(&v)
            .copied()
            .unwrap_or(mesh.vertices[&v].map(f64::from))
    };
    let difference = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
    let mut feature = f64::INFINITY;
    let mut affected = BTreeSet::new();
    for id in faces {
        let face = &mesh.faces[id];
        affected.extend(face.vertices.iter().copied());
        for (i, j) in face.boundary_corner_pairs()? {
            let d = difference(position(face.vertices[i]), position(face.vertices[j]));
            feature = feature.min(dot(d, d).sqrt());
        }
        for triangle in face_triangles(mesh, face)? {
            let p = triangle.map(|i| position(face.vertices[i]));
            let n = cross(difference(p[1], p[0]), difference(p[2], p[0]));
            let area = dot(n, n).sqrt();
            for i in 0..3 {
                let d = difference(p[(i + 1) % 3], p[i]);
                feature = feature.min(area / dot(d, d).sqrt());
            }
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "resample has collapsed resulting edges or triangle altitudes",
        ));
    }
    for v in affected {
        boundary_extrude::represented(position(v), feature)?;
    }
    for id in faces {
        let face = &mesh.faces[id];
        if face.quad_diagonal.is_none() && face.vertices.len() > 3 {
            let origin = mesh.vertices[&face.vertices[0]];
            let mut normal = [0.; 3];
            for pair in face.vertices[1..].windows(2) {
                let n = cross(
                    sub(mesh.vertices[&pair[0]], origin),
                    sub(mesh.vertices[&pair[1]], origin),
                );
                for k in 0..3 {
                    normal[k] += n[k];
                }
            }
            let length = dot(normal, normal).sqrt();
            if length <= 0.
                || face.vertices.iter().any(|v| {
                    dot(sub(mesh.vertices[v], origin), normal).abs() / length > feature * 2e-6
                })
            {
                return Err(unsupported(
                    "resample ordinary face exceeds local-feature planarity bound",
                ));
            }
        }
    }
    Ok(())
}

/// A bounded collar has exactly one quad per selected edge and exactly one
/// opposite edge per quad. Zipper triangles connect its new boundary to the
/// existing opposite ring; no source boundary or attachment is copied apart.
fn collar(
    source: &PolyMesh,
    edges: &[EdgeId],
    seed: VertexId,
    pins: &[VertexId],
    count: u32,
    owners: &BTreeSet<FaceId>,
) -> Result<OperationPlan, ModelError> {
    if owners.len() != edges.len() {
        return Err(unsupported(
            "resample collar requires exactly one distinct quad per selected edge",
        ));
    }
    let selected = edges
        .iter()
        .map(|e| key(source.edges[e].vertices))
        .collect::<BTreeSet<_>>();
    let mut next = BTreeMap::new();
    for &owner in owners {
        let face = &source.faces[&owner];
        if face.vertices.len() != 4 || !face.hole_starts.is_empty() {
            return Err(unsupported(
                "resample collar requires planar source quads without holes",
            ));
        }
        // Extrusions retain a diagonal even on planar sides. Accept those;
        // warped source quads still need a different remeshing construction.
        let mut ordinary = face.clone();
        ordinary.quad_diagonal = None;
        face_triangles(source, &ordinary)?;
        let origin = source.vertices[&face.vertices[0]];
        let normal = cross(
            sub(source.vertices[&face.vertices[1]], origin),
            sub(source.vertices[&face.vertices[2]], origin),
        );
        let normal_length = dot(normal, normal).sqrt();
        let feature = (0..4)
            .map(|i| {
                distance(
                    source.vertices[&face.vertices[i]],
                    source.vertices[&face.vertices[(i + 1) % 4]],
                )
            })
            .fold(f64::INFINITY, f64::min);
        if normal_length <= 0.
            || face.vertices.iter().any(|v| {
                dot(sub(source.vertices[v], origin), normal).abs() / normal_length > feature * 2e-6
            })
        {
            return Err(unsupported(
                "resample collar source quad exceeds local-feature planarity bound",
            ));
        }
        let matches = (0..4)
            .filter(|&i| selected.contains(&key([face.vertices[i], face.vertices[(i + 1) % 4]])))
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err(unsupported(
                "each resample collar quad must have exactly one selected boundary edge",
            ));
        }
        let i = matches[0];
        if next
            .insert(
                face.vertices[i],
                (
                    face.vertices[(i + 1) % 4],
                    face.vertices[(i + 3) % 4],
                    face.vertices[(i + 2) % 4],
                    owner,
                    i,
                ),
            )
            .is_some()
        {
            return Err(unsupported("resample collar selected boundary branches"));
        }
    }
    let mut top = vec![];
    let mut bottom = vec![];
    let mut parents = vec![];
    let mut corners = vec![];
    let mut cursor = seed;
    for _ in 0..edges.len() {
        let (b, d, c, owner, i) = next.remove(&cursor).ok_or_else(|| {
            invalid("resample collar requires one oriented closed boundary containing seed")
        })?;
        top.push(cursor);
        bottom.push(d);
        parents.push(owner);
        corners.push(i);
        cursor = b;
        if let Some(&(_, following, _, _, _)) = next.get(&cursor) {
            if c != following {
                return Err(unsupported(
                    "resample collar opposite edges do not form a connected ring",
                ));
            }
        } else if cursor == seed && c != bottom[0] {
            return Err(unsupported("resample collar opposite ring does not close"));
        }
    }
    let n = top.len();
    let all = top.iter().chain(&bottom).copied().collect::<BTreeSet<_>>();
    if cursor != seed || !next.is_empty() || all.len() != 2 * n {
        return Err(unsupported(
            "resample collar requires disjoint simple boundary and opposite rings",
        ));
    }
    let old_top = top.iter().copied().collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !owners.contains(id) && f.vertices.iter().any(|v| old_top.contains(v)))
    {
        return Err(unsupported(
            "resample collar rejects boundary vertices attached outside the selected collar",
        ));
    }
    let parent = &source.faces[&parents[0]];
    let uv1 = source.game_attributes.uv1.contains_key(&parents[0]);
    let colors = source.game_attributes.colors.contains_key(&parents[0]);
    if parents.iter().any(|id| {
        source.faces[id].material != parent.material
            || source.faces[id].shading != parent.shading
            || source.game_attributes.uv1.contains_key(id) != uv1
            || source.game_attributes.colors.contains_key(id) != colors
    }) {
        return Err(unsupported(
            "resample collar requires uniform material/shading and all-or-none UV1/colors",
        ));
    }
    let mut color_by_vertex = BTreeMap::new();
    if colors {
        for &id in &parents {
            for (&v, &color) in source.faces[&id]
                .vertices
                .iter()
                .zip(&source.game_attributes.colors[&id])
            {
                if color_by_vertex
                    .insert(v, color)
                    .is_some_and(|old| old != color)
                {
                    return Err(unsupported(
                        "resample collar requires matching source corner colors at shared collar vertices",
                    ));
                }
            }
        }
    }
    // The isolated planning cap is private scratch, never published. It lets
    // the identical arc-length sampler audit planar boundary geometry and
    // interpolate boundary fields; its output is then stitched to the real
    // fixed opposite ring, with the real source audited before and after.
    let id = parents[0];
    let mut cap = PolyMesh {
        next_id: source.next_id,
        ..PolyMesh::default()
    };
    cap.vertices = top.iter().map(|&v| (v, source.vertices[&v])).collect();
    cap.edges = edges
        .iter()
        .map(|&e| (e, source.edges[&e].clone()))
        .collect();
    let uvs = parents
        .iter()
        .zip(&corners)
        .map(|(&p, &i)| source.faces[&p].corner_uvs[i])
        .collect::<Vec<_>>();
    cap.faces.insert(
        id,
        PolyFace {
            vertices: top.clone(),
            corner_uvs: uvs,
            material: parent.material,
            shading: parent.shading,
            quad_diagonal: None,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    if uv1 {
        cap.game_attributes.uv1.insert(
            id,
            parents
                .iter()
                .zip(&corners)
                .map(|(&p, &i)| source.game_attributes.uv1[&p][i])
                .collect(),
        );
    }
    if colors {
        cap.game_attributes
            .colors
            .insert(id, top.iter().map(|v| color_by_vertex[v]).collect());
    }
    let (sampled, precise_targets) = detailed(&cap, edges, seed, pins, count)?;
    let new_top = &sampled.vertex_roles["loop"];
    let top_colors = sampled.topology.game_attributes.colors.get(&id);
    let mut mesh = source.clone();
    for &id in owners {
        mesh.faces.remove(&id);
        mesh.game_attributes.uv1.remove(&id);
        mesh.game_attributes.colors.remove(&id);
    }
    for id in &top {
        mesh.vertices.remove(id);
    }
    mesh.vertices
        .extend(sampled.topology.vertices.iter().map(|(&v, &p)| (v, p)));
    mesh.next_id = sampled.topology.next_id;
    let mut old_dist = vec![0.];
    for i in 0..n {
        old_dist.push(
            old_dist.last().unwrap()
                + distance(source.vertices[&top[i]], source.vertices[&top[(i + 1) % n]]),
        );
    }
    let total = old_dist[n];
    let mut new_dist = vec![];
    for &v in new_top {
        // Locate each represented sample on its original polyline. The
        // displacement bound was already checked by the sampler above.
        let p = sampled.topology.vertices[&v];
        let mut best = (f64::INFINITY, 0.);
        for k in 0..n {
            let a = source.vertices[&top[k]];
            let d = sub(source.vertices[&top[(k + 1) % n]], a);
            let t = (dot(sub(p, a), d) / dot(d, d)).clamp(0., 1.);
            let projected: [f64; 3] = std::array::from_fn(|axis| f64::from(a[axis]) + d[axis] * t);
            let error = (0..3)
                .map(|axis| (f64::from(p[axis]) - projected[axis]).powi(2))
                .sum::<f64>();
            let s = old_dist[k] + (old_dist[k + 1] - old_dist[k]) * t;
            if error < best.0 {
                best = (error, s);
            }
        }
        new_dist.push(best.1);
    }
    new_dist[0] = 0.;
    if new_dist.windows(2).any(|w| w[0] >= w[1]) {
        return Err(unsupported(
            "resample collar has unresolved sample ordering",
        ));
    }
    let m = new_top.len();
    let mut faces = vec![];
    let mut provenance = BTreeMap::new();
    let mut i = 0;
    let mut k = 0;
    while i < m || k < n {
        let tn = if i < m {
            if i + 1 == m { total } else { new_dist[i + 1] }
        } else {
            f64::INFINITY
        };
        let bn = if k < n {
            old_dist[k + 1]
        } else {
            f64::INFINITY
        };
        let vertices = if tn <= bn {
            let vertices = vec![new_top[i % m], new_top[(i + 1) % m], bottom[k % n]];
            i += 1;
            vertices
        } else {
            let vertices = vec![new_top[i % m], bottom[(k + 1) % n], bottom[k % n]];
            k += 1;
            vertices
        };
        let chart = vec![[0., 0.], [1., 0.], [0., 1.]];
        let face = add_face(&mut mesh, vertices.clone(), chart.clone(), parent.material)?;
        mesh.faces.get_mut(&face).unwrap().shading = parent.shading;
        if uv1 {
            mesh.game_attributes.uv1.insert(face, chart);
        }
        if let Some(top_colors) = top_colors {
            let values = vertices
                .iter()
                .map(|v| {
                    if let Some(j) = new_top.iter().position(|q| q == v) {
                        top_colors[j]
                    } else {
                        color_by_vertex[v]
                    }
                })
                .collect();
            mesh.game_attributes.colors.insert(face, values);
        }
        faces.push(face);
        provenance.insert(face, parents.clone());
    }
    rebuild_edges(&mut mesh)?;
    let boundary_policies = sampled
        .topology
        .edges
        .values()
        .map(|e| (key(e.vertices), (e.seam, e.crease)))
        .collect::<BTreeMap<_, _>>();
    let old_pairs = source
        .edges
        .values()
        .map(|e| key(e.vertices))
        .collect::<BTreeSet<_>>();
    for edge in mesh.edges.values_mut() {
        if let Some(&(seam, crease)) = boundary_policies.get(&key(edge.vertices)) {
            edge.seam = seam;
            edge.crease = crease;
        } else if !old_pairs.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
    }
    audit(&mesh, &precise_targets, &faces)?;
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("faces".into(), faces.clone()),
            ("resampled_faces".into(), faces),
        ]),
        provenance,
    )?;
    plan.vertex_roles = sampled.vertex_roles;
    boundary_extrude::install_edge_role(
        &mut plan,
        "loop",
        &boundary_policies.keys().copied().collect(),
    );
    let opposite = (0..n)
        .map(|k| key([bottom[k], bottom[(k + 1) % n]]))
        .collect();
    boundary_extrude::install_edge_role(&mut plan, "opposite", &opposite);
    plan.vertex_roles.insert("opposite".into(), bottom);
    Ok(plan)
}
