//! Attached boundary spin and screw extrusion with explicit segmented sampling.
use super::*;

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    center: [f32; 3],
    axis: [f32; 3],
    angle_degrees: f32,
    axial_distance: f32,
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    if center.iter().chain(axis.iter()).any(|x| !x.is_finite())
        || !angle_degrees.is_finite()
        || angle_degrees == 0.
        || angle_degrees.abs() > 1440.
        || !axial_distance.is_finite()
        || !(1..=256).contains(&segments)
        || f64::from(angle_degrees.abs()) / f64::from(segments) > 45.
    {
        return Err(invalid(
            "spin extrusion requires finite center/axis/travel, nonzero angle within +/-1440 degrees, 1..256 segments and at most 45 degrees per segment",
        ));
    }
    let axis = axis.map(f64::from);
    let length = dot(axis, axis).sqrt();
    if length == 0. {
        return Err(invalid("spin extrusion requires a nonzero axis"));
    }
    let axis = axis.map(|v| v / length);
    // The root already has an incident face. Welding a final full-turn side
    // back to it would create three incident faces; coincident unwelded copies
    // would instead overlap. Screw travel leaves an ordinary open frontier.
    if axial_distance == 0. && angle_degrees.abs() >= 360. {
        return Err(unsupported(
            "attached spin extrusion cannot close a zero-travel full turn",
        ));
    }
    if edges.is_empty()
        || edges.len() > 1024
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(invalid("spin extrusion requires 1..1024 distinct edges"));
    }
    if edges.len() * segments as usize > 16384 {
        return Err(unsupported("spin extrusion exceeds 16384 generated faces"));
    }
    if source.edges.len() > 32768 {
        return Err(unsupported("spin extrusion source exceeds 32768 edges"));
    }
    boundary_extrude::source_budget(source)?;
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("missing spin extrusion edge"))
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
            .ok_or_else(|| invalid("spin extrusion edge has no incident face"))?;
        if incident.len() != 1 {
            return Err(unsupported(
                "spin extrusion requires one incident face per selected boundary edge",
            ));
        }
        let (owner, a, b) = incident[0];
        if next.insert(a, b).is_some() || previous.insert(b, a).is_some() {
            return Err(unsupported("spin extrusion branches or has mixed winding"));
        }
        owners.insert(key([a, b]), owner);
    }
    let starts = next
        .keys()
        .filter(|v| !previous.contains_key(v))
        .copied()
        .collect::<Vec<_>>();
    if starts.len() > 1 {
        return Err(unsupported(
            "spin extrusion requires one connected chain or loop",
        ));
    }
    let start = starts
        .first()
        .copied()
        .unwrap_or(*next.first_key_value().unwrap().0);
    let mut ordered = vec![];
    let mut cursor = start;
    while let Some(b) = next.remove(&cursor) {
        ordered.push((cursor, b, owners[&key([cursor, b])]));
        cursor = b;
    }
    if !next.is_empty() || (starts.is_empty() && cursor != start) {
        return Err(unsupported(
            "spin extrusion requires one simple chain or loop",
        ));
    }
    let vertices = ordered
        .iter()
        .flat_map(|&(a, b, _)| [a, b])
        .collect::<BTreeSet<_>>();
    if vertices.len() * segments as usize > 65536 {
        return Err(unsupported(
            "spin extrusion exceeds 65536 generated vertices",
        ));
    }
    let center = center.map(f64::from);
    let theta = f64::from(angle_degrees).to_radians();
    let travel = f64::from(axial_distance);
    let mut radial = BTreeMap::new();
    let min_edge = ordered
        .iter()
        .map(|&(a, b, _)| {
            let d = sub(source.vertices[&b], source.vertices[&a]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    let mut scale = min_edge;
    for &v in &vertices {
        let relative = std::array::from_fn(|k| f64::from(source.vertices[&v][k]) - center[k]);
        let height = dot(relative, axis);
        let radius_vector = std::array::from_fn(|k| relative[k] - height * axis[k]);
        let radius = dot(radius_vector, radius_vector).sqrt();
        if radius <= min_edge * 1e-8 {
            return Err(unsupported("spin extrusion endpoints must be off the axis"));
        }
        let chord = 2. * radius * (theta / (2. * f64::from(segments))).sin().abs();
        let rise = travel / f64::from(segments);
        scale = scale.min(chord.hypot(rise));
        radial.insert(v, (radius_vector, cross(axis, radius_vector)));
    }
    if !scale.is_finite() || scale <= 0. {
        return Err(unsupported("spin extrusion has degenerate sampling scale"));
    }
    // The represented-f32 audit cannot detect error accumulated before its
    // input. Bound subtraction/projection operands by the sampling dimension
    // before evaluating rotations, including irrelevant far axial center shifts.
    let frame_bound = scale * 1e8;
    if center.iter().any(|x| x.abs() > frame_bound)
        || vertices.iter().any(|v| {
            (0..3).any(|k| (f64::from(source.vertices[v][k]) - center[k]).abs() > frame_bound)
        })
    {
        return Err(unsupported(
            "spin extrusion center/frame exceeds dimension-relative conditioning bound",
        ));
    }
    let mut mesh = source.clone();
    let mut rings = vec![vertices.iter().map(|&v| (v, v)).collect::<BTreeMap<_, _>>()];
    let mut sides = vec![];
    let mut provenance = BTreeMap::new();
    for segment in 1..=segments {
        let t = f64::from(segment) / f64::from(segments);
        let (sin, cos) = (t * theta).sin_cos();
        let mut ring = BTreeMap::new();
        for &v in &vertices {
            let (radius, tangent) = radial[&v];
            // Source-relative Rodrigues displacement avoids cancellation in
            // center + height*axis + rotated_radius reconstruction.
            let p = std::array::from_fn(|k| {
                f64::from(source.vertices[&v][k])
                    + (cos - 1.) * radius[k]
                    + sin * tangent[k]
                    + travel * t * axis[k]
            });
            ring.insert(
                v,
                add_vertex(&mut mesh, boundary_extrude::represented(p, scale)?)?,
            );
        }
        let previous = &rings[(segment - 1) as usize];
        for &(a, b, owner) in &ordered {
            let id = boundary_extrude::side(
                source,
                &mut mesh,
                owner,
                [b, a],
                [previous[&b], previous[&a], ring[&a], ring[&b]],
            )?;
            sides.push(id);
            provenance.insert(id, vec![owner]);
        }
        rings.push(ring);
    }
    boundary_extrude::mark_side_seams(&mut mesh, &sides)?;
    // Authored source metadata is never overwritten by generated chart policy.
    for (&id, edge) in &source.edges {
        mesh.edges.insert(id, edge.clone());
    }
    let inherited = rings
        .iter()
        .skip(1)
        .flat_map(|ring| {
            source.edges.values().filter_map(|edge| {
                Some((
                    key([*ring.get(&edge.vertices[0])?, *ring.get(&edge.vertices[1])?]),
                    edge.crease,
                ))
            })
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
    let top = rings.last().unwrap();
    let top_pairs = ordered
        .iter()
        .map(|&(a, b, _)| key([top[&a], top[&b]]))
        .collect();
    boundary_extrude::install_edge_role(&mut plan, "top", &top_pairs);
    boundary_extrude::install_edge_role(&mut plan, "frontier", &top_pairs);
    boundary_extrude::install_edge_role(&mut plan, "root", &selected);
    let terminal = vertices.iter().map(|v| top[v]).collect::<Vec<_>>();
    plan.vertex_roles.insert("top".into(), terminal.clone());
    plan.vertex_roles.insert("frontier".into(), terminal);
    for (i, ring) in rings.iter().enumerate().skip(1) {
        plan.vertex_roles.insert(
            format!("ring_{i}"),
            vertices.iter().map(|v| ring[v]).collect(),
        );
    }
    Ok(plan)
}
