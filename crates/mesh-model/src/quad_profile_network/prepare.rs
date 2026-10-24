use super::*;

pub(super) struct Prepared {
    pub(super) boundary: Vec<VertexId>,
    pub(super) retiring: BTreeSet<VertexId>,
    pub(super) parent: PolyFace,
    pub(super) origin: [f64; 3],
    pub(super) x: [f64; 3],
    pub(super) y: [f64; 3],
    pub(super) normal: [f64; 3],
    pub(super) scale: f64,
    pub(super) nodes: BTreeMap<VertexId, ([f64; 2], [f64; 3])>,
    pub(super) adj: BTreeMap<VertexId, Vec<VertexId>>,
    pub(super) mouth: Option<VertexId>,
}

pub(super) fn prepare(
    source: &PolyMesh,
    faces: &[FaceId],
    edges: &[EdgeId],
    p: &Params,
) -> Result<Prepared, ModelError> {
    if !(1..=256).contains(&faces.len())
        || !(1..=32).contains(&edges.len())
        || faces.iter().collect::<BTreeSet<_>>().len() != faces.len()
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || p.stations.len() > 33
        || !p.max_displacement.is_finite()
        || p.max_displacement <= 0.
        || p.support.len() > 8
        || p.support
            .iter()
            .any(|t| !t.is_finite() || *t <= 0. || *t >= 1.)
        || p.support.windows(2).any(|a| a[0] >= a[1])
    {
        return Err(invalid(
            "network requires distinct bounded selections and finite bounded controls",
        ));
    }
    let valid = |s: [f64; 3]| {
        s.iter().all(|x| x.is_finite())
            && s[1] > 0.
            && s[0] > s[1]
            && s[2] != 0.
            && s[2].abs() <= p.max_displacement
    };
    if !valid([p.width, p.floor_width, p.depth])
        || p.stations
            .iter()
            .any(|s| !valid([s.width, s.floor_width, s.depth]))
    {
        return Err(invalid(
            "network requires 0<floor_width<width and nonzero bounded depth",
        ));
    }
    match p.cap {
        Cap::Rounded { segments } if !(2..=8).contains(&segments) => {
            return Err(invalid("rounded cap requires 2..8 segments"));
        }
        Cap::Taper { length } if !length.is_finite() || length <= 0. => {
            return Err(invalid("taper length must be positive finite"));
        }
        _ => {}
    }
    boundary_extrude::source_budget(source)?;
    if source.edges.len() > 32768 {
        return Err(unsupported("network source edge budget exceeded"));
    }
    let parent = source
        .faces
        .get(&faces[0])
        .ok_or_else(|| invalid("missing network face"))?
        .clone();
    let normal = quad_chain_bevel::source_normal(source, faces[0])?;
    let first = source
        .edges
        .get(&edges[0])
        .ok_or_else(|| invalid("missing network edge"))?;
    let origin = source.vertices[&first.vertices[0]].map(f64::from);
    let d = std::array::from_fn(|k| f64::from(source.vertices[&first.vertices[1]][k]) - origin[k]);
    let scale = dot(d, d).sqrt();
    let x = d.map(|a| a / scale);
    let y = cross(normal, x);
    let project = |v: VertexId| {
        let d = std::array::from_fn(|k| f64::from(source.vertices[&v][k]) - origin[k]);
        [dot(d, x), dot(d, y)]
    };
    let mut quads = vec![];
    for id in faces {
        let f = source
            .faces
            .get(id)
            .ok_or_else(|| invalid("missing network patch face"))?;
        if f.vertices.len() != 4
            || !f.hole_starts.is_empty()
            || f.quad_diagonal.is_some()
            || dot(quad_chain_bevel::source_normal(source, *id)?, normal) < 1. - 1e-8
        {
            return Err(unsupported(
                "network patch requires consistently oriented ordinary planar quads",
            ));
        }
        for i in 0..4 {
            let v = f.vertices[i];
            let d = std::array::from_fn(|k| f64::from(source.vertices[&v][k]) - origin[k]);
            if dot(d, normal).abs() > scale * 2e-6
                || area(
                    project(v),
                    project(f.vertices[(i + 1) % 4]),
                    project(f.vertices[(i + 2) % 4]),
                ) <= 0.
            {
                return Err(unsupported(
                    "network patch must be planar and convex per source quad",
                ));
            }
        }
        quads.push(f.vertices.clone());
    }
    let (mut boundary, internal) = quad_junction::disk(&quads, None)?;
    if boundary.len() > 256 || !boundary.len().is_multiple_of(2) {
        return Err(unsupported(
            "network patch needs even boundary <=256 vertices",
        ));
    }
    let old = quads.iter().flatten().copied().collect::<BTreeSet<_>>();
    let bs = boundary.iter().copied().collect::<BTreeSet<_>>();
    let retiring = old.difference(&bs).copied().collect::<BTreeSet<_>>();
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| retiring.contains(v)))
        || source
            .edges
            .values()
            .any(|e| internal.contains(&key(e.vertices)) && (e.seam || e.crease != 0.))
    {
        return Err(unsupported(
            "network cannot retire attached vertices or marked edges",
        ));
    }
    let mut adj = BTreeMap::<VertexId, Vec<VertexId>>::new();
    for id in edges {
        let e = source
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing network edge"))?;
        if !internal.contains(&key(e.vertices)) {
            return Err(unsupported("network edges must lie inside selected patch"));
        }
        let [a, b] = e.vertices;
        adj.entry(a).or_default().push(b);
        adj.entry(b).or_default().push(a);
    }
    if adj.len() != edges.len() + 1 || adj.values().any(|n| n.len() > 4) {
        return Err(unsupported(
            "network requires a degree-one-through-four tree",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut stack = vec![*adj.keys().next().unwrap()];
    while let Some(v) = stack.pop() {
        if seen.insert(v) {
            stack.extend(&adj[&v]);
        }
    }
    if seen.len() != adj.len() {
        return Err(unsupported("network must be connected"));
    }
    let mut nodes = adj
        .keys()
        .map(|v| (*v, (project(*v), [p.width, p.floor_width, p.depth])))
        .collect::<BTreeMap<_, _>>();
    let mut stations = BTreeSet::new();
    for s in &p.stations {
        if !stations.insert(s.vertex) {
            return Err(invalid("duplicate network station"));
        }
        nodes
            .get_mut(&s.vertex)
            .ok_or_else(|| invalid("station must address a selected graph vertex"))?
            .1 = [s.width, s.floor_width, s.depth];
    }
    for (&v, ns) in &mut adj {
        let q = nodes[&v].0;
        ns.sort_by(|a, b| {
            let a = sub(nodes[a].0, q);
            let b = sub(nodes[b].0, q);
            a[1].atan2(a[0]).total_cmp(&b[1].atan2(b[0]))
        });
        for &b in ns.iter() {
            let d = sub(nodes[&b].0, q);
            if d[0].hypot(d[1]) < 3. * nodes[&v].1[0].max(nodes[&b].1[0]) {
                return Err(unsupported(
                    "network edges need at least three outer half-widths",
                ));
            }
        }
    }
    let mouths = adj
        .iter()
        .filter(|(v, _)| bs.contains(v))
        .map(|(v, _)| *v)
        .collect::<Vec<_>>();
    if mouths.len() > 1 || mouths.iter().any(|v| adj[v].len() != 1) {
        return Err(unsupported(
            "network permits at most one boundary leaf mouth",
        ));
    }
    let mouth = mouths.first().copied();
    if let Some(v) = mouth {
        let i = boundary.iter().position(|a| *a == v).unwrap();
        let before = boundary[(i + boundary.len() - 1) % boundary.len()];
        let after = boundary[(i + 1) % boundary.len()];
        let q = nodes[&v].0;
        let d = sub(nodes[&adj[&v][0]].0, q);
        let length = d[0].hypot(d[1]);
        let u = d.map(|a| a / length);
        let n = [-u[1], u[0]];
        let w = nodes[&v].1[0];
        let a = sub(project(before), q);
        let b = sub(project(after), q);
        if (a[0] * u[0] + a[1] * u[1]).abs() > scale * 1e-7
            || (b[0] * u[0] + b[1] * u[1]).abs() > scale * 1e-7
            || a[0] * n[0] + a[1] * n[1] <= w
            || b[0] * n[0] + b[1] * n[1] >= -w
            || source
                .faces
                .iter()
                .any(|(id, f)| !selected.contains(id) && f.vertices.contains(&v))
            || source.edges.values().any(|e| {
                (key(e.vertices) == key([before, v]) || key(e.vertices) == key([v, after]))
                    && (e.seam || e.crease != 0.)
            })
        {
            return Err(unsupported(
                "network mouth requires an unmarked true transverse sheet boundary with clearance",
            ));
        }
        let len = boundary.len();
        boundary.rotate_left((i + len - 1) % len);
        boundary.insert(2, v);
        boundary.insert(2, v);
    }
    Ok(Prepared {
        boundary,
        retiring,
        parent,
        origin,
        x,
        y,
        normal,
        scale,
        nodes,
        adj,
        mouth,
    })
}
