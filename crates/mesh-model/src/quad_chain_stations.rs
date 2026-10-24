//! Conforming transverse station insertion by bounded opposite-edge propagation.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// Strictly increasing physical distances in deterministic chain order.
    pub distances: Vec<f64>,
}

type Pair = [VertexId; 2];

pub fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if source.edges.len() > 32768 {
        return Err(unsupported("station source exceeds 32768 edges"));
    }
    boundary_extrude::source_budget(source)?;
    let (chain, closed) = quad_chain_bevel::ordered(source, edges)?;
    if params.distances.is_empty()
        || params.distances.len() > 64
        || params.distances.iter().any(|d| !d.is_finite() || *d <= 0.)
        || params.distances.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(invalid(
            "station insertion needs 1..64 increasing positive finite distances",
        ));
    }
    let mut incidence = BTreeMap::<Pair, Vec<(FaceId, usize)>>::new();
    for (&id, face) in &source.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            incidence
                .entry(key([face.vertices[i], face.vertices[j]]))
                .or_default()
                .push((id, i));
        }
    }
    let selected = edges
        .iter()
        .map(|e| key(source.edges[e].vertices))
        .collect::<BTreeSet<_>>();
    if selected.iter().any(|p| incidence[p].len() != 2) {
        return Err(unsupported(
            "station insertion requires a two-sided interior chain",
        ));
    }
    let mut cumulative = vec![0.];
    for i in 0..edges.len() {
        let d = sub(
            source.vertices[&chain[(i + 1) % chain.len()]],
            source.vertices[&chain[i]],
        );
        cumulative.push(cumulative.last().unwrap() + dot(d, d).sqrt());
    }
    let total = *cumulative.last().unwrap();
    let mut cuts = BTreeMap::<Pair, BTreeMap<usize, f64>>::new();
    let mut face_axes = BTreeMap::<FaceId, usize>::new();
    let mut roots = vec![];
    for (station, &distance) in params.distances.iter().enumerate() {
        if distance >= total
            || cumulative
                .iter()
                .any(|d| (distance - d).abs() <= total * 1e-12)
        {
            return Err(unsupported(
                "stations must lie strictly inside source chain edges, away from existing vertices",
            ));
        }
        let segment = cumulative
            .windows(2)
            .position(|w| distance > w[0] && distance < w[1])
            .unwrap();
        let a = chain[segment];
        let b = chain[(segment + 1) % chain.len()];
        let pair = key([a, b]);
        let t = (distance - cumulative[segment]) / (cumulative[segment + 1] - cumulative[segment]);
        let t = if pair[0] == a { t } else { 1. - t };
        roots.push(pair);
        let mut pending = vec![(pair, t)];
        while let Some((pair, t)) = pending.pop() {
            if let Some(old) = cuts.get(&pair).and_then(|m| m.get(&station)) {
                if (old - t).abs() > 1e-12 {
                    return Err(unsupported("inconsistent closed station propagation"));
                }
                continue;
            }
            if cuts.len() >= 2048 {
                return Err(unsupported("station propagation exceeds 2048 source edges"));
            }
            cuts.entry(pair).or_default().insert(station, t);
            for &(id, i) in &incidence[&pair] {
                let f = &source.faces[&id];
                if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                    return Err(unsupported(
                        "station propagation requires regular planar quads to a boundary",
                    ));
                }
                if face_axes
                    .insert(id, i % 2)
                    .is_some_and(|axis| axis != i % 2)
                {
                    return Err(unsupported("crossing station propagation is unsupported"));
                }
                let normal = quad_chain_bevel::source_normal(source, id)?;
                let origin = source.vertices[&f.vertices[0]];
                let scale = (0..4)
                    .map(|j| {
                        let d = sub(source.vertices[&f.vertices[j]], origin);
                        dot(d, d).sqrt()
                    })
                    .fold(0., f64::max);
                if f.vertices
                    .iter()
                    .any(|v| dot(sub(source.vertices[v], origin), normal).abs() > scale * 1e-10)
                {
                    return Err(unsupported(
                        "station insertion rejects warped quads to preserve the represented source surface",
                    ));
                }
                for j in 0..4 {
                    let a = sub(
                        source.vertices[&f.vertices[(j + 1) % 4]],
                        source.vertices[&f.vertices[j]],
                    );
                    let b = sub(
                        source.vertices[&f.vertices[(j + 2) % 4]],
                        source.vertices[&f.vertices[(j + 1) % 4]],
                    );
                    if dot(cross(a, b), normal) <= 0. {
                        return Err(unsupported(
                            "station propagation requires convex planar source quads",
                        ));
                    }
                }
                let other = key([f.vertices[(i + 2) % 4], f.vertices[(i + 3) % 4]]);
                if selected.contains(&other) && other != roots[station] {
                    return Err(unsupported(
                        "station propagation intersects another selected chain edge",
                    ));
                }
                let directed = if f.vertices[i] == pair[0] { t } else { 1. - t };
                let ot = if f.vertices[(i + 3) % 4] == other[0] {
                    directed
                } else {
                    1. - directed
                };
                pending.push((other, ot));
            }
        }
    }
    let count = cuts.values().map(BTreeMap::len).sum::<usize>();
    if source.vertices.len() + count > 16384
        || source.faces.len() + count * 2 > 4096
        || source.edges.len() + count * 3 > 32768
    {
        return Err(unsupported(
            "station insertion exceeds generated topology budgets",
        ));
    }
    let mut mesh = source.clone();
    let mut targets = BTreeMap::new();
    let mut inserted = BTreeMap::<(Pair, usize), VertexId>::new();
    for (&pair, samples) in &cuts {
        for (&station, &t) in samples {
            let p = std::array::from_fn(|k| {
                f64::from(source.vertices[&pair[0]][k]) * (1. - t)
                    + f64::from(source.vertices[&pair[1]][k]) * t
            });
            let d = sub(source.vertices[&pair[1]], source.vertices[&pair[0]]);
            let v = add_vertex(
                &mut mesh,
                boundary_extrude::represented(p, dot(d, d).sqrt() * t.min(1. - t))?,
            )?;
            targets.insert(v, p);
            inserted.insert((pair, station), v);
        }
    }
    let mut faces = vec![];
    let mut provenance = BTreeMap::new();
    let mut sections = vec![BTreeSet::new(); params.distances.len()];
    for (&id, &axis) in &face_axes {
        let parent = &source.faces[&id];
        let ids: [VertexId; 4] = std::array::from_fn(|j| parent.vertices[(axis + j) % 4]);
        let first = key([ids[0], ids[1]]);
        let second = key([ids[3], ids[2]]);
        let mut samples = cuts[&first]
            .iter()
            .map(|(&s, &t)| (if first[0] == ids[0] { t } else { 1. - t }, s))
            .collect::<Vec<_>>();
        samples.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut rows = vec![([ids[0], ids[3]], [0., 0.])];
        for (t, s) in samples {
            let ot = cuts[&second][&s];
            let ot = if second[0] == ids[3] { ot } else { 1. - ot };
            let row = [inserted[&(first, s)], inserted[&(second, s)]];
            sections[s].insert(key(row));
            rows.push((row, [t, ot]));
        }
        rows.push(([ids[1], ids[2]], [1., 1.]));
        let weights = |side: usize, t: f64| {
            let mut w = [0.; 4];
            if side == 0 {
                w[axis] = 1. - t;
                w[(axis + 1) % 4] = t;
            } else {
                w[(axis + 3) % 4] = 1. - t;
                w[(axis + 2) % 4] = t;
            }
            w
        };
        mesh.faces.remove(&id);
        mesh.game_attributes.uv1.remove(&id);
        mesh.game_attributes.colors.remove(&id);
        for w in rows.windows(2) {
            let vertices = vec![w[0].0[0], w[1].0[0], w[1].0[1], w[0].0[1]];
            let ws = [
                weights(0, w[0].1[0]),
                weights(0, w[1].1[0]),
                weights(1, w[1].1[1]),
                weights(1, w[0].1[1]),
            ];
            let uv = sample_fields(&parent.corner_uvs, &ws)?;
            let (new, _) = quad_chain_bevel::add_checked_face(
                &mut mesh,
                vertices,
                uv,
                parent,
                &targets,
                quad_chain_bevel::source_normal(source, id)?,
            )?;
            if let Some(values) = source.game_attributes.uv1.get(&id) {
                mesh.game_attributes
                    .uv1
                    .insert(new, sample_fields(values, &ws)?);
            }
            if let Some(values) = source.game_attributes.colors.get(&id) {
                mesh.game_attributes
                    .colors
                    .insert(new, sample_fields(values, &ws)?);
            }
            faces.push(new);
            provenance.insert(new, vec![id]);
        }
    }
    rebuild_edges(&mut mesh)?;
    for edge in source.edges.values() {
        let pair = key(edge.vertices);
        if let Some(samples) = cuts.get(&pair) {
            let mut row = samples
                .iter()
                .map(|(&s, &t)| (t, inserted[&(pair, s)]))
                .collect::<Vec<_>>();
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            let row = std::iter::once(pair[0])
                .chain(row.iter().map(|p| p.1))
                .chain(std::iter::once(pair[1]))
                .collect::<Vec<_>>();
            let pairs = row
                .windows(2)
                .map(|w| key([w[0], w[1]]))
                .collect::<BTreeSet<_>>();
            for e in mesh.edges.values_mut() {
                if pairs.contains(&key(e.vertices)) {
                    e.seam = edge.seam;
                    e.crease = edge.crease;
                }
            }
        }
    }
    quad_transition_bridge::audit(&mesh, &targets, &faces)?;
    spatial::reject_intersections_with_positions(&mesh, &targets)?;
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), faces)]),
        provenance,
    )?;
    let mut chain_out = vec![];
    for i in 0..edges.len() {
        let a = chain[i];
        let b = chain[(i + 1) % chain.len()];
        let pair = key([a, b]);
        chain_out.push(a);
        if let Some(samples) = cuts.get(&pair) {
            let mut row = samples
                .iter()
                .map(|(&s, &t)| (if pair[0] == a { t } else { 1. - t }, inserted[&(pair, s)]))
                .collect::<Vec<_>>();
            row.sort_by(|a, b| a.0.total_cmp(&b.0));
            chain_out.extend(row.into_iter().map(|p| p.1));
        }
    }
    if !closed {
        chain_out.push(*chain.last().unwrap());
    }
    let mut chain_pairs = chain_out
        .windows(2)
        .map(|w| key([w[0], w[1]]))
        .collect::<BTreeSet<_>>();
    if closed {
        chain_pairs.insert(key([chain_out[0], *chain_out.last().unwrap()]));
    }
    boundary_extrude::install_edge_role(&mut plan, "chain", &chain_pairs);
    plan.vertex_roles.insert("chain".into(), chain_out);
    plan.vertex_roles
        .insert("inserted".into(), inserted.values().copied().collect());
    for (s, &pair) in roots.iter().enumerate() {
        plan.vertex_roles
            .insert(format!("station_{s}"), vec![inserted[&(pair, s)]]);
        boundary_extrude::install_edge_role(&mut plan, &format!("cross_section_{s}"), &sections[s]);
    }
    Ok(plan)
}

fn sample_fields<const N: usize>(
    values: &[[f32; N]],
    weights: &[[f64; 4]; 4],
) -> Result<Vec<[f32; N]>, ModelError> {
    weights
        .iter()
        .map(|w| {
            let terms = w
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, w)| *w != 0.)
                .collect::<Vec<_>>();
            boundary_resample::interpolate(values, &terms)
        })
        .collect()
}
