//! Shape- and field-preserving removal of redundant polygon topology.
use super::*;

pub(crate) fn preflight(source: &PolyMesh) -> Result<(), ModelError> {
    if source.faces.len() > 4096 || source.vertices.len() > 16384 {
        return Err(unsupported(
            "dissolve/knife source exceeds 4096 faces or 16384 vertices",
        ));
    }
    let triangles = source.faces.values().fold(0usize, |sum, f| {
        sum.saturating_add(
            f.vertices
                .len()
                .saturating_add(f.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    });
    if triangles > 16384 {
        return Err(unsupported("dissolve/knife source exceeds 16384 triangles"));
    }
    validate(source)
}

fn unique<T: Copy + Ord>(ids: &[T], maximum: usize) -> Result<BTreeSet<T>, ModelError> {
    let set = ids.iter().copied().collect::<BTreeSet<_>>();
    if ids.is_empty() || ids.len() > maximum || set.len() != ids.len() {
        return Err(invalid(
            "dissolve requires a nonempty bounded unique selection",
        ));
    }
    Ok(set)
}

/// Arithmetic allowance for re-evaluating an f32 affine field, without blending charts.
fn agrees<const N: usize>(actual: [f32; N], expected: [f64; N]) -> bool {
    (0..N).all(|k| {
        (f64::from(actual[k]) - expected[k]).abs()
            <= 8.
                * f64::from(f32::EPSILON)
                * f64::from(actual[k]).abs().max(expected[k].abs()).max(1.)
    })
}

fn interpolated<const N: usize>(values: &[[f32; N]], a: usize, b: usize, t: f64) -> [f64; N] {
    std::array::from_fn(|k| f64::from(values[a][k]) * (1. - t) + f64::from(values[b][k]) * t)
}

pub(crate) fn build_vertices(
    source: &PolyMesh,
    vertices: &[VertexId],
) -> Result<OperationPlan, ModelError> {
    let selected = unique(vertices, 256)?;
    preflight(source)?;
    if selected.iter().any(|v| !source.vertices.contains_key(v)) {
        return Err(invalid("missing dissolve vertex"));
    }
    if source
        .edges
        .values()
        .any(|e| e.vertices.iter().any(|v| selected.contains(v)) && (e.seam || e.crease > 0.))
    {
        return Err(unsupported(
            "dissolve_vertices cannot remove protected incident edges",
        ));
    }
    let mut mesh = source.clone();
    let mut affected = vec![];
    for (&id, f) in &source.faces {
        if !f.vertices.iter().any(|v| selected.contains(v)) {
            continue;
        }
        if f.quad_diagonal.is_some() {
            return Err(unsupported(
                "dissolve_vertices requires ordinary planar incident polygons",
            ));
        }
        affine_face(source, id)?;
        let mut kept = vec![];
        let mut starts = vec![];
        for (ri, ring) in f.ring_ranges()?.into_iter().enumerate() {
            let survivors = ring
                .clone()
                .filter(|&i| !selected.contains(&f.vertices[i]))
                .collect::<Vec<_>>();
            if survivors.len() < 3 {
                return Err(unsupported(
                    "dissolve_vertices must preserve at least three corners per ring",
                ));
            }
            if ri != 0 {
                starts.push(kept.len() as u32);
            }
            for i in ring.clone().filter(|&i| selected.contains(&f.vertices[i])) {
                let a = survivors
                    .iter()
                    .copied()
                    .rev()
                    .find(|&j| j < i)
                    .unwrap_or(*survivors.last().unwrap());
                let b = survivors
                    .iter()
                    .copied()
                    .find(|&j| j > i)
                    .unwrap_or(survivors[0]);
                let pa = source.vertices[&f.vertices[a]];
                let pb = source.vertices[&f.vertices[b]];
                let p = source.vertices[&f.vertices[i]];
                let d = sub(pb, pa);
                let q = sub(p, pa);
                let len2 = dot(d, d);
                let t = dot(q, d) / len2;
                let residual = std::array::from_fn(|k| q[k] - t * d[k]);
                if len2 <= 0. || !(0. ..1.).contains(&t) || dot(residual, residual) > len2 * 1e-14 {
                    return Err(unsupported(
                        "dissolve_vertices only removes strictly collinear redundant corners",
                    ));
                }
                if !agrees(f.corner_uvs[i], interpolated(&f.corner_uvs, a, b, t))
                    || source
                        .game_attributes
                        .uv1
                        .get(&id)
                        .is_some_and(|v| !agrees(v[i], interpolated(v, a, b, t)))
                    || source
                        .game_attributes
                        .colors
                        .get(&id)
                        .is_some_and(|v| !agrees(v[i], interpolated(v, a, b, t)))
                {
                    return Err(unsupported(
                        "dissolve_vertices would change a corner attribute field",
                    ));
                }
            }
            kept.extend(survivors);
        }
        let out = mesh.faces.get_mut(&id).unwrap();
        out.vertices = kept.iter().map(|&i| f.vertices[i]).collect();
        out.corner_uvs = kept.iter().map(|&i| f.corner_uvs[i]).collect();
        out.hole_starts = starts;
        attribute_transfer::corners(
            source,
            &mut mesh,
            id,
            id,
            &kept.iter().map(|&i| vec![(i, 1.)]).collect::<Vec<_>>(),
        );
        affected.push(id);
    }
    if affected.is_empty() {
        return Err(invalid(
            "dissolve_vertices selection has no polygon corners",
        ));
    }
    prune(&mut mesh);
    rebuild_edges(&mut mesh)?;
    let provenance = affected.iter().map(|&id| (id, vec![id])).collect();
    let mut p = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected.clone())]),
        provenance,
    )?;
    p.edge_roles
        .insert("boundary".into(), boundary_edges(&p.topology, &affected)?);
    Ok(p)
}

/// Boundary edits can change ear clipping even when the polygon shape is retained.
pub(crate) fn affine_face(source: &PolyMesh, id: FaceId) -> Result<(), ModelError> {
    let singleton = BTreeSet::from([id]);
    affine_samples(source, &singleton, |id| {
        Some(source.faces[&id].corner_uvs.clone())
    })?;
    affine_samples(source, &singleton, |id| {
        source.game_attributes.uv1.get(&id).cloned()
    })?;
    affine_samples(source, &singleton, |id| {
        source.game_attributes.colors.get(&id).cloned()
    })?;
    Ok(())
}

/// A merged face changes triangulation. Require one affine chart over every source corner.
fn affine_samples<const N: usize>(
    source: &PolyMesh,
    faces: &BTreeSet<FaceId>,
    values: impl Fn(FaceId) -> Option<Vec<[f32; N]>>,
) -> Result<Option<BTreeMap<VertexId, [f32; N]>>, ModelError> {
    let first = *faces.first().unwrap();
    let Some(first_values) = values(first) else {
        if faces.iter().any(|&id| values(id).is_some()) {
            return Err(unsupported(
                "dissolve requires all-or-none optional corner channels",
            ));
        }
        return Ok(None);
    };
    let f = &source.faces[&first];
    let triangle = face_triangles(source, f)?[0];
    let [a, b, c] = triangle.map(|i| source.vertices[&f.vertices[i]]);
    let ab = sub(b, a);
    let ac = sub(c, a);
    let aa = dot(ab, ab);
    let bb = dot(ac, ac);
    let cross = dot(ab, ac);
    let det = aa * bb - cross * cross;
    if det <= 0. {
        return Err(unsupported("dissolve affine chart is degenerate"));
    }
    let mut samples = BTreeMap::new();
    for &id in faces {
        let v = values(id)
            .ok_or_else(|| unsupported("dissolve requires all-or-none optional corner channels"))?;
        for (&vertex, &actual) in source.faces[&id].vertices.iter().zip(&v) {
            if samples
                .insert(vertex, actual)
                .is_some_and(|old| old != actual)
            {
                return Err(unsupported(
                    "dissolve cannot merge discontinuous corner charts",
                ));
            }
            let q = sub(source.vertices[&vertex], a);
            let u = (dot(q, ab) * bb - dot(q, ac) * cross) / det;
            let w = (dot(q, ac) * aa - dot(q, ab) * cross) / det;
            let expected = std::array::from_fn(|k| {
                f64::from(first_values[triangle[0]][k]) * (1. - u - w)
                    + f64::from(first_values[triangle[1]][k]) * u
                    + f64::from(first_values[triangle[2]][k]) * w
            });
            if !agrees(actual, expected) {
                return Err(unsupported(
                    "dissolve requires a common affine UV/color field across the merged region",
                ));
            }
        }
    }
    Ok(Some(samples))
}

fn boundary_edges(mesh: &PolyMesh, faces: &[FaceId]) -> Result<Vec<EdgeId>, ModelError> {
    let mut pairs = BTreeSet::new();
    for id in faces {
        let f = &mesh.faces[id];
        for (i, j) in f.boundary_corner_pairs()? {
            pairs.insert(key([f.vertices[i], f.vertices[j]]));
        }
    }
    Ok(mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| pairs.contains(&key(e.vertices)).then_some(id))
        .collect())
}

fn merge(source: &PolyMesh, groups: Vec<Vec<FaceId>>) -> Result<OperationPlan, ModelError> {
    let mut mesh = source.clone();
    let mut created = vec![];
    let mut provenance = BTreeMap::new();
    for ids in groups {
        let r = region::region(source, &ids, false)?;
        let uv = affine_samples(source, &r.faces, |id| {
            Some(source.faces[&id].corner_uvs.clone())
        })?
        .unwrap();
        let uv1 = affine_samples(source, &r.faces, |id| {
            source.game_attributes.uv1.get(&id).cloned()
        })?;
        let colors = affine_samples(source, &r.faces, |id| {
            source.game_attributes.colors.get(&id).cloned()
        })?;
        let mut f = source.faces[r.faces.first().unwrap()].clone();
        f.vertices = r.rings.iter().flatten().copied().collect();
        f.corner_uvs = f.vertices.iter().map(|v| uv[v]).collect();
        f.hole_starts = r
            .rings
            .iter()
            .scan(0usize, |n, ring| {
                let old = *n;
                *n += ring.len();
                Some(old as u32)
            })
            .skip(1)
            .collect();
        f.hole_names = r.hole_names;
        f.quad_diagonal = None;
        let id = FaceId(alloc(&mut mesh)?);
        if let Some(samples) = uv1 {
            mesh.game_attributes
                .uv1
                .insert(id, f.vertices.iter().map(|v| samples[v]).collect());
        }
        if let Some(samples) = colors {
            mesh.game_attributes
                .colors
                .insert(id, f.vertices.iter().map(|v| samples[v]).collect());
        }
        for parent in &r.faces {
            mesh.faces.remove(parent);
            mesh.game_attributes.uv1.remove(parent);
            mesh.game_attributes.colors.remove(parent);
        }
        mesh.faces.insert(id, f);
        provenance.insert(id, r.faces.iter().copied().collect());
        created.push(id);
    }
    prune(&mut mesh);
    rebuild_edges(&mut mesh)?;
    let boundary = boundary_edges(&mesh, &created)?;
    let mut p = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), created)]),
        provenance,
    )?;
    p.edge_roles.insert("boundary".into(), boundary);
    Ok(p)
}
pub(crate) fn build_faces(
    source: &PolyMesh,
    faces: &[FaceId],
) -> Result<OperationPlan, ModelError> {
    unique(faces, 256)?;
    preflight(source)?;
    if faces.len() < 2 {
        return Err(invalid("dissolve_faces needs at least two faces"));
    }
    merge(source, vec![faces.to_vec()])
}
pub(crate) fn build_edges(
    source: &PolyMesh,
    edges: &[EdgeId],
) -> Result<OperationPlan, ModelError> {
    unique(edges, 256)?;
    preflight(source)?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            incidence
                .entry(key([f.vertices[i], f.vertices[j]]))
                .or_default()
                .push(id);
        }
    }
    let mut groups: Vec<BTreeSet<FaceId>> = vec![];
    for id in edges {
        let e = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing dissolve edge"))?;
        if e.seam || e.crease > 0. {
            return Err(unsupported(
                "dissolve cannot remove a protected seam/creased edge",
            ));
        }
        let pair = &incidence[&key(e.vertices)];
        if pair.len() != 2 {
            return Err(unsupported("dissolve_edges_region requires interior edges"));
        }
        let mut group = pair.iter().copied().collect::<BTreeSet<_>>();
        let mut i = 0;
        while i < groups.len() {
            if !groups[i].is_disjoint(&group) {
                group.extend(groups.remove(i));
            } else {
                i += 1;
            }
        }
        groups.push(group);
    }
    groups.sort_by_key(|g| *g.first().unwrap());
    merge(
        source,
        groups
            .into_iter()
            .map(|g| g.into_iter().collect())
            .collect(),
    )
}
