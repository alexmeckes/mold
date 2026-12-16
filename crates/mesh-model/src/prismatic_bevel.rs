//! Bounded circular corner trims/fills on nonconvex prismatic neighborhoods.
//! No connected junction or rolling-ball blend is implied.
use super::*;
use std::collections::{HashMap, HashSet};

fn precheck_topological_preconditions(
    source: &PolyMesh,
    ordered: &[EdgeId],
    bounded: bool,
) -> Result<(), ModelError> {
    if let [eid] = ordered {
        let edge = &source.edges[eid];
        let ek = key(edge.vertices);
        let [v0, v1] = edge.vertices;
        let mut adj_count = 0usize;
        let mut adj_has_hole = false;
        let mut v0_faces = 0usize;
        let mut v1_faces = 0usize;
        let mut v0_hole = false;
        let mut v1_hole = false;
        for face in source.faces.values() {
            let has_v0 = face.vertices.contains(&v0);
            let has_v1 = face.vertices.contains(&v1);
            if has_v0 {
                v0_faces += 1;
                v0_hole |= !face.hole_starts.is_empty();
            }
            if has_v1 {
                v1_faces += 1;
                v1_hole |= !face.hole_starts.is_empty();
            }
            if has_v0 && has_v1 {
                let mut on_boundary = false;
                face.for_each_boundary_edge(|pair| {
                    if key(pair) == ek {
                        on_boundary = true;
                    }
                })?;
                if on_boundary {
                    adj_count += 1;
                    adj_has_hole |= !face.hole_starts.is_empty();
                }
            }
        }
        if adj_count != 2 {
            return Err(unsupported("profile bevel requires an interior edge"));
        }
        if adj_has_hole || v0_faces != 3 || v1_faces != 3 || (!bounded && (v0_hole || v1_hole)) {
            return Err(unsupported(
                "profile bevel requires trivalent endpoints with simple planar faces",
            ));
        }
        let mut v0_edges = 0usize;
        let mut v1_edges = 0usize;
        for e in source.edges.values() {
            if e.vertices[0] == v0 || e.vertices[1] == v0 {
                v0_edges += 1;
            }
            if e.vertices[0] == v1 || e.vertices[1] == v1 {
                v1_edges += 1;
            }
        }
        if v0_edges != 3 || v1_edges != 3 {
            return Err(unsupported(
                "profile bevel requires trivalent endpoints with simple planar faces",
            ));
        }
        return Ok(());
    }

    let n = ordered.len();
    let mut endpoint_to_edge = HashMap::with_capacity(n * 2);
    let mut edge_keys = Vec::with_capacity(n);
    for (idx, eid) in ordered.iter().enumerate() {
        let e = &source.edges[eid];
        edge_keys.push(key(e.vertices));
        endpoint_to_edge.insert(e.vertices[0], (idx, 0usize));
        endpoint_to_edge.insert(e.vertices[1], (idx, 1usize));
    }
    let mut adj_count = vec![0usize; n];
    let mut adj_has_hole = vec![false; n];
    let mut end_faces = vec![[0usize; 2]; n];
    let mut end_holes = vec![[false; 2]; n];
    let mut seen_mask = vec![0u8; n];
    let mut touched_edges = Vec::new();
    for face in source.faces.values() {
        let has_hole = !face.hole_starts.is_empty();
        touched_edges.clear();
        for &v in &face.vertices {
            if let Some(&(idx, slot)) = endpoint_to_edge.get(&v) {
                end_faces[idx][slot] += 1;
                end_holes[idx][slot] |= has_hole;
                if seen_mask[idx] == 0 {
                    touched_edges.push(idx);
                }
                seen_mask[idx] |= 1 << slot;
            }
        }
        let any_both = touched_edges.iter().any(|&idx| seen_mask[idx] == 3);
        if any_both {
            face.for_each_boundary_edge(|pair| {
                let k = key(pair);
                for &idx in &touched_edges {
                    if seen_mask[idx] == 3 && edge_keys[idx] == k {
                        adj_count[idx] += 1;
                        adj_has_hole[idx] |= has_hole;
                    }
                }
            })?;
        }
        for &idx in &touched_edges {
            seen_mask[idx] = 0;
        }
    }
    for idx in 0..n {
        if adj_count[idx] != 2 {
            return Err(unsupported("profile bevel requires an interior edge"));
        }
        if adj_has_hole[idx]
            || end_faces[idx][0] != 3
            || end_faces[idx][1] != 3
            || (!bounded && (end_holes[idx][0] || end_holes[idx][1]))
        {
            return Err(unsupported(
                "profile bevel requires trivalent endpoints with simple planar faces",
            ));
        }
    }
    let mut end_edges = vec![[0usize; 2]; n];
    for e in source.edges.values() {
        for v in e.vertices {
            if let Some(&(idx, slot)) = endpoint_to_edge.get(&v) {
                end_edges[idx][slot] += 1;
            }
        }
    }
    for counts in end_edges {
        if counts[0] != 3 || counts[1] != 3 {
            return Err(unsupported(
                "profile bevel requires trivalent endpoints with simple planar faces",
            ));
        }
    }
    Ok(())
}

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
    let mut ordered = edges.to_vec();
    ordered.sort();
    precheck_topological_preconditions(source, &ordered, bounded)?;
    let mut mesh = source.clone();
    let mut modified = BTreeSet::new();
    let mut bevel = vec![];
    let mut ancestry = source
        .faces
        .keys()
        .map(|&id| (id, vec![id]))
        .collect::<BTreeMap<_, _>>();
    for (step, id) in ordered.into_iter().enumerate() {
        let owned_before;
        let before: &PolyMesh = if step == 0 {
            source
        } else {
            owned_before = mesh.clone();
            &owned_before
        };
        let mut recipes = BTreeMap::new();
        let mut provenance = BTreeMap::new();
        let apply = if bounded {
            bevel_profile::apply_bounded
        } else {
            bevel_profile::apply_edges
        };
        let result = apply(
            before,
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
            before,
            &mut mesh,
            &recipes,
            &provenance,
            attribute_policy,
        )?;
        prune(&mut mesh);
        rebuild_edges(&mut mesh)?;
        if !attribute_policy.is_legacy() {
            attribute_transfer::bevel_edge_policies(
                before,
                &mut mesh,
                &recipes,
                &result.bevel_faces,
            );
        }
        modified.extend(result.modified_faces);
        bevel.extend(result.bevel_faces);
        let updates: Vec<(FaceId, Vec<FaceId>)> = provenance
            .into_iter()
            .map(|(child, parents)| {
                let roots = parents
                    .iter()
                    .flat_map(|p| ancestry[p].iter().copied())
                    .collect::<BTreeSet<_>>();
                (child, roots.into_iter().collect())
            })
            .collect();
        ancestry.extend(updates);
    }
    // Newly exposed chart boundaries are explicit seams, while all surviving
    // remote edge policies retain their original IDs and flags.
    let touched = modified
        .iter()
        .chain(&bevel)
        .copied()
        .collect::<HashSet<_>>();
    let mut charts = HashMap::with_capacity(mesh.edges.len());
    let mut seams = HashSet::new();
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
