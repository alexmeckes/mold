//! Bounded local support-row insertion with explicit all-quad endpoint transitions.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    /// Ordered unique vertex anchors on the new internal row; tolerance is the patch anchor tolerance.
    pub row: Vec<[f32; 3]>,
    pub patch: quad_patch_replace::QuadPatchReplaceParams,
    /// Indices into authored patch quads, partitioning all non-core output faces.
    pub end_transitions: [Vec<u32>; 2],
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    if !(4..=32).contains(&params.row.len()) || params.row.iter().flatten().any(|x| !x.is_finite())
    {
        return Err(invalid(
            "partial strip requires 4..32 finite ordered row anchors",
        ));
    }
    if !matches!(
        params.patch.topology,
        quad_junction::QuadJunctionTopology::Authored { .. }
    ) || params.patch.reference.is_some()
    {
        return Err(invalid(
            "partial strip requires explicit authored topology and unprojected guides",
        ));
    }
    if !(1..=64).contains(&faces.len()) {
        return Err(invalid("partial strip requires 1..64 source faces"));
    }
    if source.edges.len() > 32768 {
        return Err(unsupported("partial strip source exceeds 32768 edges"));
    }
    boundary_extrude::source_budget(source)?;
    let authored = params.patch.topology.quads(16)?;
    if authored.len() <= faces.len() {
        return Err(unsupported(
            "partial strip insertion must increase selected face count",
        ));
    }
    let mut transition_indices = BTreeSet::new();
    for group in &params.end_transitions {
        if group.is_empty() || group.len() > 64 {
            return Err(invalid(
                "partial strip requires two nonempty bounded endpoint transition groups",
            ));
        }
        for &i in group {
            if i as usize >= authored.len() || !transition_indices.insert(i) {
                return Err(invalid(
                    "partial strip transition indices must be distinct valid output faces",
                ));
            }
        }
    }
    if faces
        .iter()
        .any(|id| source.faces.get(id).is_none_or(|f| f.vertices.len() != 4))
    {
        return Err(unsupported(
            "partial strip insertion source must be an all-quad disk",
        ));
    }
    let mut plan = quad_patch_replace::build(source, faces, &params.patch)?;
    let output = plan.output_roles["patch"].clone();
    let original_source = source;
    let candidate = plan.topology.clone();
    let source = &candidate;
    let faces = output.as_slice();
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != faces.len() {
        return Err(invalid("partial strip source faces must be distinct"));
    }
    let original = faces
        .iter()
        .map(|id| {
            source
                .faces
                .get(id)
                .map(|f| f.vertices.clone())
                .ok_or_else(|| invalid("missing partial strip face"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if original.iter().any(|f| f.len() != 4) {
        return Err(unsupported("partial strip source must be an all-quad disk"));
    }
    let (boundary, internal) = quad_junction::disk(&original, None)?;
    let boundary = boundary.into_iter().collect::<BTreeSet<_>>();
    let vertices = original.iter().flatten().copied().collect::<BTreeSet<_>>();
    let tolerance = params.patch.anchor_tolerance;
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(invalid("partial strip anchor tolerance must be positive"));
    }
    let mut row = vec![];
    for (row_index, p) in params.row.iter().enumerate() {
        let found = vertices
            .iter()
            .copied()
            .filter(|v| {
                let d = sub(source.vertices[v], *p);
                dot(d, d).sqrt() <= f64::from(tolerance)
            })
            .collect::<Vec<_>>();
        if found.len() != 1
            || ((1..params.row.len() - 1).contains(&row_index) && boundary.contains(&found[0]))
        {
            return Err(invalid(
                "partial strip row anchors must uniquely identify interior disk vertices",
            ));
        }
        if (1..params.row.len() - 1).contains(&row_index)
            && original_source
                .vertices
                .values()
                .any(|p| *p == source.vertices[&found[0]])
        {
            return Err(unsupported(
                "partial strip insertion row vertices must be newly positioned interior guides",
            ));
        }
        row.push(found[0]);
    }
    if row.iter().collect::<BTreeSet<_>>().len() != row.len()
        || row
            .windows(2)
            .any(|p| !internal.contains(&key([p[0], p[1]])))
    {
        return Err(invalid(
            "partial strip row must be one simple internal open edge path",
        ));
    }
    if row.iter().enumerate().any(|(i, a)| {
        row.iter()
            .enumerate()
            .any(|(j, b)| j > i + 1 && internal.contains(&key([*a, *b])))
    }) {
        return Err(unsupported(
            "partial strip row must be open without nonconsecutive internal shortcuts",
        ));
    }
    // Each core edge joins two regular quads. Their outer corners define
    // continuous rails; endpoint disks account for every remaining output face.
    let mut core = vec![];
    let mut rails = vec![];
    let mut previous_end = None;
    let mut core_parents = BTreeSet::new();
    for pair in row.windows(2).skip(1).take(row.len() - 3) {
        let mut sides = [None, None];
        for id in &selected {
            let f = &source.faces[id];
            for i in 0..4 {
                if key([f.vertices[i], f.vertices[(i + 1) % 4]]) == key([pair[0], pair[1]]) {
                    let slot = usize::from(f.vertices[i] != pair[0]);
                    if sides[slot].replace((*id, i)).is_some() {
                        return Err(unsupported(
                            "partial strip core must have two oriented quad rows",
                        ));
                    }
                }
            }
        }
        let (a, i) = sides[0].ok_or_else(|| unsupported("partial strip missing core side"))?;
        let (b, j) = sides[1].ok_or_else(|| unsupported("partial strip missing core side"))?;
        if !core_parents.insert(a) || !core_parents.insert(b) {
            return Err(unsupported(
                "partial strip core faces must be distinct regular rows",
            ));
        }
        let a_id = a;
        let b_id = b;
        let a = &source.faces[&a].vertices;
        let b = &source.faces[&b].vertices;
        let q = [
            a[(i + 3) % 4],
            b[(j + 2) % 4],
            b[(j + 3) % 4],
            a[(i + 2) % 4],
        ];
        if q.iter().any(|v| row[1..row.len() - 1].contains(v))
            || previous_end.is_some_and(|end| end != [q[0], q[1]])
        {
            return Err(unsupported(
                "partial strip core requires continuous disjoint outer rails",
            ));
        }
        previous_end = Some([q[3], q[2]]);
        rails.push([q[0], q[1]]);
        core.push([a_id, b_id]);
        if core.len() == row.len() - 3 {
            rails.push([q[3], q[2]]);
        }
    }
    let core_indices = core
        .iter()
        .flatten()
        .map(|id| output.iter().position(|v| v == id).unwrap())
        .collect::<BTreeSet<_>>();
    let mut assigned = core_indices.clone();
    for (end, group) in params.end_transitions.iter().enumerate() {
        if group.is_empty() || group.len() > 64 {
            return Err(invalid(
                "partial strip requires two nonempty bounded endpoint transition groups",
            ));
        }
        let mut ids = vec![];
        for &index in group {
            let i = index as usize;
            if i >= output.len() || !assigned.insert(i) {
                return Err(invalid(
                    "partial strip transition indices must be distinct non-core output faces",
                ));
            }
            ids.push(output[i]);
        }
        let polygons = ids
            .iter()
            .map(|id| plan.topology.faces[id].vertices.clone())
            .collect::<Vec<_>>();
        quad_junction::disk(&polygons, None)?;
        let rail = if end == 0 {
            rails[0]
        } else {
            *rails.last().unwrap()
        }
        .map(|v| source.vertices[&v]);
        let opposite = if end == 0 {
            *rails.last().unwrap()
        } else {
            rails[0]
        }
        .map(|v| source.vertices[&v]);
        let touches = |pair: [[f32; 3]; 2]| {
            polygons.iter().any(|q| {
                (0..4).any(|i| {
                    let a = plan.topology.vertices[&q[i]];
                    let b = plan.topology.vertices[&q[(i + 1) % 4]];
                    (a == pair[0] && b == pair[1]) || (a == pair[1] && b == pair[0])
                })
            })
        };
        let mid = source.vertices[&row[if end == 0 { 1 } else { row.len() - 2 }]];
        let other_mid = source.vertices[&row[if end == 0 { row.len() - 2 } else { 1 }]];
        if !touches([rail[0], mid])
            || !touches([mid, rail[1]])
            || touches([opposite[0], other_mid])
            || touches([other_mid, opposite[1]])
        {
            return Err(unsupported(
                "partial strip endpoint transition must attach to both split edges of its own core end only",
            ));
        }
        plan.output_roles.insert(
            format!("transition_{}", if end == 0 { "start" } else { "end" }),
            ids,
        );
    }
    if assigned.len() != output.len() {
        return Err(invalid(
            "partial strip transitions must partition all non-core output faces",
        ));
    }
    plan.output_roles.insert(
        "core".into(),
        core_indices.iter().map(|&i| output[i]).collect(),
    );
    plan.vertex_roles.insert("row".into(), row.clone());
    let row_edges = row
        .windows(2)
        .map(|pair| {
            *candidate
                .edges
                .iter()
                .find(|(_, edge)| key(edge.vertices) == key([pair[0], pair[1]]))
                .unwrap()
                .0
        })
        .collect();
    plan.edge_roles.insert("row".into(), row_edges);
    Ok(plan)
}
