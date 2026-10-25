use super::*;

type Nodes = BTreeMap<VertexId, ([f64; 2], [f64; 3])>;
type Adjacency = BTreeMap<VertexId, Vec<VertexId>>;
type SampledGraph = (Nodes, Adjacency, BTreeSet<VertexId>, BTreeSet<VertexId>);

fn unit(d: [f64; 2]) -> Result<[f64; 2], ModelError> {
    let length = d[0].hypot(d[1]);
    if !length.is_finite() || length <= 0. {
        return Err(invalid("authored path has coincident projected nodes"));
    }
    Ok(d.map(|x| x / length))
}

fn graph(p: &Params, project: &impl Fn([f64; 3]) -> [f64; 2]) -> Result<SampledGraph, ModelError> {
    if !(2..=32).contains(&p.nodes.len())
        || !(1..=2).contains(&p.paths.len())
        || !(2..=8).contains(&p.turn_segments)
    {
        return Err(invalid(
            "authored paths require 2..32 nodes, 1..2 paths, and 2..8 turn segments",
        ));
    }
    if p.paths.len() == 2 && (!p.paths[0].closed || p.paths[1].closed) {
        return Err(unsupported(
            "two authored paths require a cycle followed by an open branch",
        ));
    }
    let mut raw = BTreeMap::<usize, Vec<usize>>::new();
    let mut edge_set = BTreeSet::new();
    for path in &p.paths {
        if path.nodes.len() < if path.closed { 3 } else { 2 }
            || path.nodes.len() > 32
            || path.nodes.iter().collect::<BTreeSet<_>>().len() != path.nodes.len()
            || path.nodes.iter().any(|i| *i as usize >= p.nodes.len())
        {
            return Err(invalid(
                "authored path indices must be distinct and in range",
            ));
        }
        for j in 0..path.nodes.len() - usize::from(!path.closed) {
            let a = path.nodes[j] as usize;
            let b = path.nodes[(j + 1) % path.nodes.len()] as usize;
            if !edge_set.insert((a.min(b), a.max(b))) {
                return Err(invalid("authored path edge repeats"));
            }
            raw.entry(a).or_default().push(b);
            raw.entry(b).or_default().push(a);
        }
    }
    if raw.len() != p.nodes.len() || raw.values().any(|ns| ns.len() > 3) {
        return Err(unsupported(
            "authored nodes must form one bounded chain or cycle with one branch",
        ));
    }
    if p.paths.len() == 2 {
        let shared = p.paths[1]
            .nodes
            .iter()
            .filter(|v| p.paths[0].nodes.contains(v))
            .copied()
            .collect::<Vec<_>>();
        if shared.len() != 1
            || (p.paths[1].nodes.first() != shared.first()
                && p.paths[1].nodes.last() != shared.first())
        {
            return Err(unsupported(
                "branch must share exactly one endpoint with the cycle",
            ));
        }
    }
    let s = &p.section;
    let controls = p
        .nodes
        .iter()
        .map(|n| {
            [
                n.width.unwrap_or(s.width),
                n.floor_width.unwrap_or(s.floor_width),
                n.depth.unwrap_or(s.depth),
            ]
        })
        .collect::<Vec<_>>();
    if !s.max_displacement.is_finite()
        || s.max_displacement <= 0.
        || !s.floor_collar.is_finite()
        || s.floor_collar <= 0.
        || !s.shoulder_collar.is_finite()
        || s.shoulder_collar <= 0.
        || !s.depth.is_finite()
        || s.depth == 0.
        || s.depth.abs() > s.max_displacement
        || s.shoulder_collar > s.width
        || controls.iter().any(|c| {
            !c.iter().all(|v| v.is_finite())
                || c[1] <= s.floor_collar
                || c[0] <= c[1]
                || s.shoulder_collar > c[0]
                || c[2] == 0.
                || c[2].signum() != s.depth.signum()
                || c[2].abs() > s.max_displacement
        })
    {
        return Err(invalid(
            "authored sections require finite positive separated widths/collars and same-sign bounded depths",
        ));
    }
    if s.wall_profile.is_empty()
        || s.wall_profile.len() > 8
        || !s.width.is_finite()
        || !s.floor_width.is_finite()
        || s.width <= s.floor_width
        || s.floor_width <= s.floor_collar
    {
        return Err(invalid(
            "authored wall profile requires 1..8 knots and a valid default section",
        ));
    }
    let mut previous = (0., 1.);
    for knot in &s.wall_profile {
        let fraction = knot.depth / s.depth;
        if !knot.offset.is_finite()
            || knot.offset <= previous.0
            || knot.offset >= s.width - s.floor_width
            || !fraction.is_finite()
            || fraction <= 0.
            || fraction >= previous.1
        {
            return Err(invalid(
                "wall knots require increasing offsets and monotone signed depths",
            ));
        }
        previous = (knot.offset, fraction);
    }
    let qs = p
        .nodes
        .iter()
        .map(|n| {
            if !n.position.iter().all(|v| v.is_finite()) || !n.radius.is_finite() || n.radius < 0. {
                return Err(invalid(
                    "authored positions and nonnegative radii must be finite",
                ));
            }
            Ok(project(n.position))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut nodes = Nodes::new();
    let mut adj = Adjacency::new();
    let mut ports = BTreeMap::new();
    let mut turns = BTreeSet::new();
    let mut junctions = BTreeSet::new();
    let mut cuts = BTreeMap::<(usize, usize), f64>::new();
    let mut next = 1u64;
    for (&i, ns) in &raw {
        let n = &p.nodes[i];
        if n.radius == 0. {
            let id = VertexId(next);
            next += 1;
            nodes.insert(id, (qs[i], controls[i]));
            for b in ns {
                ports.insert((i, *b), id);
            }
            if ns.len() == 3 {
                junctions.insert(id);
            }
            continue;
        }
        if ns.len() != 2 {
            return Err(unsupported(
                "positive turn radius requires a degree-two node",
            ));
        }
        let a = ns[0];
        let b = ns[1];
        let incoming = unit(sub(qs[i], qs[a]))?;
        let outgoing = unit(sub(qs[b], qs[i]))?;
        let angle =
            cross2(incoming, outgoing).atan2(incoming[0] * outgoing[0] + incoming[1] * outgoing[1]);
        if angle.abs() < 1e-8 || angle.abs() > std::f64::consts::PI - 0.35 {
            return Err(unsupported("radius requires a nonstraight bounded turn"));
        }
        let cut = n.radius * (angle.abs() * 0.5).tan();
        cuts.insert((i, a), cut);
        cuts.insert((i, b), cut);
        let start = std::array::from_fn(|k| qs[i][k] - incoming[k] * cut);
        let center = [
            start[0] - incoming[1] * n.radius * angle.signum(),
            start[1] + incoming[0] * n.radius * angle.signum(),
        ];
        let radial = sub(start, center);
        let mut ids = Vec::new();
        for j in 0..=p.turn_segments {
            let t = angle * f64::from(j) / f64::from(p.turn_segments);
            let (c, s) = (t.cos(), t.sin());
            let q = [
                center[0] + radial[0] * c - radial[1] * s,
                center[1] + radial[0] * s + radial[1] * c,
            ];
            let id = VertexId(next);
            next += 1;
            nodes.insert(id, (q, controls[i]));
            turns.insert(id);
            ids.push(id);
        }
        ports.insert((i, a), ids[0]);
        ports.insert((i, b), *ids.last().unwrap());
        for pair in ids.windows(2) {
            adj.entry(pair[0]).or_default().push(pair[1]);
            adj.entry(pair[1]).or_default().push(pair[0]);
        }
    }
    for (a, b) in edge_set {
        let length = sub(qs[a], qs[b])[0].hypot(sub(qs[a], qs[b])[1]);
        if cuts.get(&(a, b)).unwrap_or(&0.) + cuts.get(&(b, a)).unwrap_or(&0.) >= length {
            return Err(unsupported("adjacent turn radii consume the authored run"));
        }
        let x = ports[&(a, b)];
        let y = ports[&(b, a)];
        unit(sub(nodes[&x].0, nodes[&y].0))?;
        adj.entry(x).or_default().push(y);
        adj.entry(y).or_default().push(x);
    }
    if nodes.len() > 128 {
        return Err(unsupported("sampled authored graph exceeds 128 nodes"));
    }
    for (v, ns) in &mut adj {
        let q = nodes[v].0;
        ns.sort_by(|a, b| {
            let a = sub(nodes[a].0, q);
            let b = sub(nodes[b].0, q);
            a[1].atan2(a[0]).total_cmp(&b[1].atan2(b[0]))
        });
    }
    Ok((nodes, adj, turns, junctions))
}

fn positive(points: &[Point], poly: &[usize]) -> bool {
    let span = poly
        .iter()
        .flat_map(|a| {
            poly.iter().map(move |b| {
                let d = sub(points[*a].q, points[*b].q);
                d[0] * d[0] + d[1] * d[1]
            })
        })
        .fold(0., f64::max);
    (0..poly.len()).all(|i| {
        area(
            points[poly[i]].q,
            points[poly[(i + 1) % poly.len()]].q,
            points[poly[(i + 2) % poly.len()]].q,
        ) > span * 1e-12
    })
}

pub(super) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    p: &Params,
    project_world: &impl Fn([f64; 3]) -> [f64; 2],
    project_source: &impl Fn(VertexId) -> [f64; 2],
) -> Result<(OperationPlan, BTreeMap<VertexId, [f64; 3]>), ModelError> {
    let (nodes, adj, turn_nodes, junction_nodes) = graph(p, project_world)?;
    let parent = &source.faces[&faces[0]];
    let mut uses = BTreeMap::<[VertexId; 2], Vec<(VertexId, VertexId)>>::new();
    let mut old = BTreeSet::new();
    for id in faces {
        let f = &source.faces[id];
        old.extend(f.vertices.iter().copied());
        for (a, b) in f.boundary_corner_pairs()? {
            uses.entry(key([f.vertices[a], f.vertices[b]]))
                .or_default()
                .push((f.vertices[a], f.vertices[b]));
        }
    }
    let mut boundary_edges = BTreeMap::new();
    for u in uses.values() {
        if u.len() > 2 || (u.len() == 2 && u[0] != (u[1].1, u[1].0)) {
            return Err(unsupported("authored source must be oriented"));
        }
        if u.len() == 1 && boundary_edges.insert(u[0].0, u[0].1).is_some() {
            return Err(unsupported("authored source perimeter branches"));
        }
    }
    if boundary_edges.is_empty() {
        return Err(unsupported("authored source requires a disk perimeter"));
    }
    let start = *boundary_edges.keys().next().unwrap();
    let mut boundary = vec![];
    let mut current = start;
    loop {
        boundary.push(current);
        current = boundary_edges
            .remove(&current)
            .ok_or_else(|| unsupported("source perimeter is open"))?;
        if current == start {
            break;
        }
        if boundary.len() > 256 {
            return Err(unsupported("source perimeter budget exceeded"));
        }
    }
    if !boundary_edges.is_empty()
        || !boundary.len().is_multiple_of(2)
        || old.len() as isize - uses.len() as isize + faces.len() as isize != 1
    {
        return Err(unsupported(
            "authored source selection must be one disk with even perimeter",
        ));
    }
    let project = project_source;
    // The shoulder template uses alternating coarse corners and exact edge midpoint stations.
    // Rotate parity if needed; a bent odd station cannot be silently discarded.
    let good = |ring: &[VertexId]| {
        (0..ring.len()).step_by(2).all(|i| {
            let a = project(ring[i]);
            let b = project(ring[(i + 2) % ring.len()]);
            let m = project(ring[(i + 1) % ring.len()]);
            let target = mix(a, b, 0.5);
            sub(m, target)[0].hypot(sub(m, target)[1]) <= sub(a, b)[0].hypot(sub(a, b)[1]) * 2e-6
        })
    };
    if !good(&boundary) {
        boundary.rotate_left(1);
        if !good(&boundary) {
            return Err(unsupported(
                "source perimeter requires alternating represented midpoint stations",
            ));
        }
    }
    let s = &p.section;
    let mut bands = vec![
        (0., 1., "floor_collar".to_string()),
        (1., 1., "profile_0".to_string()),
    ];
    for (i, k) in s.wall_profile.iter().enumerate() {
        bands.push((
            1. + k.offset / (s.width - s.floor_width),
            k.depth / s.depth,
            format!("profile_{}", i + 1),
        ));
    }
    bands.push((2., 0., format!("profile_{}", s.wall_profile.len() + 1)));
    bands.push((3., 0., "shoulder_collar".into()));
    let mut shapes = Vec::new();
    for (t, z, _) in &bands {
        let local = nodes
            .iter()
            .map(|(id, (q, c))| {
                let width = if *t <= 1. {
                    c[1] - (1. - t) * s.floor_collar
                } else if *t <= 2. {
                    c[1] + (t - 1.) * (c[0] - c[1])
                } else {
                    c[0] + s.shoulder_collar
                };
                (*id, (*q, [width, width, z * c[2]]))
            })
            .collect();
        shapes.push(contour::shape(&local, &adj)?);
    }
    let base = &shapes[0];
    if shapes.iter().any(|shape| {
        shape
            .cells
            .iter()
            .any(|(poly, _)| !positive(&shape.points, poly))
    }) {
        return Err(unsupported(
            "authored offset produces a collapsed, concave or reversing local run",
        ));
    }
    // Positive local cells alone do not exclude a distant arm crossing or a
    // concave pocket pinching shut. Audit each nested footprint independently.
    for shape in &shapes {
        for i in 0..shape.cells.len() {
            let a = shape.cells[i]
                .0
                .iter()
                .map(|j| shape.points[*j].q)
                .collect::<Vec<_>>();
            for j in 0..i {
                let b = shape.cells[j]
                    .0
                    .iter()
                    .map(|k| shape.points[*k].q)
                    .collect::<Vec<_>>();
                let overlap = (1..b.len() - 1)
                    .map(|k| polygon_area(&clip(a.clone(), [b[0], b[k], b[k + 1]])))
                    .sum::<f64>();
                if overlap > polygon_area(&a).min(polygon_area(&b)) * 1e-12 {
                    return Err(unsupported("authored profile footprints overlap or cross"));
                }
            }
        }
    }
    let mut mesh = source.clone();
    for id in faces {
        mesh.faces.remove(id);
        mesh.game_attributes.uv1.remove(id);
        mesh.game_attributes.colors.remove(id);
    }
    let bound = boundary.iter().copied().collect::<BTreeSet<_>>();
    mesh.vertices
        .retain(|v, _| !old.contains(v) || bound.contains(v));
    // Old interior graph edges are removed before publication; unselected geometry stays exact.
    mesh.edges.retain(|_, e| {
        !uses.contains_key(&key(e.vertices))
            || bound.contains(&e.vertices[0]) && bound.contains(&e.vertices[1])
    });
    let scale = boundary
        .iter()
        .flat_map(|a| {
            boundary.iter().map(move |b| {
                let d = sub(project(*a), project(*b));
                d[0].hypot(d[1])
            })
        })
        .fold(0., f64::max);
    let precise = std::cell::RefCell::new(BTreeMap::new());
    let mut generated = Vec::new();
    let mut add = |m: &mut PolyMesh, point: &Point| {
        let target = [point.q[0], point.q[1], point.z];
        let position = boundary_extrude::represented(target, scale).map_err(|e| {
            unsupported(format!("authored placement {target:?} scale {scale}: {e}"))
        })?;
        if f64::from(position[2]).abs() > s.max_displacement {
            return Err(unsupported(
                "represented authored depth exceeds displacement bound",
            ));
        }
        let id = add_vertex(m, position)?;
        precise.borrow_mut().insert(id, target);
        generated.push((id, point.q));
        Ok(id)
    };
    let vertices = base
        .points
        .iter()
        .map(|q| add(&mut mesh, q))
        .collect::<Result<Vec<_>, ModelError>>()?;
    let mut mids = BTreeMap::<(usize, usize), VertexId>::new();
    let mut quads = Vec::<([VertexId; 4], String)>::new();
    // Split each edge-owned half-strip longitudinally. Only centerline and
    // outer-rail midpoints are necessary; internal station spokes stay whole.
    for (poly, role) in &base.cells {
        let mut midpoint = |a: usize, b: usize| -> Result<VertexId, ModelError> {
            let pair = (a.min(b), a.max(b));
            if let Some(v) = mids.get(&pair) {
                return Ok(*v);
            }
            let v = add(
                &mut mesh,
                &Point {
                    q: mix(base.points[a].q, base.points[b].q, 0.5),
                    z: (base.points[a].z + base.points[b].z) * 0.5,
                },
            )?;
            mids.insert(pair, v);
            Ok(v)
        };
        if poly.len() == 3 {
            let m = midpoint(poly[1], poly[2])?;
            quads.push((
                [vertices[poly[0]], vertices[poly[1]], m, vertices[poly[2]]],
                role.clone(),
            ));
        } else {
            let i = (0..4)
                .find(|i| poly[*i] < nodes.len() && poly[(*i + 1) % 4] < nodes.len())
                .ok_or_else(|| unsupported("missing authored centerline cell edge"))?;
            let [a, b, c, d] = std::array::from_fn(|j| poly[(i + j) % 4]);
            let center = midpoint(a, b)?;
            let rail = midpoint(c, d)?;
            quads.push(([vertices[a], center, rail, vertices[d]], role.clone()));
            quads.push(([center, vertices[b], vertices[c], rail], role.clone()));
        }
    }
    let mut rings = Vec::new();
    rings.push(
        base.boundaries
            .iter()
            .map(|ring| {
                let mut out = Vec::new();
                for i in 0..ring.len() {
                    let a = ring[i];
                    let b = ring[(i + 1) % ring.len()];
                    out.extend([vertices[a], mids[&(a.min(b), a.max(b))]]);
                }
                out
            })
            .collect::<Vec<_>>(),
    );
    for shape in shapes.iter().skip(1) {
        let mut shape_rings = Vec::new();
        for ring in &shape.boundaries {
            let mut out = Vec::new();
            for i in 0..ring.len() {
                let a = &shape.points[ring[i]];
                let b = &shape.points[ring[(i + 1) % ring.len()]];
                out.push(add(&mut mesh, a)?);
                out.push(add(
                    &mut mesh,
                    &Point {
                        q: mix(a.q, b.q, 0.5),
                        z: (a.z + b.z) * 0.5,
                    },
                )?);
            }
            shape_rings.push(out);
        }
        rings.push(shape_rings);
    }
    let mut role_quads = Vec::new();
    for (q, r) in quads {
        role_quads.push((q, "floor".to_string(), Some(r)));
    }
    for k in 0..rings.len() - 1 {
        for l in 0..rings[k].len() {
            let a = &rings[k][l];
            let b = &rings[k + 1][l];
            if a.len() != b.len() {
                return Err(unsupported(
                    "authored profile contour topology changed between sections",
                ));
            }
            for i in 0..a.len() {
                let j = (i + 1) % a.len();
                let (role, extra) = if k == 0 {
                    ("floor", Some("floor_collar".to_string()))
                } else if k == rings.len() - 2 {
                    ("shoulders", Some("shoulder_collar".to_string()))
                } else {
                    ("walls", Some(format!("profile_{}", k - 1)))
                };
                role_quads.push(([a[i], b[i], b[j], a[j]], role.into(), extra));
            }
        }
    }
    let last = rings.last().unwrap();
    let positions = mesh
        .vertices
        .keys()
        .map(|v| {
            (
                *v,
                precise.borrow().get(v).copied().unwrap_or_else(|| {
                    let q = project_source(*v);
                    [q[0], q[1], 0.]
                }),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let chart = |v: VertexId| [positions[&v][0], positions[&v][1]];
    let signed = |ring: &[VertexId]| {
        (0..ring.len())
            .map(|i| cross2(chart(ring[i]), chart(ring[(i + 1) % ring.len()])))
            .sum::<f64>()
    };
    let exterior = last.iter().filter(|r| signed(r) > 0.).collect::<Vec<_>>();
    if exterior.len() != 1 {
        return Err(unsupported(
            "authored network requires one exterior contour",
        ));
    }
    let shoulder = shoulder::shoulder_quads(&mut mesh, &boundary, exterior[0], &chart, &mut add)?;
    for q in shoulder {
        role_quads.push((q, "shoulders".into(), Some("shoulder_transition".into())));
    }
    // A circuit's zero-depth interior is remeshed, with the same shared midpoint rule.
    for ring in last.iter().filter(|r| signed(r) < 0.) {
        let mut coarse = (0..ring.len())
            .step_by(2)
            .map(|i| ring[i])
            .collect::<Vec<_>>();
        coarse.reverse();
        let qs = coarse.iter().map(|v| chart(*v)).collect::<Vec<_>>();
        let mut middle = BTreeMap::new();
        for i in (0..ring.len()).step_by(2) {
            middle.insert(
                key([ring[i], ring[(i + 2) % ring.len()]]),
                ring[(i + 1) % ring.len()],
            );
        }
        if let Some(center) = shoulder::kernel_center(&qs, &qs) {
            let c = add(&mut mesh, &Point { q: center, z: 0. })?;
            for i in 0..coarse.len() {
                let a = coarse[i];
                let b = coarse[(i + 1) % coarse.len()];
                let d = coarse[(i + coarse.len() - 1) % coarse.len()];
                role_quads.push((
                    [a, middle[&key([a, b])], c, middle[&key([d, a])]],
                    "shoulders".into(),
                    Some("shoulder_transition".into()),
                ));
            }
            continue;
        }
        let ps = qs
            .iter()
            .map(|q| [q[0] as f32, q[1] as f32])
            .collect::<Vec<_>>();
        let ranges = std::iter::once(0..ps.len()).collect::<Vec<_>>();
        let mut tris = profile::triangulate_boundaries(&ps, &ranges, 1.)?;
        shoulder::improve_triangulation(&qs, &mut tris);
        for tri in tris {
            let vs = tri.map(|i| coarse[i]);
            let c = add(
                &mut mesh,
                &Point {
                    q: std::array::from_fn(|k| {
                        (qs[tri[0]][k] + qs[tri[1]][k]) * 0.375 + qs[tri[2]][k] * 0.25
                    }),
                    z: 0.,
                },
            )?;
            for j in 0..3 {
                let a = vs[j];
                let b = vs[(j + 1) % 3];
                if let std::collections::btree_map::Entry::Vacant(e) = middle.entry(key([a, b])) {
                    e.insert(add(
                        &mut mesh,
                        &Point {
                            q: mix(qs[tri[j]], qs[tri[(j + 1) % 3]], 0.5),
                            z: 0.,
                        },
                    )?);
                }
            }
            for j in 0..3 {
                role_quads.push((
                    [
                        vs[j],
                        middle[&key([vs[j], vs[(j + 1) % 3]])],
                        c,
                        middle[&key([vs[(j + 2) % 3], vs[j]])],
                    ],
                    "shoulders".into(),
                    Some("shoulder_transition".into()),
                ));
            }
        }
    }
    if role_quads.len() > 8192 || mesh.vertices.len() > 32768 {
        return Err(unsupported("authored generated topology budget exceeded"));
    }
    let precise = precise.into_inner();
    let mut fields = quad_profile_graph::Fields::source(source, faces, parent)?;
    fields.sample(source, faces, &project, generated)?;
    let mut roles = [
        "faces",
        "floor",
        "walls",
        "shoulders",
        "runs",
        "caps",
        "junctions",
        "turns",
        "floor_collar",
        "shoulder_collar",
        "shoulder_transition",
    ]
    .into_iter()
    .map(|s| (s.to_string(), vec![]))
    .collect::<BTreeMap<_, Vec<FaceId>>>();
    for (q, role, extra) in role_quads {
        let id =
            quad_profile_graph::append_face(&mut mesh, q, parent, &fields, &precise, [0., 0., 1.])?;
        roles.get_mut("faces").unwrap().push(id);
        roles.entry(role).or_default().push(id);
        if let Some(extra) = extra {
            roles.entry(extra).or_default().push(id);
        }
    }
    let ids = roles["faces"].clone();
    // Maximize the minimum ideal and represented triangle altitude before
    // enforcing the unchanged global feature bound.
    for id in &ids {
        let mut best = None;
        for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
            mesh.faces.get_mut(id).unwrap().quad_diagonal = Some(diagonal);
            if quad_chain_bevel::audit_face(&mesh, *id, &precise, [0., 0., 1.]).is_err() {
                continue;
            }
            let face = &mesh.faces[id];
            let mut feature = f64::INFINITY;
            for tri in face_triangles(&mesh, face)? {
                for ideal in [true, false] {
                    let p = tri.map(|i| {
                        let v = face.vertices[i];
                        if ideal {
                            precise
                                .get(&v)
                                .copied()
                                .unwrap_or(mesh.vertices[&v].map(f64::from))
                        } else {
                            mesh.vertices[&v].map(f64::from)
                        }
                    });
                    let n = cross(minus(p[1], p[0]), minus(p[2], p[0]));
                    for k in 0..3 {
                        let d = minus(p[(k + 1) % 3], p[k]);
                        feature = feature.min((dot(n, n) / dot(d, d)).sqrt());
                    }
                }
            }
            if best.as_ref().is_none_or(|(_, score)| feature > *score) {
                best = Some((diagonal, feature));
            }
        }
        let (diagonal, _) = best.ok_or_else(|| {
            unsupported("authored quad has no well-conditioned represented diagonal")
        })?;
        mesh.faces.get_mut(id).unwrap().quad_diagonal = Some(diagonal);
    }
    // This chart is an unpublished topology plan. The lifting stage carries
    // these authored f64 targets through source sampling and enforces the full
    // represented-coordinate/shortest-feature bound on the published surface.
    rebuild_edges(&mut mesh)?;
    let mut plan = detail_plan::finish(
        source,
        mesh,
        roles,
        ids.iter().map(|id| (*id, faces.to_vec())).collect(),
    )?;
    let center = nodes
        .keys()
        .enumerate()
        .map(|(i, v)| (*v, vertices[i]))
        .collect::<BTreeMap<_, _>>();
    plan.vertex_roles
        .insert("path_samples".into(), center.values().copied().collect());
    plan.vertex_roles.insert(
        "turns".into(),
        turn_nodes.iter().map(|v| center[v]).collect(),
    );
    plan.vertex_roles.insert(
        "junctions".into(),
        junction_nodes.iter().map(|v| center[v]).collect(),
    );
    let mut center_pairs = BTreeSet::new();
    let mut center_vertices = BTreeSet::new();
    for (a, ns) in &adj {
        for b in ns {
            if a > b {
                continue;
            }
            let ai = nodes.keys().position(|v| v == a).unwrap();
            let bi = nodes.keys().position(|v| v == b).unwrap();
            let m = mids[&(ai.min(bi), ai.max(bi))];
            center_pairs.extend([key([center[a], m]), key([m, center[b]])]);
            center_vertices.extend([center[a], m, center[b]]);
        }
    }
    plan.vertex_roles
        .insert("centerline".into(), center_vertices.into_iter().collect());
    boundary_extrude::install_edge_role(&mut plan, "centerline", &center_pairs);
    for (k, (_, _, name)) in bands.iter().enumerate() {
        let pairs = rings[k]
            .iter()
            .flat_map(|r| (0..r.len()).map(|i| key([r[i], r[(i + 1) % r.len()]])))
            .collect();
        plan.vertex_roles
            .insert(name.clone(), rings[k].iter().flatten().copied().collect());
        boundary_extrude::install_edge_role(&mut plan, name, &pairs);
    }
    plan.vertex_roles
        .insert("boundary".into(), boundary.clone());
    let pairs = (0..boundary.len())
        .map(|i| key([boundary[i], boundary[(i + 1) % boundary.len()]]))
        .collect();
    boundary_extrude::install_edge_role(&mut plan, "boundary", &pairs);
    for role in ["turns", "junctions"] {
        let vs = &plan.vertex_roles[role];
        let fs = plan.output_roles["floor"]
            .iter()
            .filter(|id| {
                plan.topology.faces[id]
                    .vertices
                    .iter()
                    .any(|v| vs.contains(v))
            })
            .copied()
            .collect();
        plan.output_roles.insert(role.into(), fs);
    }
    Ok((plan, precise))
}
