//! Conforming cuts of ordinary polygon boundary edges.
use super::*;

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    fractions: &[f32],
) -> Result<OperationPlan, ModelError> {
    build_internal(source, edges, fractions, 4096, false)
}

/// Private composition entry point. Callers must check the original source
/// budget before publishing explicit physical triangles into an intermediate.
pub(crate) fn build_surface_intermediate(
    source: &PolyMesh,
    edges: &[EdgeId],
    fractions: &[f32],
) -> Result<OperationPlan, ModelError> {
    build_internal(source, edges, fractions, 8192, true)
}

fn build_internal(
    source: &PolyMesh,
    edges: &[EdgeId],
    fractions: &[f32],
    source_face_limit: usize,
    canonical_edge_weights: bool,
) -> Result<OperationPlan, ModelError> {
    if edges.is_empty() || edges.len() > 256 || fractions.is_empty() || fractions.len() > 32 {
        return Err(unsupported(
            "split_edges needs 1..256 edges and 1..32 fractions",
        ));
    }
    if edges.iter().copied().collect::<BTreeSet<_>>().len() != edges.len()
        || fractions
            .iter()
            .any(|t| !t.is_finite() || *t <= 0. || *t >= 1.)
        || fractions.windows(2).any(|w| w[0] >= w[1])
    {
        return Err(invalid(
            "split_edges needs distinct edges and strictly ordered finite 0 < fractions < 1",
        ));
    }
    if source.faces.len() > source_face_limit || source.vertices.len() > 16384 {
        return Err(unsupported(format!(
            "split_edges source exceeds {source_face_limit} faces or 16384 vertices",
        )));
    }
    let triangles = source.faces.values().fold(0usize, |sum, face| {
        sum.saturating_add(
            face.vertices
                .len()
                .saturating_add(face.hole_starts.len().saturating_mul(2))
                .saturating_sub(2),
        )
    });
    if triangles > 16384 {
        return Err(unsupported("split_edges source exceeds 16384 triangles"));
    }
    validate(source)?;
    let mut mesh = source.clone();
    let mut cuts = BTreeMap::new();
    let mut policies = BTreeMap::new();
    let mut added = vec![];
    for &id in edges {
        let e = source
            .edges
            .get(&id)
            .ok_or_else(|| invalid("missing split edge"))?;
        let [a, b] = e.vertices.map(|v| source.vertices[&v]);
        let d = sub(b, a);
        let length = dot(d, d).sqrt();
        let mut last = 0.;
        let mut spacing = 1f64;
        for t in fractions.iter().copied().map(f64::from).chain([1.]) {
            spacing = spacing.min(t - last);
            last = t;
        }
        let scale = length * spacing;
        let tolerance = scale * 2e-6;
        let mut vertices = vec![];
        for &t in fractions {
            let precise: [f64; 3] = std::array::from_fn(|k| f64::from(a[k]) + d[k] * f64::from(t));
            let represented = precise.map(|v| v as f32);
            if scale <= 0.
                || precise
                    .iter()
                    .zip(represented)
                    .any(|(p, q)| !q.is_finite() || (p - f64::from(q)).abs() > tolerance)
            {
                return Err(unsupported(
                    "split_edges dimension-relative f32 placement audit failed",
                ));
            }
            let v = add_vertex(&mut mesh, represented)?;
            added.push(v);
            vertices.push((v, t));
        }
        let chain = std::iter::once(e.vertices[0])
            .chain(vertices.iter().map(|(v, _)| *v))
            .chain([e.vertices[1]])
            .collect::<Vec<_>>();
        for pair in chain.windows(2) {
            policies.insert(key([pair[0], pair[1]]), (e.seam, e.crease));
        }
        cuts.insert(key(e.vertices), (e.vertices, vertices));
    }
    let mut affected = vec![];
    for (&id, face) in &source.faces {
        if !face
            .boundary_corner_pairs()?
            .iter()
            .any(|&(i, j)| cuts.contains_key(&key([face.vertices[i], face.vertices[j]])))
        {
            continue;
        }
        if face.quad_diagonal.is_some() {
            return Err(unsupported(
                "split_edges requires ordinary planar incident faces; explicit warped quads are unsupported",
            ));
        }
        let mut vertices = vec![];
        let mut weights = vec![];
        let mut starts = vec![];
        for (ring_index, ring) in face.ring_ranges()?.into_iter().enumerate() {
            if ring_index != 0 {
                starts.push(vertices.len() as u32);
            }
            let start = vertices.len();
            for i in ring.clone() {
                let j = if i + 1 == ring.end { ring.start } else { i + 1 };
                vertices.push(face.vertices[i]);
                weights.push(vec![(i, 1.)]);
                if let Some((endpoints, cuts)) =
                    cuts.get(&key([face.vertices[i], face.vertices[j]]))
                {
                    let forward = endpoints[0] == face.vertices[i];
                    let samples: Box<dyn Iterator<Item = &(VertexId, f32)>> = if forward {
                        Box::new(cuts.iter())
                    } else {
                        Box::new(cuts.iter().rev())
                    };
                    for &(v, t) in samples {
                        vertices.push(v);
                        if canonical_edge_weights {
                            // Evaluate each incident chart in the source edge's
                            // endpoint order. Reversing t twice can change its
                            // bits and introduce a seam between agreeing fields.
                            let (a, b) = if forward { (i, j) } else { (j, i) };
                            weights.push(vec![(a, 1. - t), (b, t)]);
                        } else {
                            let u = if forward { t } else { 1. - t };
                            weights.push(vec![(i, 1. - u), (j, u)]);
                        }
                    }
                }
            }
            if vertices.len() - start > 64 {
                return Err(unsupported(
                    "split_edges result exceeds 64 corners per ring",
                ));
            }
        }
        let out = mesh.faces.get_mut(&id).unwrap();
        out.vertices = vertices;
        out.hole_starts = starts;
        out.corner_uvs = weights
            .iter()
            .map(|w| attribute_transfer::weighted(&face.corner_uvs, w))
            .collect();
        attribute_transfer::corners(source, &mut mesh, id, id, &weights);
        affected.push(id);
    }
    rebuild_edges(&mut mesh)?;
    let mut descendants = vec![];
    for (&id, e) in &mut mesh.edges {
        if let Some(&(seam, crease)) = policies.get(&key(e.vertices)) {
            e.seam = seam;
            e.crease = crease;
            descendants.push(id);
        }
    }
    if triangulate(&mesh)?.mesh.triangles.len() > 32768 {
        return Err(unsupported("split_edges result exceeds 32768 triangles"));
    }
    let provenance = affected.iter().map(|&id| (id, vec![id])).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected)]),
        provenance,
    )?;
    plan.vertex_roles.insert("inserted".into(), added);
    plan.edge_roles.insert("descendants".into(), descendants);
    Ok(plan)
}
