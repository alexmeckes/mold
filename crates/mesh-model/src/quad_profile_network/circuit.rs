//! Closed convex profile circuits on a selected annulus. Both source rims and
//! every unselected island face survive; the profile never fills the island.
use super::*;

pub(super) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &ExtendedParams,
) -> Result<OperationPlan, ModelError> {
    let section = &p.section;
    let profile = &section.refined.profile;
    boundary_extrude::source_budget(source)?;
    if !(1..=256).contains(&faces.len())
        || !(3..=32).contains(&edges.len())
        || source.edges.len() > 32768
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || profile.stations.len() > 32
    {
        return Err(invalid(
            "circuit requires bounded distinct face and edge selections",
        ));
    }
    let parent = source
        .faces
        .get(&faces[0])
        .ok_or_else(|| invalid("missing circuit face"))?;
    let normal = quad_chain_bevel::source_normal(source, faces[0])?;
    let first = source
        .edges
        .get(&edges[0])
        .ok_or_else(|| invalid("missing circuit edge"))?;
    let origin = source.vertices[&first.vertices[0]].map(f64::from);
    let direction =
        std::array::from_fn(|k| f64::from(source.vertices[&first.vertices[1]][k]) - origin[k]);
    let scale = dot(direction, direction).sqrt();
    if !scale.is_finite() || scale <= 0. {
        return Err(invalid("circuit needs a nonzero source edge"));
    }
    let x = direction.map(|v| v / scale);
    let y = cross(normal, x);
    let chart = |position: [f32; 3]| {
        let d = std::array::from_fn(|k| f64::from(position[k]) - origin[k]);
        [dot(d, x), dot(d, y)]
    };
    let project = |v: VertexId| chart(source.vertices[&v]);
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let mut uses = BTreeMap::<[VertexId; 2], Vec<(VertexId, VertexId)>>::new();
    let mut old = BTreeSet::new();
    for id in faces {
        let face = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing circuit face"))?;
        if face.vertices.len() != 4
            || !face.hole_starts.is_empty()
            || face.quad_diagonal.is_some()
            || dot(quad_chain_bevel::source_normal(source, *id)?, normal) < 1. - 1e-8
        {
            return Err(unsupported(
                "circuit source needs consistently oriented ordinary planar quads",
            ));
        }
        for j in 0..4 {
            let a = face.vertices[j];
            let b = face.vertices[(j + 1) % 4];
            let c = face.vertices[(j + 2) % 4];
            let d = std::array::from_fn(|k| f64::from(source.vertices[&a][k]) - origin[k]);
            if dot(d, normal).abs() > scale * 2e-6 || area(project(a), project(b), project(c)) <= 0.
            {
                return Err(unsupported(
                    "circuit source quads must be convex and coplanar",
                ));
            }
            old.insert(a);
            uses.entry(key([a, b])).or_default().push((a, b));
        }
    }
    if uses
        .values()
        .any(|u| u.len() > 2 || (u.len() == 2 && u[0] != (u[1].1, u[1].0)))
    {
        return Err(unsupported("circuit source must be an oriented annulus"));
    }
    let mut boundary_edges = BTreeMap::new();
    for u in uses.values().filter(|u| u.len() == 1) {
        if boundary_edges.insert(u[0].0, u[0].1).is_some() {
            return Err(unsupported("circuit source boundary branches"));
        }
    }
    let mut loops = Vec::new();
    while let Some((&start, _)) = boundary_edges.first_key_value() {
        let mut ring = vec![];
        let mut current = start;
        loop {
            ring.push(current);
            current = boundary_edges
                .remove(&current)
                .ok_or_else(|| unsupported("circuit source boundary is open"))?;
            if current == start {
                break;
            }
            if ring.len() > 256 {
                return Err(unsupported("circuit boundary budget exceeded"));
            }
        }
        if ring.len() < 4 || ring.len() > 256 || !ring.len().is_multiple_of(2) {
            return Err(unsupported("circuit rims need even counts in 4..256"));
        }
        loops.push(ring);
    }
    if loops.len() != 2 || old.len() as isize - uses.len() as isize + faces.len() as isize != 0 {
        return Err(unsupported(
            "circuit source selection must have exactly two annular rims",
        ));
    }
    let signed_area = |ring: &[VertexId]| {
        (0..ring.len())
            .map(|i| cross2(project(ring[i]), project(ring[(i + 1) % ring.len()])))
            .sum::<f64>()
    };
    loops.sort_by(|a, b| signed_area(b).total_cmp(&signed_area(a)));
    if signed_area(&loops[0]) <= 0. || signed_area(&loops[1]) >= 0. {
        return Err(unsupported(
            "circuit source needs one exterior and one interior rim",
        ));
    }
    let outer = &loops[0];
    let mut inner = loops[1].clone();
    inner[1..].reverse();
    let boundary = loops.iter().flatten().copied().collect::<BTreeSet<_>>();
    let retiring = old.difference(&boundary).copied().collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| retiring.contains(v)))
        || source.edges.values().any(|e| {
            uses.get(&key(e.vertices)).is_some_and(|u| u.len() == 2) && (e.seam || e.crease != 0.)
        })
    {
        return Err(unsupported(
            "circuit cannot retire attached vertices or marked edges",
        ));
    }
    let mut adj = BTreeMap::<VertexId, Vec<VertexId>>::new();
    for id in edges {
        let edge = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing circuit edge"))?;
        if !uses.get(&key(edge.vertices)).is_some_and(|u| u.len() == 2)
            || edge.vertices.iter().any(|v| boundary.contains(v))
        {
            return Err(unsupported(
                "circuit graph must lie strictly inside the selected annulus",
            ));
        }
        let [a, b] = edge.vertices;
        adj.entry(a).or_default().push(b);
        adj.entry(b).or_default().push(a);
    }
    if adj.values().any(|ns| ns.len() != 2) {
        return Err(unsupported("circuit requires a simple degree-two cycle"));
    }
    let start = *adj.keys().next().unwrap();
    let mut graph = vec![start];
    let mut previous = start;
    let mut current = adj[&start][0];
    while current != start {
        if graph.contains(&current) {
            return Err(unsupported("circuit graph repeats a vertex"));
        }
        graph.push(current);
        let next = *adj[&current].iter().find(|v| **v != previous).unwrap();
        previous = current;
        current = next;
    }
    if graph.len() != adj.len() {
        return Err(unsupported("circuit graph must be connected"));
    }
    if signed_area(&graph) < 0. {
        graph.reverse();
    }
    if signed_area(&graph) <= scale * scale * 1e-12 {
        return Err(unsupported("circuit has zero area"));
    }
    let mut controls = graph
        .iter()
        .map(|v| (*v, [profile.width, profile.floor_width, profile.depth]))
        .collect::<BTreeMap<_, _>>();
    let mut stations = BTreeSet::new();
    for station in &profile.stations {
        if !stations.insert(station.vertex) {
            return Err(invalid("duplicate circuit station"));
        }
        *controls
            .get_mut(&station.vertex)
            .ok_or_else(|| invalid("circuit station must address its graph"))? =
            [station.width, station.floor_width, station.depth];
    }
    for values in controls.values() {
        if !values.iter().all(|v| v.is_finite())
            || values[1] <= 0.
            || values[0] <= values[1]
            || values[2] == 0.
            || values[2].signum() != profile.depth.signum()
            || values[2].abs() > profile.max_displacement
        {
            return Err(invalid(
                "circuit stations require positive widths and same-sign bounded nonzero depths",
            ));
        }
    }
    let count = graph.len();
    let mut miters = Vec::new();
    for i in 0..count {
        let a = project(graph[(i + count - 1) % count]);
        let b = project(graph[i]);
        let c = project(graph[(i + 1) % count]);
        let unit = |d: [f64; 2]| {
            let l = d[0].hypot(d[1]);
            d.map(|v| v / l)
        };
        let incoming = unit(sub(b, a));
        let outgoing = unit(sub(c, b));
        let cosine = incoming[0] * outgoing[0] + incoming[1] * outgoing[1];
        let sine = cross2(incoming, outgoing);
        if sine < -1e-8
            || cosine <= -0.9
            || sub(c, b)[0].hypot(sub(c, b)[1])
                < 3. * controls[&graph[i]][0].max(controls[&graph[(i + 1) % count]][0])
        {
            return Err(unsupported(
                "circuit needs convex turns and runs at least three outer half-widths",
            ));
        }
        let miter = [
            -(incoming[1] + outgoing[1]) / (1. + cosine),
            (incoming[0] + outgoing[0]) / (1. + cosine),
        ];
        if miter[0].hypot(miter[1]) > 8. {
            return Err(unsupported("circuit miter exceeds eight half-widths"));
        }
        // Every graph vertex must lie in every oriented supporting half-plane.
        if graph
            .iter()
            .any(|v| area(b, c, project(*v)) < -scale * scale * 1e-10)
        {
            return Err(unsupported("circuit graph must be simple and convex"));
        }
        miters.push(miter);
    }
    // Each ring is specified by a physical station-local half-width and a
    // normalized depth. Additional shoulder samples are absolute collar fractions.
    let r = &section.refined;
    let mut bands: Vec<(Vec<[f64; 2]>, String)> = vec![];
    let mut side = Vec::<(f64, f64, bool, String)>::new();
    side.push((0., 1., false, "floor_collar".into()));
    side.push((1., 1., false, "profile_0".into()));
    for (i, knot) in section.wall_profile.iter().enumerate() {
        side.push((
            1. + knot.offset / (profile.width - profile.floor_width),
            knot.depth / profile.depth,
            false,
            format!("profile_{}", i + 1),
        ));
    }
    side.push((
        2.,
        0.,
        false,
        format!("profile_{}", section.wall_profile.len() + 1),
    ));
    for fraction in &p.shoulder_spacing {
        side.push((
            *fraction,
            0.,
            true,
            format!(
                "shoulder_row_{}",
                side.len() - section.wall_profile.len() - 3
            ),
        ));
    }
    side.push((1., 0., true, "shoulder_collar".into()));
    for sign in [1., -1.] {
        let mut local = Vec::new();
        for (width_control, depth_fraction, shoulder, name) in &side {
            let values = graph
                .iter()
                .map(|v| {
                    let [width, floor, depth] = controls[v];
                    let distance = if *shoulder {
                        width + width_control * r.shoulder_collar
                    } else if *width_control <= 1. {
                        floor - (1. - width_control) * r.floor_collar
                    } else {
                        floor + (width_control - 1.) * (width - floor)
                    };
                    [sign * distance, depth_fraction * depth]
                })
                .collect();
            local.push((values, name.clone()));
        }
        if sign > 0. {
            local.reverse();
        }
        bands.extend(local);
    }
    let conservative_faces = 2 * count * (bands.len() + 6) + 3 * (outer.len() + inner.len());
    if source
        .faces
        .len()
        .saturating_sub(faces.len())
        .saturating_add(conservative_faces)
        > 8192
        || source.vertices.len().saturating_add(4 * conservative_faces) > 32768
        || 2 * conservative_faces
            + source
                .faces
                .values()
                .map(|f| f.vertices.len() + 2 * f.hole_starts.len() - 2)
                .sum::<usize>()
            > 32768
    {
        return Err(unsupported("circuit generated topology budget exceeded"));
    }
    let mut mesh = source.clone();
    for id in faces {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    for v in retiring {
        mesh.vertices.remove(&v);
    }
    let mut precise = BTreeMap::new();
    let mut generated = Vec::new();
    let mut add = |mesh: &mut PolyMesh, point: &Point| {
        let target = std::array::from_fn(|k| {
            origin[k] + x[k] * point.q[0] + y[k] * point.q[1] + normal[k] * point.z
        });
        let position = boundary_extrude::represented(target, scale)?;
        let d = std::array::from_fn(|k| f64::from(position[k]) - origin[k]);
        if dot(d, normal).abs() > profile.max_displacement {
            return Err(unsupported(
                "circuit represented depth exceeds maximum displacement",
            ));
        }
        let id = add_vertex(mesh, position)?;
        precise.insert(id, target);
        generated.push((id, point.q));
        Ok(id)
    };
    let mut rings = Vec::new();
    for (values, _) in &bands {
        let points = (0..count)
            .map(|i| Point {
                q: std::array::from_fn(|k| project(graph[i])[k] + miters[i][k] * values[i][0]),
                z: values[i][1],
            })
            .collect::<Vec<_>>();
        let mut ring = Vec::new();
        for i in 0..count {
            ring.push(add(&mut mesh, &points[i])?);
            ring.push(add(
                &mut mesh,
                &Point {
                    q: mix(points[i].q, points[(i + 1) % count].q, 0.5),
                    z: (points[i].z + points[(i + 1) % count].z) * 0.5,
                },
            )?);
        }
        rings.push(ring);
    }
    // The inner shoulder reverses the annular nesting: its outer boundary is
    // generated and its inner boundary is the retained source island rim.
    let positions = mesh.vertices.clone();
    let all_project = |v: VertexId| chart(positions[&v]);
    let outside = shoulder_quads(
        &mut mesh,
        outer,
        rings.last().unwrap(),
        false,
        &all_project,
        &mut add,
    )?;
    let inside = shoulder_quads(&mut mesh, &rings[0], &inner, false, &all_project, &mut add)?;
    let mut fields = quad_profile_graph::Fields::source(source, faces, parent)?;
    fields.sample(source, faces, &project, generated)?;
    let mut roles: BTreeMap<String, Vec<FaceId>> = [
        "faces",
        "floor",
        "walls",
        "shoulders",
        "floor_collar",
        "shoulder_collar",
        "shoulder_transition",
        "runs",
        "caps",
        "tapers",
        "mouths",
        "junctions",
        "turns",
        "end_blend_rows",
        "end_blend_core",
    ]
    .into_iter()
    .map(|s| (s.into(), vec![]))
    .collect();
    let mut emit = |q, name: &str, extra: Option<&str>| -> Result<(), ModelError> {
        let id = quad_profile_graph::append_face(&mut mesh, q, parent, &fields, &precise, normal)?;
        roles.get_mut("faces").unwrap().push(id);
        roles.entry(name.into()).or_default().push(id);
        if let Some(extra) = extra {
            roles.entry(extra.into()).or_default().push(id);
        }
        Ok(())
    };
    for k in 0..rings.len() - 1 {
        let profile_role = [bands[k].1.as_str(), bands[k + 1].1.as_str()]
            .iter()
            .filter_map(|name| {
                name.strip_prefix("profile_")
                    .and_then(|index| index.parse::<usize>().ok())
            })
            .min()
            .map(|index| format!("profile_{index}"));
        let middle = bands.len() / 2;
        let (role, extra) = if k == middle - 1 {
            ("floor", Some("runs"))
        } else if k == middle - 2 || k == middle {
            ("floor", Some("floor_collar"))
        } else if bands[k].1.starts_with("shoulder") || bands[k + 1].1.starts_with("shoulder") {
            ("shoulders", Some("shoulder_collar"))
        } else {
            ("walls", profile_role.as_deref())
        };
        for i in 0..2 * count {
            let j = (i + 1) % (2 * count);
            emit(
                [rings[k][i], rings[k + 1][i], rings[k + 1][j], rings[k][j]],
                role,
                extra,
            )?;
        }
    }
    for quad in outside.into_iter().chain(inside) {
        emit(quad, "shoulders", Some("shoulder_transition"))?;
    }
    let ids = roles["faces"].clone();
    boundary_resample::audit(&mesh, &precise, &ids)?;
    rebuild_edges(&mut mesh)?;
    let provenance = ids.iter().map(|id| (*id, faces.to_vec())).collect();
    let mut plan = detail_plan::finish(source, mesh, roles, provenance)?;
    let mut role_pairs = BTreeMap::<String, BTreeSet<[VertexId; 2]>>::new();
    for (i, ring) in rings.iter().enumerate() {
        let name = &bands[i].1;
        plan.vertex_roles
            .entry(name.clone())
            .or_default()
            .extend(ring.iter().copied());
        let pairs: BTreeSet<_> = (0..ring.len())
            .map(|j| key([ring[j], ring[(j + 1) % ring.len()]]))
            .collect();
        role_pairs.entry(name.clone()).or_default().extend(&pairs);
        let side = if i < bands.len() / 2 {
            "inner"
        } else {
            "outer"
        };
        boundary_extrude::install_edge_role(&mut plan, &format!("{side}.{name}"), &pairs);
    }
    for (name, pairs) in role_pairs {
        boundary_extrude::install_edge_role(&mut plan, &name, &pairs);
    }
    for index in 0..section.wall_profile.len() {
        let name = format!("profile_{}", index + 1);
        plan.vertex_roles
            .insert(format!("support_{index}"), plan.vertex_roles[&name].clone());
        plan.edge_roles
            .insert(format!("support_{index}"), plan.edge_roles[&name].clone());
    }
    let last_row = format!("shoulder_row_{}", p.shoulder_spacing.len());
    plan.vertex_roles.insert(
        last_row.clone(),
        plan.vertex_roles["shoulder_collar"].clone(),
    );
    plan.edge_roles
        .insert(last_row.clone(), plan.edge_roles["shoulder_collar"].clone());
    for side in ["inner", "outer"] {
        plan.edge_roles.insert(
            format!("{side}.{last_row}"),
            plan.edge_roles[&format!("{side}.shoulder_collar")].clone(),
        );
    }
    let boundary_pairs = loops
        .iter()
        .flat_map(|ring| (0..ring.len()).map(|j| key([ring[j], ring[(j + 1) % ring.len()]])))
        .collect();
    plan.vertex_roles
        .insert("boundary".into(), boundary.into_iter().collect());
    boundary_extrude::install_edge_role(&mut plan, "boundary", &boundary_pairs);
    plan.vertex_roles.insert("mouths".into(), vec![]);
    plan.edge_roles.insert("mouths".into(), vec![]);
    plan.vertex_roles.insert("end_grid_controls".into(), vec![]);
    plan.vertex_roles.insert("junctions".into(), vec![]);
    // Circuit cross sections expose paired rails, rather than the tree policy's
    // authored center vertices. Keep its center-role interface explicitly empty.
    plan.vertex_roles.insert("turns".into(), vec![]);
    Ok(plan)
}
