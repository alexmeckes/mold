//! Ordered shoulder strips with an explicitly located interior 3/5 transition.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<S = f64> {
    pub first_anchor: [S; 3],
    pub second_anchor: [S; 3],
    pub anchor_tolerance: S,
    /// Strictly increasing fractions between the retained first and second rails.
    pub spacing: Vec<S>,
    /// Interval between rows. Both poles must be on generated interior rows.
    pub transition_row: usize,
    /// Two-edge sectors in anchored coarse-rail order, without wraparound.
    pub transition_starts: Vec<usize>,
    /// Optional fine-pole displacement toward the next row away from the coarse rail.
    /// Fraction of that row interval, in (0,0.5]; omitted retains the authored row.
    #[serde(default)]
    pub pole_bias: Option<S>,
    /// Immutable represented source surface for curved shoulder placement.
    #[serde(default)]
    pub reference: Option<character_topology::ReferenceSurface>,
}

/// Expand coarse stations into fine stations while preserving authored sectors.
fn correspondence(n: usize, m: usize, starts: &[usize]) -> Result<Vec<(usize, f64)>, ModelError> {
    let set = starts.iter().copied().collect::<BTreeSet<_>>();
    if !(4..=64).contains(&n)
        || !(4..=64).contains(&m)
        || m < n
        || m > 2 * n
        || !(m - n).is_multiple_of(2)
        || set.len() != starts.len()
        || set.len() != (m - n) / 2
        || set.iter().any(|&i| i >= n - 1 || set.contains(&(i + 1)))
    {
        return Err(invalid(
            "controlled shoulder requires same-parity 4..64 rails, ratio <=2, and exactly (fine-coarse)/2 disjoint authored two-edge sectors",
        ));
    }
    let mut result = vec![];
    let mut i = 0;
    while i < n {
        if set.contains(&i) {
            result.extend([(i, 0.), (i, 0.5), (i + 1, 0.), (i + 1, 0.5)]);
            i += 2;
        } else {
            result.push((i, 0.));
            i += 1;
        }
    }
    Ok(result)
}

fn interval(
    coarse: &[VertexId],
    fine: &[VertexId],
    starts: &[usize],
    reverse: bool,
) -> (Vec<[VertexId; 4]>, Vec<VertexId>, Vec<VertexId>) {
    let set = starts.iter().copied().collect::<BTreeSet<_>>();
    let mut quads = vec![];
    let mut five = vec![];
    let mut three = vec![];
    let (mut i, mut j) = (0usize, 0usize);
    while i < coarse.len() {
        let c = |k| coarse[(i + k) % coarse.len()];
        let f = |k| fine[(j + k) % fine.len()];
        if set.contains(&i) {
            quads.extend([
                [c(0), c(1), f(1), f(0)],
                [c(1), f(3), f(2), f(1)],
                [c(1), c(2), f(4), f(3)],
            ]);
            five.push(c(1));
            three.push(f(2));
            i += 2;
            j += 4;
        } else {
            quads.push([c(0), c(1), f(1), f(0)]);
            i += 1;
            j += 1;
        }
    }
    if reverse {
        for face in &mut quads {
            face.reverse();
        }
    }
    (quads, three, five)
}

type DirectedBoundary = BTreeMap<[VertexId; 2], (FaceId, VertexId, VertexId)>;
type Replacement = (BTreeSet<FaceId>, BTreeSet<VertexId>, DirectedBoundary);

fn replacement(
    source: &PolyMesh,
    faces: &[FaceId],
    first: &[EdgeId],
    second: &[EdgeId],
) -> Result<Replacement, ModelError> {
    if faces.len() > 256 {
        return Err(unsupported(
            "controlled shoulder replacement requires at most 256 faces",
        ));
    }
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid(
            "controlled shoulder replacement faces must be distinct",
        ));
    }
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    let mut vertices = BTreeSet::new();
    for id in &selected {
        let f = &source.faces[id];
        if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
            return Err(unsupported(
                "controlled shoulder replacement requires source quads without holes",
            ));
        }
        vertices.extend(f.vertices.iter().copied());
        for (i, j) in f.boundary_corner_pairs()? {
            let (a, b) = (f.vertices[i], f.vertices[j]);
            incidence.entry(key([a, b])).or_default().push((*id, a, b));
        }
    }
    let mut boundary = BTreeMap::new();
    let mut adjacency = BTreeMap::<FaceId, BTreeSet<FaceId>>::new();
    for (&pair, owners) in &incidence {
        match *owners.as_slice() {
            [(id, a, b)] => {
                boundary.insert(pair, (id, b, a));
            }
            [(i, a, b), (j, c, d)] if a == d && b == c => {
                adjacency.entry(i).or_default().insert(j);
                adjacency.entry(j).or_default().insert(i);
            }
            _ => {
                return Err(unsupported(
                    "controlled shoulder replacement requires oriented manifold faces",
                ));
            }
        }
    }
    let expected = first
        .iter()
        .chain(second)
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("controlled shoulder requires live rail edges"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    if expected.len() != first.len() + second.len()
        || expected != boundary.keys().copied().collect()
        || vertices.len() + selected.len() != incidence.len()
    {
        return Err(unsupported(
            "controlled shoulder replacement must be an annulus bounded by exactly the two selected rails",
        ));
    }
    let mut reached = BTreeSet::new();
    let mut pending = vec![*selected.first().unwrap()];
    while let Some(id) = pending.pop() {
        if reached.insert(id) {
            pending.extend(adjacency.get(&id).into_iter().flatten());
        }
    }
    if reached != selected {
        return Err(unsupported(
            "controlled shoulder replacement annulus must be edge connected",
        ));
    }
    let boundary_vertices = boundary.keys().flatten().copied().collect::<BTreeSet<_>>();
    let retiring = vertices
        .difference(&boundary_vertices)
        .copied()
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| retiring.contains(v)))
    {
        return Err(unsupported(
            "controlled shoulder replacement cannot retire vertices attached to exterior faces",
        ));
    }
    if source.edges.values().any(|e| {
        incidence
            .get(&key(e.vertices))
            .is_some_and(|owners| owners.len() == 2)
            && (e.seam || e.crease != 0.)
    }) {
        return Err(unsupported(
            "controlled shoulder replacement cannot retire marked interior edges",
        ));
    }
    Ok((selected, retiring, boundary))
}

fn retained_boundary(
    source: &PolyMesh,
    edges: &[EdgeId],
    seed: VertexId,
    directed: &DirectedBoundary,
) -> Result<quad_transition_bridge::Boundary, ModelError> {
    let mut next = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut policies = BTreeMap::new();
    for id in edges {
        let e = &source.edges[id];
        let pair = key(e.vertices);
        let &(owner, a, b) = &directed[&pair];
        if next.insert(a, b).is_some() || policies.insert(pair, (e.seam, e.crease)).is_some() {
            return Err(invalid(
                "controlled shoulder replacement rails must be simple oriented loops",
            ));
        }
        owners.insert(pair, owner);
    }
    let mut vertices = vec![];
    let mut cursor = seed;
    for _ in 0..edges.len() {
        vertices.push(cursor);
        cursor = next.remove(&cursor).ok_or_else(|| {
            invalid("controlled shoulder replacement requires one closed loop per rail")
        })?;
    }
    if cursor != seed
        || !next.is_empty()
        || vertices.iter().copied().collect::<BTreeSet<_>>().len() != vertices.len()
    {
        return Err(invalid(
            "controlled shoulder replacement rail is not one simple loop",
        ));
    }
    Ok(quad_transition_bridge::Boundary {
        vertices,
        owners,
        policies,
    })
}

fn transfer_replacement_fields(
    source: &PolyMesh,
    selected: &BTreeSet<FaceId>,
    mesh: &mut PolyMesh,
    generated: &[FaceId],
    inserted: &[VertexId],
) -> Result<(), ModelError> {
    let first = *selected.first().unwrap();
    let has_uv1 = source.game_attributes.uv1.contains_key(&first);
    let has_colors = source.game_attributes.colors.contains_key(&first);
    let mut uv = BTreeMap::new();
    let mut uv1 = BTreeMap::new();
    let mut colors = BTreeMap::new();
    for id in selected {
        let f = &source.faces[id];
        for (i, &v) in f.vertices.iter().enumerate() {
            if uv
                .insert(v, f.corner_uvs[i])
                .is_some_and(|old| old != f.corner_uvs[i])
                || (has_uv1
                    && uv1
                        .insert(v, source.game_attributes.uv1[id][i])
                        .is_some_and(|old| old != source.game_attributes.uv1[id][i]))
                || (has_colors
                    && colors
                        .insert(v, source.game_attributes.colors[id][i])
                        .is_some_and(|old| old != source.game_attributes.colors[id][i]))
            {
                return Err(unsupported(
                    "controlled shoulder replacement cannot cross source corner-field discontinuities",
                ));
            }
        }
    }
    let target = character_topology::filtered_reference(&character_topology::ReferenceSurface {
        mesh: source.clone(),
        faces: selected.iter().copied().collect(),
        max_distance: 1e6,
    })?;
    let points = inserted
        .iter()
        .map(|v| mesh.vertices[v])
        .collect::<Vec<_>>();
    let samples = conform::inspect_projection(
        &target,
        &points,
        &conform::Projection::Nearest,
        1e6,
        conform::NormalPolicy::HitTriangle,
        conform::AmbiguityPolicy::Canonical,
    )?;
    let triangles = triangulate(&target)?;
    for (&v, sample) in inserted.iter().zip(&samples.samples) {
        let sample = sample.as_ref().ok_or_else(|| {
            unsupported("controlled shoulder replacement fields exceed source projection bound")
        })?;
        let vertices =
            triangles.mesh.triangles[sample.triangle].map(|j| triangles.vertex_ids[j as usize]);
        let weights = sample
            .barycentric
            .into_iter()
            .enumerate()
            .collect::<Vec<_>>();
        uv.insert(
            v,
            boundary_resample::interpolate(&vertices.map(|v| uv[&v]), &weights)?,
        );
        if has_uv1 {
            uv1.insert(
                v,
                boundary_resample::interpolate(&vertices.map(|v| uv1[&v]), &weights)?,
            );
        }
        if has_colors {
            colors.insert(
                v,
                boundary_resample::interpolate(&vertices.map(|v| colors[&v]), &weights)?,
            );
        }
    }
    for id in generated {
        let f = mesh.faces.get_mut(id).unwrap();
        f.corner_uvs = f.vertices.iter().map(|v| uv[v]).collect();
        if has_uv1 {
            mesh.game_attributes
                .uv1
                .insert(*id, f.vertices.iter().map(|v| uv1[v]).collect());
        }
        if has_colors {
            mesh.game_attributes
                .colors
                .insert(*id, f.vertices.iter().map(|v| colors[v]).collect());
        }
    }
    Ok(())
}

pub fn build(
    source: &PolyMesh,
    first: &[EdgeId],
    second: &[EdgeId],
    replace_faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if replace_faces.len() > 256 {
        return Err(unsupported(
            "controlled shoulder replacement requires at most 256 faces",
        ));
    }
    let n = first.len().min(second.len());
    let m = first.len().max(second.len());
    let mapping = correspondence(n, m, &params.transition_starts)?;
    let bias = params.pole_bias.unwrap_or(0.);
    if params
        .pole_bias
        .is_some_and(|v| !v.is_finite() || v <= 0. || v > 0.5)
        || (n == m && params.pole_bias.is_some())
    {
        return Err(invalid(
            "controlled shoulder pole bias requires unequal rail counts and a fraction in (0,0.5]",
        ));
    }
    let fine_poles = params
        .transition_starts
        .iter()
        .map(|&i| {
            mapping
                .iter()
                .position(|&(k, u)| k == i && u == 0.)
                .unwrap()
                + 2
        })
        .collect::<BTreeSet<_>>();
    if params.spacing.is_empty()
        || params.spacing.len() > 8
        || params
            .spacing
            .iter()
            .any(|t| !t.is_finite() || *t <= 0. || *t >= 1.)
        || params.spacing.windows(2).any(|w| w[0] >= w[1])
        || (n != m && (params.transition_row == 0 || params.transition_row >= params.spacing.len()))
        || (n == m && params.transition_row != 0)
        || !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || params
            .first_anchor
            .iter()
            .chain(&params.second_anchor)
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "controlled shoulder requires 1..8 increasing spacing fractions, finite anchors/tolerance, and an interior transition interval (zero for equal counts)",
        ));
    }
    if source.faces.len() + m * (params.spacing.len() + 1) > 16384
        || source.vertices.len() + m * params.spacing.len() > 65536
        || source.edges.len() > 32768
    {
        return Err(unsupported("controlled shoulder exceeds topology budgets"));
    }
    boundary_extrude::source_budget(source)?;
    let anchor = |edges: &[EdgeId], point: [f64; 3]| -> Result<VertexId, ModelError> {
        let mut ranked = edges
            .iter()
            .map(|id| {
                source
                    .edges
                    .get(id)
                    .ok_or_else(|| invalid("controlled shoulder requires live edges"))
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .flat_map(|e| e.vertices)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|v| {
                let d = std::array::from_fn(|k| f64::from(source.vertices[&v][k]) - point[k]);
                (dot(d, d), v)
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        if ranked.is_empty()
            || !ranked[0].0.is_finite()
            || ranked[0].0 > params.anchor_tolerance.powi(2)
            || (ranked.len() > 1
                && (ranked[1].0 - ranked[0].0).abs() <= ranked[1].0.max(f64::MIN_POSITIVE) * 1e-12)
        {
            return Err(invalid(
                "controlled shoulder anchor must uniquely match an existing rail vertex",
            ));
        }
        Ok(ranked[0].1)
    };
    let (replacement_faces, retiring, directed) = if replace_faces.is_empty() {
        (BTreeSet::new(), BTreeSet::new(), BTreeMap::new())
    } else {
        replacement(source, replace_faces, first, second)?
    };
    let read_boundary = |edges: &[EdgeId], point| {
        let seed = anchor(edges, point)?;
        if replace_faces.is_empty() {
            quad_transition_bridge::boundary(source, edges, seed)
        } else {
            retained_boundary(source, edges, seed, &directed)
        }
    };
    let a = read_boundary(first, params.first_anchor)?;
    let mut b = read_boundary(second, params.second_anchor)?;
    b.vertices[1..].reverse();
    if a.vertices.iter().any(|v| b.vertices.contains(v)) {
        return Err(invalid("controlled shoulder requires disjoint rails"));
    }
    let coarse_first = first.len() <= second.len();
    let (coarse, fine) = if coarse_first {
        (&a.vertices, &b.vertices)
    } else {
        (&b.vertices, &a.vertices)
    };
    let mut parents = a
        .owners
        .values()
        .chain(b.owners.values())
        .copied()
        .collect::<BTreeSet<_>>();
    parents.extend(replacement_faces.iter().copied());
    let mut fields = quad_transition_bridge::fields(source, &parents)?;
    let mut mesh = source.clone();
    for id in &replacement_faces {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    for id in &retiring {
        mesh.vertices.remove(id);
    }
    let mut precise = BTreeMap::new();
    let rail_scale = [&a.vertices, &b.vertices]
        .into_iter()
        .flat_map(|row| {
            (0..row.len()).map(move |i| {
                let d = sub(
                    source.vertices[&row[i]],
                    source.vertices[&row[(i + 1) % row.len()]],
                );
                dot(d, d).sqrt()
            })
        })
        .fold(f64::INFINITY, f64::min);
    let mut fractions = vec![0.];
    fractions.extend(&params.spacing);
    fractions.push(1.);
    let min_spacing = fractions
        .windows(2)
        .map(|w| w[1] - w[0])
        .fold(f64::INFINITY, f64::min);
    let mut rows = vec![a.vertices.clone()];
    let mut inserted = vec![];
    for (r, &t) in params.spacing.iter().enumerate() {
        let fine_row = n == m
            || if coarse_first {
                r >= params.transition_row
            } else {
                r < params.transition_row
            };
        let count = if fine_row { m } else { n };
        let mut row = vec![];
        for k in 0..count {
            let j = if fine_row {
                k
            } else {
                mapping
                    .iter()
                    .position(|&(i, u)| i == k && u == 0.)
                    .unwrap()
            };
            let (i, u) = mapping[j];
            let p = source.vertices[&coarse[i]].map(f64::from);
            let q = source.vertices[&coarse[(i + 1) % n]].map(f64::from);
            let f = source.vertices[&fine[j]].map(f64::from);
            let mut sample_t = t;
            if fine_row
                && fine_poles.contains(&j)
                && ((coarse_first && r == params.transition_row)
                    || (!coarse_first && r + 1 == params.transition_row))
            {
                let neighbor = if coarse_first {
                    fractions[r + 2]
                } else {
                    fractions[r]
                };
                sample_t += bias * (neighbor - t);
            }
            let weight = if coarse_first {
                sample_t
            } else {
                1. - sample_t
            };
            let mut target = std::array::from_fn(|axis| {
                let c = p[axis] + (q[axis] - p[axis]) * u;
                c + (f[axis] - c) * weight
            });
            if let Some(reference) = &params.reference {
                let chord =
                    std::array::from_fn(|axis| f[axis] - (p[axis] + (q[axis] - p[axis]) * u));
                let local_scale =
                    rail_scale.min(dot(chord, chord).sqrt() * min_spacing * (1. - bias));
                target = character_topology::project(
                    reference,
                    &[boundary_extrude::represented(target, local_scale)?],
                )?[0]
                    .map(f64::from);
            }
            let id = add_vertex(&mut mesh, boundary_extrude::represented(target, 1e30)?)?;
            precise.insert(id, target);
            row.push(id);
            inserted.push(id);
            if !fields.colors.is_empty() {
                let colors = [
                    fields.colors[&coarse[i]],
                    fields.colors[&coarse[(i + 1) % n]],
                    fields.colors[&fine[j]],
                ];
                fields.colors.insert(
                    id,
                    boundary_resample::interpolate(
                        &colors,
                        &[
                            (0, (1. - u) * (1. - weight)),
                            (1, u * (1. - weight)),
                            (2, weight),
                        ],
                    )?,
                );
            }
        }
        rows.push(row);
    }
    rows.push(b.vertices.clone());
    let mut quads = vec![];
    let mut poles3 = vec![];
    let mut poles5 = vec![];
    for pair in rows.windows(2) {
        if pair[0].len() == pair[1].len() {
            quads.extend(quad_transition_bridge::template(&pair[0], &pair[1])?);
        } else {
            let (c, f, reverse) = if coarse_first {
                (&pair[0], &pair[1], true)
            } else {
                (&pair[1], &pair[0], false)
            };
            let (faces, three, five) = interval(c, f, &params.transition_starts, reverse);
            quads.extend(faces);
            poles3.extend(three);
            poles5.extend(five);
        }
    }
    let faces = quad_transition_bridge::append(&mut mesh, quads, &fields)?;
    if !replacement_faces.is_empty() {
        transfer_replacement_fields(source, &replacement_faces, &mut mesh, &faces, &inserted)?;
    }
    quad_transition_bridge::audit(&mesh, &precise, &faces)?;
    if replacement_faces.is_empty() {
        quad_transition_bridge::generated_seams(source, &mut mesh)?;
    } else {
        rebuild_edges(&mut mesh)?;
    }
    for id in first.iter().chain(second) {
        if mesh.edges.get(id) != source.edges.get(id) {
            return Err(unsupported(
                "controlled shoulder failed to retain boundary edge identity and masks",
            ));
        }
    }
    for (poles, expected) in [(&poles3, 3), (&poles5, 5)] {
        for v in poles {
            let adjacent = mesh
                .edges
                .values()
                .filter(|e| e.vertices.contains(v))
                .count();
            if adjacent != expected {
                return Err(unsupported(
                    "controlled shoulder transition does not realize its authored interior 3/5 valences",
                ));
            }
        }
    }
    let provenance = faces
        .iter()
        .map(|&id| (id, parents.iter().copied().collect()))
        .collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), faces.clone()), ("shoulders".into(), faces)]),
        provenance,
    )?;
    plan.vertex_roles.insert("first".into(), a.vertices);
    plan.vertex_roles.insert("second".into(), b.vertices);
    plan.vertex_roles.insert("inserted".into(), inserted);
    plan.vertex_roles.insert("poles_3".into(), poles3);
    plan.vertex_roles.insert("poles_5".into(), poles5);
    for (i, row) in rows.into_iter().enumerate() {
        plan.vertex_roles.insert(format!("row_{i}"), row);
    }
    boundary_extrude::install_edge_role(&mut plan, "first", &a.policies.keys().copied().collect());
    boundary_extrude::install_edge_role(&mut plan, "second", &b.policies.keys().copied().collect());
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authored_sectors_have_exact_counts_and_internal_poles() {
        let c = (1..=8).map(VertexId).collect::<Vec<_>>();
        let f = (101..=112).map(VertexId).collect::<Vec<_>>();
        assert_eq!(correspondence(8, 12, &[1, 5]).unwrap().len(), 12);
        let (q, three, five) = interval(&c, &f, &[1, 5], false);
        assert_eq!(q.len(), 10);
        assert_eq!(three, vec![VertexId(104), VertexId(110)]);
        assert_eq!(five, vec![VertexId(3), VertexId(7)]);
        assert!(correspondence(8, 12, &[1, 2]).is_err());
        assert!(correspondence(8, 12, &[1]).is_err());
    }
    fn shoulder_fixture() -> (PolyMesh, Vec<EdgeId>, Vec<EdgeId>) {
        let (n, m) = (8usize, 12usize);
        let mut text = String::new();
        for (count, radius) in [(n, 1.), (m, 2.), (m, 3.)] {
            for i in 0..count {
                let angle = i as f64 * std::f64::consts::TAU / count as f64;
                text.push_str(&format!(
                    "v {} {} 0\n",
                    radius * angle.cos(),
                    radius * angle.sin()
                ));
            }
        }
        text.push_str("f 1 2 3 4 5 6 7 8\n");
        for i in 0..m {
            text.push_str(&format!(
                "f {} {} {} {}\n",
                n + i + 1,
                n + m + i + 1,
                n + m + (i + 1) % m + 1,
                n + (i + 1) % m + 1
            ));
        }
        let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        for (&id, f) in &mut mesh.faces {
            f.material = 7;
            mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
            mesh.game_attributes.colors.insert(
                id,
                f.vertices
                    .iter()
                    .map(|v| {
                        let p = mesh.vertices[v];
                        [(p[0] + 4.) / 8., (p[1] + 4.) / 8., 0.25, 1.]
                    })
                    .collect(),
            );
        }
        let ring = |radius: f32| {
            mesh.edges
                .iter()
                .filter(|(_, e)| {
                    e.vertices.iter().all(|v| {
                        let p = mesh.vertices[v];
                        ((p[0] * p[0] + p[1] * p[1]).sqrt() - radius).abs() < 1e-5
                    })
                })
                .map(|(&id, _)| id)
                .collect::<Vec<_>>()
        };
        let (a, b) = (ring(1.), ring(2.));
        (mesh, a, b)
    }
    #[test]
    fn full_strip_has_real_poles_exact_boundaries_and_attributes() {
        let (source, a, b) = shoulder_fixture();
        let params = Params {
            first_anchor: [1., 0., 0.],
            second_anchor: [2., 0., 0.],
            anchor_tolerance: 0.001,
            spacing: vec![0.35, 0.7],
            transition_row: 1,
            transition_starts: vec![1, 5],
            pole_bias: None,
            reference: None,
        };
        let plan = build(&source, &a, &b, &[], &params).unwrap();
        assert_eq!(plan.output_roles["shoulders"].len(), 30);
        for v in plan.vertex_roles["first"]
            .iter()
            .chain(&plan.vertex_roles["second"])
        {
            assert_eq!(source.vertices[v], plan.topology.vertices[v]);
        }
        for role in ["poles_3", "poles_5"] {
            assert_eq!(plan.vertex_roles[role].len(), 2);
        }
        for id in &plan.output_roles["shoulders"] {
            assert_eq!(plan.topology.faces[id].material, 7);
            assert!(plan.topology.game_attributes.uv1.contains_key(id));
            assert!(plan.topology.game_attributes.colors.contains_key(id));
        }
        let mut moved = params.clone();
        moved.spacing = vec![0.25, 0.75];
        let changed = build(&source, &a, &b, &[], &moved).unwrap();
        assert_ne!(plan.topology.vertices, changed.topology.vertices);
    }
    #[test]
    fn annulus_replacement_retains_an_ownerless_sheet_rim_and_rejects_protected_edges() {
        let (source, a, b) = shoulder_fixture();
        let params = Params {
            first_anchor: [1., 0., 0.],
            second_anchor: [2., 0., 0.],
            anchor_tolerance: 0.001,
            spacing: vec![0.35, 0.7],
            transition_row: 1,
            transition_starts: vec![1, 5],
            pole_bias: None,
            reference: None,
        };
        let initial = build(&source, &a, &b, &[], &params).unwrap();
        let selected = initial.output_roles["shoulders"].clone();
        let mut annulus = initial.topology;
        // Remove the first disk so its retained rail is the actual sheet rim.
        let cap = *source
            .faces
            .iter()
            .find(|(_, f)| f.vertices.len() == 8)
            .unwrap()
            .0;
        annulus.faces.remove(&cap);
        annulus.game_attributes.uv1.remove(&cap);
        annulus.game_attributes.colors.remove(&cap);
        for edge in annulus.edges.values_mut() {
            edge.seam = false;
            edge.crease = 0.;
        }
        rebuild_edges(&mut annulus).unwrap();
        for (&id, f) in &mut annulus.faces {
            f.corner_uvs = f
                .vertices
                .iter()
                .map(|v| {
                    let p = annulus.vertices[v];
                    [p[0] / 6., p[1] / 6.]
                })
                .collect();
            annulus.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        }
        let plan = build(&annulus, &a, &b, &selected, &params).unwrap();
        assert_eq!(plan.output_roles["shoulders"].len(), selected.len());
        for v in initial.vertex_roles["first"]
            .iter()
            .chain(&initial.vertex_roles["second"])
        {
            assert_eq!(annulus.vertices[v], plan.topology.vertices[v]);
        }
        for (&id, f) in &annulus.faces {
            if !selected.contains(&id) {
                assert_eq!(plan.topology.faces[&id], *f);
            }
        }
        let old_pairs = annulus
            .edges
            .values()
            .map(|e| key(e.vertices))
            .collect::<BTreeSet<_>>();
        for e in plan.topology.edges.values() {
            if !old_pairs.contains(&key(e.vertices)) {
                assert!(!e.seam);
                assert_eq!(e.crease, 0.);
            }
        }
        for id in a.iter().chain(&b) {
            assert_eq!(plan.topology.edges[id], annulus.edges[id]);
        }
        let retained = initial.vertex_roles["first"]
            .iter()
            .chain(&initial.vertex_roles["second"])
            .copied()
            .collect::<BTreeSet<_>>();
        for id in &plan.output_roles["shoulders"] {
            let f = &plan.topology.faces[id];
            for (i, v) in f.vertices.iter().enumerate() {
                if retained.contains(v) {
                    let p = annulus.vertices[v];
                    let expected = [p[0] / 6., p[1] / 6.];
                    assert_eq!(f.corner_uvs[i], expected);
                    assert_eq!(plan.topology.game_attributes.uv1[id][i], expected);
                }
            }
        }
        let internal = annulus
            .edges
            .iter()
            .find(|(_, e)| {
                selected
                    .iter()
                    .filter(|id| {
                        annulus.faces[id].vertices.contains(&e.vertices[0])
                            && annulus.faces[id].vertices.contains(&e.vertices[1])
                    })
                    .count()
                    == 2
            })
            .map(|(&id, _)| id)
            .unwrap();
        annulus.edges.get_mut(&internal).unwrap().crease = 0.5;
        let before = annulus.clone();
        assert!(build(&annulus, &a, &b, &selected, &params).is_err());
        assert_eq!(before, annulus);
    }
    #[test]
    fn authored_bias_resolves_straight_transition_sectors() {
        let (mut source, a, b) = shoulder_fixture();
        for point in source.vertices.values_mut() {
            let radius = (point[0] * point[0] + point[1] * point[1]).sqrt().round();
            let count = if radius == 1. { 8. } else { 12. };
            let angle = f64::from(point[1])
                .atan2(f64::from(point[0]))
                .rem_euclid(std::f64::consts::TAU);
            let station = (angle / std::f64::consts::TAU * count).round() % count;
            let t = station / count * 4.;
            let side = t.floor() as usize;
            let u = t - t.floor();
            let r = f64::from(radius);
            *point = match side {
                0 => [r as f32, (-r + 2. * r * u) as f32, 0.],
                1 => [(r - 2. * r * u) as f32, r as f32, 0.],
                2 => [-r as f32, (r - 2. * r * u) as f32, 0.],
                _ => [(-r + 2. * r * u) as f32, -r as f32, 0.],
            };
        }
        let mut params = Params {
            first_anchor: [1., -1., 0.],
            second_anchor: [2., -2., 0.],
            anchor_tolerance: 0.001,
            spacing: vec![0.35, 0.7],
            transition_row: 1,
            transition_starts: vec![0, 4],
            pole_bias: None,
            reference: None,
        };
        assert!(build(&source, &a, &b, &[], &params).is_err());
        params.pole_bias = Some(0.25);
        let plan = build(&source, &a, &b, &[], &params).unwrap();
        assert_eq!(plan.output_roles["shoulders"].len(), 30);
        assert_eq!(plan.vertex_roles["poles_3"].len(), 2);
        assert_eq!(plan.vertex_roles["poles_5"].len(), 2);
    }
}
