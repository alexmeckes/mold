//! Physical-distance offset of an open planar boundary chain, with attached quads.
use super::*;
fn delta<T: Copy + Into<f64>>(a: [T; 3], b: [T; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k].into() - b[k].into())
}

/// Treatment of the two frontier endpoints. Root endpoints are always reused.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum EndpointTreatment {
    Butt,
    TangentExtension { start: f32, end: f32 },
}

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    distance: f32,
    miter_limit: f32,
    endpoints: &EndpointTreatment,
) -> Result<OperationPlan, ModelError> {
    if !distance.is_finite()
        || distance <= 0.
        || !miter_limit.is_finite()
        || !(1.0..=64.0).contains(&miter_limit)
    {
        return Err(invalid(
            "offset edge chain requires positive finite distance and explicit miter limit in [1,64]",
        ));
    }
    let extensions = match endpoints {
        EndpointTreatment::Butt => [0., 0.],
        EndpointTreatment::TangentExtension { start, end } => [*start, *end],
    };
    if extensions.iter().any(|v| !v.is_finite() || *v < 0.) {
        return Err(invalid(
            "offset edge chain endpoint extensions must be finite and nonnegative",
        ));
    }
    if !(1..=256).contains(&edges.len())
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid("offset edge chain requires 1..256 distinct edges"));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "offset edge chain source exceeds 4096 faces, 16384 vertices or 32768 edges",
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
        return Err(unsupported(
            "offset edge chain source exceeds 16384 triangles",
        ));
    }
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("offset edge chain requires live edges"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut incidence = BTreeMap::<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>>::new();
    for (&id, face) in &source.faces {
        for (i, j) in face.boundary_corner_pairs()? {
            let [a, b] = [face.vertices[i], face.vertices[j]];
            if selected.contains(&key([a, b])) {
                incidence.entry(key([a, b])).or_default().push((id, a, b));
            }
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for pair in &selected {
        let incident = incidence
            .get(pair)
            .ok_or_else(|| invalid("offset edge chain edge has no incident face"))?;
        if incident.len() != 1 {
            return Err(unsupported(
                "offset edge chain requires boundary edges with one incident face",
            ));
        }
        let (owner, a, b) = incident[0];
        if next.insert(a, b).is_some() || previous.insert(b, a).is_some() {
            return Err(unsupported(
                "offset edge chain branches or has mixed winding",
            ));
        }
        owners.insert(*pair, owner);
    }
    let starts = next
        .keys()
        .filter(|v| !previous.contains_key(v))
        .copied()
        .collect::<Vec<_>>();
    if starts.len() != 1 {
        return Err(unsupported(
            "offset edge chain requires one open connected chain",
        ));
    }
    let start = starts[0];
    let mut ordered = vec![];
    let mut cursor = start;
    while let Some(b) = next.remove(&cursor) {
        ordered.push((cursor, b, owners[&key([cursor, b])]));
        cursor = b;
    }
    if !next.is_empty() || cursor == start {
        return Err(unsupported(
            "offset edge chain requires one simple open chain",
        ));
    }
    let mut vertices = ordered.iter().map(|&(a, _, _)| a).collect::<Vec<_>>();
    vertices.push(cursor);
    // Bound selected incident polygons before the expensive geometry audit.
    if ordered.iter().any(|&(_, _, owner)| {
        let f = &source.faces[&owner];
        !f.hole_starts.is_empty() || !(3..=64).contains(&f.vertices.len())
    }) {
        return Err(unsupported(
            "offset edge chain incident faces require 3..64 corners and no holes",
        ));
    }
    boundary_extrude::source_budget(source)?;
    let first = &source.faces[&ordered[0].2];
    let tri = face_triangles(source, first)?[0];
    let p = tri.map(|i| source.vertices[&first.vertices[i]]);
    let n = cross(delta(p[1], p[0]), delta(p[2], p[0]));
    let n = n.map(|v| v / dot(n, n).sqrt());
    let origin = source.vertices[&start];
    let mut right = vec![];
    let mut scale = ordered
        .iter()
        .map(|&(a, b, _)| {
            let d = delta(source.vertices[&b], source.vertices[&a]);
            dot(d, d).sqrt()
        })
        .fold(f64::from(distance), f64::min);
    for &(a, b, owner) in &ordered {
        let face = &source.faces[&owner];
        if !face.hole_starts.is_empty() || face.vertices.len() > 64 {
            return Err(unsupported(
                "offset edge chain incident faces require at most 64 corners and no holes",
            ));
        }
        if face
            .vertices
            .iter()
            .any(|v| dot(delta(source.vertices[v], origin), n).abs() > scale * 2e-6)
        {
            return Err(unsupported(
                "offset edge chain and incident faces must be coplanar",
            ));
        }
        for t in face_triangles(source, face)? {
            let q = t.map(|i| source.vertices[&face.vertices[i]]);
            if dot(cross(delta(q[1], q[0]), delta(q[2], q[0])), n) <= 0. {
                return Err(unsupported(
                    "offset edge chain incident faces require consistent normals",
                ));
            }
        }
        let tangent = delta(source.vertices[&b], source.vertices[&a]);
        let length = dot(tangent, tangent).sqrt();
        let outward = cross(tangent.map(|v| v / length), n);
        let outward_length = dot(outward, outward).sqrt();
        if outward_length <= 1e-8 {
            return Err(unsupported(
                "offset edge chain tangent is unresolved in the common plane",
            ));
        }
        right.push(outward.map(|v| v / outward_length));
    }
    let mut positions = vec![];
    let mut operand_scales = vec![];
    for i in 0..vertices.len() {
        let offset = if i == 0 || i == ordered.len() {
            let side = usize::from(i != 0);
            let edge_index = if i == 0 { 0 } else { ordered.len() - 1 };
            let (a, b, _) = ordered[edge_index];
            let tangent = delta(source.vertices[&b], source.vertices[&a]);
            let length = dot(tangent, tangent).sqrt();
            let sign = if i == 0 { -1. } else { 1. };
            std::array::from_fn(|k| {
                right[edge_index][k] * f64::from(distance)
                    + sign * tangent[k] / length * f64::from(extensions[side])
            })
        } else {
            let a = right[i - 1];
            let b = right[i];
            let denominator = 1. + dot(a, b);
            if denominator <= 1e-12 {
                return Err(unsupported(
                    "offset edge chain has an unstable reversing miter",
                ));
            }
            let miter = std::array::from_fn::<_, 3, _>(|k| (a[k] + b[k]) / denominator);
            let ratio = dot(miter, miter).sqrt();
            if !ratio.is_finite() || ratio > f64::from(miter_limit) * (1. + 1e-12) {
                return Err(unsupported(
                    "offset edge chain exceeds explicit miter limit",
                ));
            }
            miter.map(|v| v * f64::from(distance))
        };
        let old = source.vertices[&vertices[i]].map(f64::from);
        // Audit operands before cancellation and f32 conversion.
        if old.into_iter().any(|v| v.abs() > scale * 1e8)
            || offset.into_iter().any(|v| v.abs() > scale * 1e8)
        {
            return Err(unsupported(
                "offset edge chain operands exceed dimension-relative conditioning bound",
            ));
        }
        operand_scales.push(
            old.into_iter()
                .chain(offset)
                .chain(extensions.map(f64::from))
                .map(f64::abs)
                .fold(0., f64::max),
        );
        positions.push(std::array::from_fn::<_, 3, _>(|k| old[k] + offset[k]));
    }
    // Audit the new minimum edge dimension too, before representing any vertex.
    for i in 0..positions.len() - 1 {
        let d = std::array::from_fn::<_, 3, _>(|k| positions[i + 1][k] - positions[i][k]);
        scale = scale.min(dot(d, d).sqrt());
    }
    for (i, &(a, b, _)) in ordered.iter().enumerate() {
        let quad = [
            source.vertices[&b].map(f64::from),
            source.vertices[&a].map(f64::from),
            positions[i],
            positions[i + 1],
        ];
        for [a, b, c] in [[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]] {
            let ab = delta(b, a);
            let ac = delta(c, a);
            let bc = delta(c, b);
            let area = dot(cross(ab, ac), cross(ab, ac)).sqrt();
            let longest = dot(ab, ab).max(dot(ac, ac)).max(dot(bc, bc)).sqrt();
            if dot(cross(ab, ac), n) <= 0. || longest <= 0. {
                return Err(unsupported(
                    "offset edge chain folds or collapses its strip",
                ));
            }
            scale = scale.min(area / longest);
        }
    }
    if !scale.is_finite() || scale <= 0. {
        return Err(unsupported("offset edge chain collapses its frontier"));
    }
    if operand_scales.iter().any(|&v| v > scale * 1e8) {
        return Err(unsupported(
            "offset edge chain operands exceed final frontier dimension-relative conditioning bound",
        ));
    }
    for (i, &(a, b, owner)) in ordered.iter().enumerate() {
        if source.faces[&owner]
            .vertices
            .iter()
            .any(|v| dot(delta(source.vertices[v], origin), n).abs() > scale * 2e-6)
        {
            return Err(unsupported(
                "offset edge chain common plane exceeds final frontier feature-relative residual",
            ));
        }
        for (index, old) in [(i, a), (i + 1, b)] {
            let delta = std::array::from_fn::<_, 3, _>(|k| {
                positions[index][k] - f64::from(source.vertices[&old][k])
            });
            if (dot(delta, right[i]) - f64::from(distance)).abs() > scale * 2e-6
                || dot(delta, n).abs() > scale * 2e-6
            {
                return Err(unsupported(
                    "offset edge chain miter exceeds final feature-relative physical offset residual",
                ));
            }
        }
    }
    let mut mesh = source.clone();
    let mut ring = BTreeMap::new();
    for (i, &a) in vertices.iter().enumerate() {
        ring.insert(
            a,
            add_vertex(
                &mut mesh,
                boundary_extrude::represented(positions[i], scale)?,
            )?,
        );
    }
    for (i, &(a, b, _)) in ordered.iter().enumerate() {
        for old in [a, b] {
            let delta = delta(mesh.vertices[&ring[&old]], source.vertices[&old]);
            if (dot(delta, right[i]) - f64::from(distance)).abs() > scale * 2e-6
                || dot(delta, n).abs() > scale * 2e-6
            {
                return Err(unsupported(
                    "offset edge chain represented miter exceeds final feature-relative physical offset residual",
                ));
            }
        }
    }
    let mut sides = vec![];
    let mut provenance = BTreeMap::new();
    for &(a, b, owner) in &ordered {
        let id =
            boundary_extrude::side(source, &mut mesh, owner, [b, a], [b, a, ring[&a], ring[&b]])?;
        // Reject overrun strips, even if a stored diagonal triangulates them.
        for t in face_triangles(&mesh, &mesh.faces[&id])? {
            let q = t.map(|i| mesh.vertices[&mesh.faces[&id].vertices[i]]);
            if dot(cross(delta(q[1], q[0]), delta(q[2], q[0])), n) <= 0. {
                return Err(unsupported(
                    "offset edge chain inverts or collapses a strip face",
                ));
            }
        }
        sides.push(id);
        provenance.insert(id, vec![owner]);
    }
    boundary_extrude::mark_side_seams(&mut mesh, &sides)?;
    for (&id, edge) in &source.edges {
        mesh.edges.insert(id, edge.clone());
    }
    let inherited = source
        .edges
        .values()
        .filter_map(|e| {
            Some((
                key([*ring.get(&e.vertices[0])?, *ring.get(&e.vertices[1])?]),
                e.crease,
            ))
        })
        .collect::<BTreeMap<_, _>>();
    for edge in mesh.edges.values_mut() {
        if let Some(&crease) = inherited.get(&key(edge.vertices)) {
            edge.crease = crease;
        }
    }
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([
            ("sides".into(), sides.clone()),
            ("side_faces".into(), sides),
        ]),
        provenance,
    )?;
    let frontier = ordered
        .iter()
        .map(|&(a, b, _)| key([ring[&a], ring[&b]]))
        .collect();
    boundary_extrude::install_edge_role(&mut plan, "frontier", &frontier);
    boundary_extrude::install_edge_role(&mut plan, "root", &selected);
    let ends = BTreeSet::from([key([start, ring[&start]]), key([cursor, ring[&cursor]])]);
    boundary_extrude::install_edge_role(&mut plan, "ends", &ends);
    plan.vertex_roles
        .insert("endpoints".into(), vec![ring[&start], ring[&cursor]]);
    plan.vertex_roles
        .insert("frontier".into(), ring.values().copied().collect());
    Ok(plan)
}
