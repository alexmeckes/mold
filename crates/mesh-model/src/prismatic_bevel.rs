//! Bounded circular corner trims/fills on nonconvex prismatic neighborhoods.
//! No connected junction or rolling-ball blend is implied.
use super::*;

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    width: f32,
    segments: u32,
    attribute_policy: BevelAttributePolicy,
    bounded: bool,
) -> Result<OperationPlan, ModelError> {
    if !bounded && edges.len() != 1 {
        return Err(unsupported(
            "profile bevel supports exactly one isolated edge; connected joins are unsupported",
        ));
    }
    if edges.is_empty()
        || edges.len() > 32
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || !width.is_finite()
        || width <= 0.
        || !(1..=16).contains(&segments)
    {
        return Err(invalid(
            "prismatic bevel requires 1..32 unique edges, positive finite width and 1..16 segments",
        ));
    }
    if source.vertices.len() > 8192 || source.faces.len() > 8192 {
        return Err(unsupported(
            "prismatic bevel source budget is 8192 vertices/faces",
        ));
    }
    let mut endpoints = BTreeSet::new();
    for id in edges {
        let edge = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("unknown prismatic bevel edge"))?;
        if edge.vertices.iter().any(|v| !endpoints.insert(*v)) {
            return Err(unsupported(
                "prismatic bevel edges must have disjoint endpoints; selected-edge junctions are unsupported",
            ));
        }
    }
    let mut mesh = source.clone();
    let mut modified = BTreeSet::new();
    let mut bevel = vec![];
    let mut ancestry = source
        .faces
        .keys()
        .map(|&id| (id, vec![id]))
        .collect::<BTreeMap<_, _>>();
    let mut ordered = edges.to_vec();
    ordered.sort();
    for id in ordered {
        let before = mesh.clone();
        let mut recipes = BTreeMap::new();
        let mut provenance = BTreeMap::new();
        let apply = if bounded {
            bevel_profile::apply_bounded
        } else {
            bevel_profile::apply_edges
        };
        let result = apply(
            &before,
            &mut mesh,
            &[id],
            width,
            segments,
            &mut recipes,
            &mut provenance,
            attribute_policy,
        )?;
        // Local f64 displacement followed by one f32 rounding matches the
        // bounded builder's audit. Affine terms remain available for channels.
        for (&vertex, r) in &recipes {
            let origin = before.vertices[&r.terms[0].source].map(f64::from);
            let mut p = origin;
            for term in &r.terms[1..] {
                let q = before.vertices[&term.source];
                for k in 0..3 {
                    p[k] += (f64::from(q[k]) - origin[k]) * f64::from(term.weight);
                }
            }
            mesh.vertices.insert(vertex, p.map(|x| x as f32));
        }
        attribute_transfer::bevel_with_policy(
            &before,
            &mut mesh,
            &recipes,
            &provenance,
            attribute_policy,
        )?;
        prune(&mut mesh);
        rebuild_edges(&mut mesh)?;
        if !attribute_policy.is_legacy() {
            attribute_transfer::bevel_edge_policies(
                &before,
                &mut mesh,
                &recipes,
                &result.bevel_faces,
            );
        }
        validate_topology(&mesh)?;
        modified.extend(result.modified_faces);
        bevel.extend(result.bevel_faces);
        let old = ancestry.clone();
        for (child, parents) in provenance {
            let roots = parents
                .iter()
                .flat_map(|p| old[p].iter().copied())
                .collect::<BTreeSet<_>>();
            ancestry.insert(child, roots.into_iter().collect());
        }
    }
    // Newly exposed chart boundaries are explicit seams, while all surviving
    // remote edge policies retain their original IDs and flags.
    let touched = modified
        .iter()
        .chain(&bevel)
        .copied()
        .collect::<BTreeSet<_>>();
    let mut charts = BTreeMap::new();
    let mut seams = BTreeSet::new();
    for (&id, face) in &mesh.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            let pair = key([face.vertices[i], face.vertices[j]]);
            let (i, j) = if pair[0] == face.vertices[i] {
                (i, j)
            } else {
                (j, i)
            };
            let uv = [face.corner_uvs[i], face.corner_uvs[j]];
            let uv1 = mesh.game_attributes.uv1.get(&id).map(|v| [v[i], v[j]]);
            if charts
                .insert(pair, (uv, uv1, id))
                .is_some_and(|(a, b, other)| {
                    (a, b) != (uv, uv1) && (touched.contains(&id) || touched.contains(&other))
                })
            {
                seams.insert(pair);
            }
        }
    }
    for edge in mesh.edges.values_mut() {
        if seams.contains(&key(edge.vertices)) {
            edge.seam = true;
        }
    }
    let mut faces = modified.iter().copied().collect::<Vec<_>>();
    faces.extend(&bevel);
    let roles = BTreeMap::from([
        ("faces".into(), faces),
        ("modified_faces".into(), modified.into_iter().collect()),
        ("bevel_faces".into(), bevel),
    ]);
    detail_plan::finish(source, mesh, roles, ancestry)
}
