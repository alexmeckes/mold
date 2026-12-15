//! Append a swept section along an exactly ordered existing boundary guide.
//! Guide vertices are read from the immutable source; no fitting or resampling.
//! Sections normalize to CCW. `surfaces.edge_I` and each `ring_I` vertex order
//! index that normalized section, including reversal of a clockwise input.
//! Generated face provenance identifies incident guide owners; generated fields
//! follow the explicit section/material policy rather than copying owner fields.
use super::*;
type Point = [f64; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Ordering {
    Open { start: VertexId },
    Closed { seam: VertexId, next: VertexId },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub ordering: Ordering,
    /// A simple implicitly closed XY section. Its offset controls guide clearance.
    pub section: Vec<[f64; 2]>,
    /// Projected local Y at the first guide station. No inferred fallback axis.
    pub initial_up: Point,
    pub twist_degrees: f64,
    pub material: u32,
}
fn norm(v: Point) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}
fn minus(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn lower(value: f64) -> Result<f32, ModelError> {
    let result = value as f32;
    if !value.is_finite() || !result.is_finite() || (value != 0. && result == 0.) {
        return Err(unsupported(
            "edge path sweep control overflows or loses a nonzero value during f32 conversion",
        ));
    }
    Ok(result)
}
fn ordered_guide(
    source: &PolyMesh,
    edges: &[EdgeId],
    ordering: &Ordering,
) -> Result<Vec<VertexId>, ModelError> {
    let mut graph = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
    for edge in edges {
        let e = source
            .edges
            .get(edge)
            .ok_or_else(|| invalid("missing edge path sweep guide edge"))?;
        graph
            .entry(e.vertices[0])
            .or_default()
            .insert(e.vertices[1]);
        graph
            .entry(e.vertices[1])
            .or_default()
            .insert(e.vertices[0]);
    }
    let closed = matches!(ordering, Ordering::Closed { .. });
    let (start, first) = match *ordering {
        Ordering::Open { start } => {
            if graph.values().any(|v| !(1..=2).contains(&v.len()))
                || graph.values().filter(|v| v.len() == 1).count() != 2
                || graph.len() != edges.len() + 1
                || graph.get(&start).map(BTreeSet::len) != Some(1)
            {
                return Err(invalid(
                    "edge path sweep open guide requires one simple chain and an endpoint start",
                ));
            }
            (start, *graph[&start].first().unwrap())
        }
        Ordering::Closed { seam, next } => {
            if graph.values().any(|v| v.len() != 2)
                || graph.len() != edges.len()
                || !graph
                    .get(&seam)
                    .is_some_and(|neighbors| neighbors.contains(&next))
            {
                return Err(invalid(
                    "edge path sweep closed guide requires one simple cycle and an adjacent seam/next pair",
                ));
            }
            (seam, next)
        }
    };
    let mut ordered = vec![start];
    let mut previous = start;
    let mut current = first;
    loop {
        if current == start {
            if !closed {
                return Err(invalid("edge path sweep open guide closes"));
            }
            break;
        }
        if ordered.contains(&current) {
            return Err(invalid("edge path sweep guide repeats a vertex"));
        }
        ordered.push(current);
        let next = graph[&current].iter().copied().find(|v| *v != previous);
        let Some(next) = next else {
            break;
        };
        previous = current;
        current = next;
    }
    if ordered.len() != graph.len() {
        return Err(invalid("edge path sweep guide is disconnected"));
    }
    Ok(ordered)
}

pub(crate) fn build(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    let closed = matches!(params.ordering, Ordering::Closed { .. });
    let limits = if closed { 3..=64 } else { 1..=63 };
    if !limits.contains(&edges.len()) || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
    {
        return Err(unsupported(
            "edge path sweep requires 1..63 distinct open or 3..64 distinct closed boundary edges",
        ));
    }
    if !(3..=32).contains(&params.section.len()) {
        return Err(unsupported("edge path sweep requires 3..32 section points"));
    }
    if params.initial_up.iter().any(|v| !v.is_finite())
        || !params.twist_degrees.is_finite()
        || params.twist_degrees.abs() > 3600.
        || (closed && params.twist_degrees % 360. != 0.)
    {
        return Err(invalid(
            "edge path sweep requires finite up and twist within +/-3600; closed twist must be full turns",
        ));
    }
    validate(source)?;
    let guide = ordered_guide(source, edges, &params.ordering)?;
    let owners = guide_owners(source, edges)?;
    let path = guide.iter().map(|v| source.vertices[v]).collect::<Vec<_>>();
    let path64 = path.iter().map(|v| v.map(f64::from)).collect::<Vec<_>>();
    if closed {
        closed_asset_pattern::validate(&path64)?;
    } else {
        authored_path::validate(&authored_path::Path {
            points: path64.clone(),
        })?;
    }
    let mut section = params.section.clone();
    closed_asset_pattern::validate(&section.iter().map(|p| [p[0], p[1], 0.]).collect::<Vec<_>>())?;
    // At a lexicographic extreme of a simple polygon the exact turn fixes winding.
    let extreme = (0..section.len())
        .min_by(|&a, &b| {
            // These coordinates are finite. Numeric comparison treats signed
            // zero as the same physical X, so Y breaks that geometric tie.
            section[a][0]
                .partial_cmp(&section[b][0])
                .unwrap()
                .then(section[a][1].partial_cmp(&section[b][1]).unwrap())
        })
        .unwrap();
    let winding = terrain_strip::orient(
        section[(extreme + section.len() - 1) % section.len()],
        section[extreme],
        section[(extreme + 1) % section.len()],
    );
    if winding == 0 {
        return Err(invalid(
            "edge path sweep section has unresolved orientation",
        ));
    }
    if winding < 0 {
        section.reverse();
    }
    let section32 = section
        .iter()
        .map(|p| Ok([lower(p[0])?, lower(p[1])?]))
        .collect::<Result<Vec<_>, ModelError>>()?;
    let up = [
        lower(params.initial_up[0])?,
        lower(params.initial_up[1])?,
        lower(params.initial_up[2])?,
    ];
    let twist = lower(params.twist_degrees)?;
    let profile = Profile {
        outer: ProfileShape::Polygon {
            points: section32.clone(),
        },
        holes: vec![],
    };
    let mut checked_section = PolyMesh::default();
    profile::append(&mut checked_section, &profile)?;
    let face = checked_section.faces.values().next().unwrap();
    if face
        .vertices
        .iter()
        .map(|v| {
            let p = checked_section.vertices[v];
            [p[0], p[1]]
        })
        .ne(section32.iter().copied())
    {
        return Err(unsupported(
            "edge path sweep section winding changes during f32 conversion",
        ));
    }
    let path_frames = sweep::path_frames(
        &path,
        params.initial_up,
        params.twist_degrees,
        closed,
        None,
        None,
        None,
    )?;
    let rows = path64
        .iter()
        .zip(&path_frames.frames)
        .map(|(center, (x, y))| {
            section
                .iter()
                .map(|p| std::array::from_fn(|k| center[k] + x[k] * p[0] + y[k] * p[1]))
                .collect::<Vec<Point>>()
        })
        .collect::<Vec<_>>();
    let mut planned = if closed {
        sweep::append_closed(source, &profile, &path, up, twist, params.material)?
    } else {
        sweep::append_open(
            source,
            &profile,
            &path,
            up,
            twist,
            None,
            None,
            None,
            params.material,
        )?
    };
    // This append emits explicit constant positions, including the unmodified
    // source vertices. Preserve their bits through either publication route.
    planned.literal_positions = true;
    // Both owned sweep adapters append the complete section's vertex map in
    // sorted old-ID order. The selected sweep retains original section IDs for
    // ring 0 and allocates every later ring in station-major section order;
    // caps/walls allocate no vertices. append_sweep_output allocates its new IDs
    // in that same order. checked_section above fixes the normalized section's
    // order, so these fresh sorted IDs identify every actual ring unambiguously.
    let generated = planned
        .topology
        .vertices
        .keys()
        .filter(|v| !source.vertices.contains_key(*v))
        .copied()
        .collect::<Vec<_>>();
    if generated.len() != guide.len() * section.len() {
        return Err(invalid(
            "edge path sweep changed guide station or section count",
        ));
    }
    let mut targets = BTreeMap::new();
    let mut rings = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let ring = generated[i * section.len()..(i + 1) * section.len()].to_vec();
        targets.extend(ring.iter().copied().zip(row.iter().copied()));
        planned
            .vertex_roles
            .insert(format!("ring_{i}"), ring.clone());
        rings.push(ring);
    }
    let base = section[0];
    let extent = section
        .iter()
        .map(|p| (p[0] - base[0]).hypot(p[1] - base[1]))
        .fold(0., f64::max)
        .max(1e-20);
    audit_targets(&planned, &targets, extent)?;
    planned.vertex_roles.insert("guide".into(), guide.clone());
    let intervals = if closed { guide.len() } else { guide.len() - 1 };
    let selected = edges
        .iter()
        .map(|id| (key(source.edges[id].vertices), *id))
        .collect::<BTreeMap<_, _>>();
    planned.edge_roles.insert(
        "guide".into(),
        (0..intervals)
            .map(|i| selected[&key([guide[i], guide[(i + 1) % guide.len()]])])
            .collect(),
    );
    let mut ring_by_vertex = BTreeMap::new();
    let mut ring_pairs = BTreeMap::new();
    let mut ring_edges = vec![vec![]; rings.len()];
    for (i, ring) in rings.iter().enumerate() {
        for v in ring {
            ring_by_vertex.insert(*v, i);
        }
        for j in 0..ring.len() {
            ring_pairs.insert(key([ring[j], ring[(j + 1) % ring.len()]]), i);
        }
    }
    for (&id, edge) in &planned.topology.edges {
        if let Some(&i) = ring_pairs.get(&key(edge.vertices)) {
            ring_edges[i].push(id);
        }
    }
    for (i, edges) in ring_edges.into_iter().enumerate() {
        planned.edge_roles.insert(format!("ring_{i}"), edges);
    }
    let mut interval_faces = vec![vec![]; intervals];
    for id in &planned.output_roles["outer_walls"] {
        let stations = planned.topology.faces[id]
            .vertices
            .iter()
            .map(|v| ring_by_vertex[v])
            .collect::<BTreeSet<_>>();
        if stations.len() != 2 {
            return Err(invalid("edge path sweep wall lost station correspondence"));
        }
        let first = *stations.first().unwrap();
        let last = *stations.last().unwrap();
        let i = if closed && first == 0 && last == guide.len() - 1 {
            last
        } else {
            first
        };
        if !stations.contains(&((i + 1) % guide.len())) {
            return Err(invalid("edge path sweep wall crosses a guide interval"));
        }
        let pair = key([guide[i], guide[(i + 1) % guide.len()]]);
        planned.provenance.insert(*id, vec![owners[&pair]]);
        interval_faces[i].push(*id);
    }
    for (i, faces) in interval_faces.into_iter().enumerate() {
        planned.output_roles.insert(format!("interval_{i}"), faces);
    }
    if !closed {
        for (role, i) in [("start_cap", 0), ("end_cap", intervals - 1)] {
            let owner = owners[&key([guide[i], guide[i + 1]])];
            for id in &planned.output_roles[role] {
                planned.provenance.insert(*id, vec![owner]);
            }
        }
    }
    planned
        .output_roles
        .insert("sweep".into(), planned.output_roles["faces"].clone());
    Ok(planned)
}
fn guide_owners(
    source: &PolyMesh,
    edges: &[EdgeId],
) -> Result<BTreeMap<[VertexId; 2], FaceId>, ModelError> {
    let selected = edges
        .iter()
        .map(|id| key(source.edges[id].vertices))
        .collect::<BTreeSet<_>>();
    let mut owners = BTreeMap::new();
    for (&id, face) in &source.faces {
        for (a, b) in face.boundary_corner_pairs()? {
            let pair = key([face.vertices[a], face.vertices[b]]);
            if selected.contains(&pair) && owners.insert(pair, id).is_some() {
                return Err(unsupported(
                    "edge path sweep guide requires boundary edges with exactly one incident face",
                ));
            }
        }
    }
    if owners.len() != selected.len() {
        return Err(invalid("edge path sweep guide has a missing incident face"));
    }
    Ok(owners)
}
fn audit_targets(
    plan: &OperationPlan,
    targets: &BTreeMap<VertexId, Point>,
    extent: f64,
) -> Result<(), ModelError> {
    for (&id, face) in &plan.topology.faces {
        if plan.source.faces.contains_key(&id) {
            continue;
        }
        for tri in face_triangles(&plan.topology, face)? {
            let p = tri.map(|i| targets[&face.vertices[i]]);
            let lengths = [
                norm(minus(p[1], p[0])),
                norm(minus(p[2], p[1])),
                norm(minus(p[0], p[2])),
            ];
            let longest = lengths.iter().copied().fold(0., f64::max);
            let altitude = norm(cross(minus(p[1], p[0]), minus(p[2], p[0]))) / longest;
            if !altitude.is_finite()
                || altitude <= 0.
                || lengths
                    .iter()
                    .any(|length| !length.is_finite() || *length <= 0.)
            {
                return Err(unsupported(
                    "edge path sweep authored target has collapsed features",
                ));
            }
        }
    }
    if !extent.is_finite() || extent <= 0. {
        return Err(unsupported("edge path sweep authored extent is unresolved"));
    }
    for (id, target) in targets {
        let actual = plan.topology.vertices[id];
        if (0..3).any(|k| {
            !target[k].is_finite()
                || target[k].abs() > extent * 1e8
                || (target[k] - f64::from(actual[k])).abs() > extent * 2e-6
        }) {
            return Err(unsupported(
                "edge path sweep authored placement exceeds local f32 precision bounds",
            ));
        }
    }
    spatial::reject_intersections_with_positions(&plan.topology, targets)
}
