//! Mirror one open half-component and weld its exact center-plane boundary.
//! The source seam is reused by identity, never by a distance/epsilon quotient.
use super::*;
type Point = [f64; 3];
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}
impl Axis {
    fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Positive,
    Negative,
}
impl Side {
    fn sign(self) -> f64 {
        match self {
            Self::Positive => 1.,
            Self::Negative => -1.,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub axis: Axis,
    pub offset: f64,
    pub side: Side,
}
fn norm(p: Point) -> f64 {
    p[0].hypot(p[1]).hypot(p[2])
}
fn minus(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}
fn component(source: &PolyMesh, faces: &BTreeSet<FaceId>) -> PolyMesh {
    let mut mesh = source.clone();
    mesh.faces.retain(|id, _| faces.contains(id));
    mesh.game_attributes.uv1.retain(|id, _| faces.contains(id));
    mesh.game_attributes
        .colors
        .retain(|id, _| faces.contains(id));
    prune(&mut mesh);
    mesh.edges
        .retain(|_, edge| edge.vertices.iter().all(|v| mesh.vertices.contains_key(v)));
    mesh
}
fn source_bounds(source: &PolyMesh) -> Result<(), ModelError> {
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "mirror weld source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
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
        return Err(unsupported(
            "mirror weld source exceeds 16384 derived triangles",
        ));
    }
    Ok(())
}
fn closed_seam(mesh: &PolyMesh, seam: &[EdgeId]) -> Result<BTreeSet<VertexId>, ModelError> {
    let incidence = game::counts(mesh)?;
    let boundary = mesh
        .edges
        .iter()
        .filter(|(_, e)| incidence[&key(e.vertices)] == 1)
        .map(|(&id, _)| id)
        .collect::<BTreeSet<_>>();
    if seam.iter().copied().collect::<BTreeSet<_>>() != boundary {
        return Err(invalid(
            "mirror weld seam must contain every boundary edge of the selected component exactly once",
        ));
    }
    let mut graph = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
    for id in seam {
        let edge = mesh
            .edges
            .get(id)
            .ok_or_else(|| invalid("missing mirror weld seam edge"))?;
        graph
            .entry(edge.vertices[0])
            .or_default()
            .insert(edge.vertices[1]);
        graph
            .entry(edge.vertices[1])
            .or_default()
            .insert(edge.vertices[0]);
    }
    if graph.len() != seam.len() || graph.values().any(|neighbors| neighbors.len() != 2) {
        return Err(invalid(
            "mirror weld seam must be one simple closed boundary cycle",
        ));
    }
    let start = *graph.first_key_value().unwrap().0;
    let mut reached = BTreeSet::from([start]);
    let mut pending = vec![start];
    while let Some(vertex) = pending.pop() {
        for next in &graph[&vertex] {
            if reached.insert(*next) {
                pending.push(*next);
            }
        }
    }
    if reached.len() != graph.len() {
        return Err(invalid("mirror weld seam has disconnected cycles"));
    }
    Ok(reached)
}
fn one_component(mesh: &PolyMesh) -> Result<(), ModelError> {
    // Face incidence is the component domain. Vertex-only contacts do not join
    // components; the separate manifold audit also rejects disconnected fans.
    let mut owners = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for (&id, face) in &mesh.faces {
        for (a, b) in face.boundary_corner_pairs()? {
            owners
                .entry(key([face.vertices[a], face.vertices[b]]))
                .or_default()
                .push(id);
        }
    }
    let mut adjacency = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for incident in owners.values() {
        if let [a, b] = incident.as_slice() {
            adjacency.entry(*a).or_default().push(*b);
            adjacency.entry(*b).or_default().push(*a);
        }
    }
    let start = *mesh.faces.first_key_value().unwrap().0;
    let mut reached = BTreeSet::from([start]);
    let mut pending = vec![start];
    while let Some(face) = pending.pop() {
        for next in adjacency.get(&face).into_iter().flatten() {
            if reached.insert(*next) {
                pending.push(*next);
            }
        }
    }
    if reached.len() != mesh.faces.len() {
        return Err(invalid(
            "mirror weld requires exactly one complete source component",
        ));
    }
    Ok(())
}

fn features(mesh: &PolyMesh) -> Result<BTreeMap<VertexId, f64>, ModelError> {
    let mut result = BTreeMap::<VertexId, f64>::new();
    for face in mesh.faces.values() {
        for tri in face_triangles(mesh, face)? {
            let vertices = tri.map(|k| face.vertices[k]);
            let points = vertices.map(|v| mesh.vertices[&v].map(f64::from));
            let edges = [
                norm(minus(points[1], points[0])),
                norm(minus(points[2], points[1])),
                norm(minus(points[0], points[2])),
            ];
            let longest = edges.iter().copied().fold(0., f64::max);
            let altitude = norm(cross(
                minus(points[1], points[0]),
                minus(points[2], points[0]),
            )) / longest;
            let feature = edges.into_iter().fold(altitude, f64::min);
            if !feature.is_finite() || feature <= 0. {
                return Err(unsupported(
                    "mirror weld has a collapsed local triangle feature",
                ));
            }
            for vertex in vertices {
                result
                    .entry(vertex)
                    .and_modify(|old| *old = old.min(feature))
                    .or_insert(feature);
            }
        }
    }
    Ok(result)
}
fn precision(
    source: Point,
    target: Point,
    actual: [f32; 3],
    offset: f64,
    feature: f64,
) -> Result<(), ModelError> {
    let motion = norm(minus(target, source));
    let dimension = feature.min(motion);
    if !dimension.is_finite()
        || dimension <= 0.
        || source
            .into_iter()
            .chain(target)
            .chain([offset])
            .any(|v| !v.is_finite() || v.abs() > dimension * 1e8)
        || (0..3).any(|k| {
            !actual[k].is_finite() || (f64::from(actual[k]) - target[k]).abs() > dimension * 2e-6
        })
        || source == actual.map(f64::from)
    {
        return Err(unsupported(
            "mirror weld reflection loses its physical feature or exceeds local precision bounds",
        ));
    }
    Ok(())
}
fn orientation(
    mesh: &PolyMesh,
    targets: &BTreeMap<VertexId, Point>,
    mirrored: &[FaceId],
) -> Result<(), ModelError> {
    for id in mirrored {
        let face = &mesh.faces[id];
        for tri in face_triangles(mesh, face)? {
            let ids = tri.map(|k| face.vertices[k]);
            let actual = ids.map(|v| mesh.vertices[&v].map(f64::from));
            let expected = ids.map(|v| {
                targets
                    .get(&v)
                    .copied()
                    .unwrap_or_else(|| mesh.vertices[&v].map(f64::from))
            });
            if dot(
                cross(minus(actual[1], actual[0]), minus(actual[2], actual[0])),
                cross(
                    minus(expected[1], expected[0]),
                    minus(expected[2], expected[0]),
                ),
            ) <= 0.
            {
                return Err(unsupported(
                    "mirror weld reflection inverts or collapses an authored triangle",
                ));
            }
        }
    }
    Ok(())
}
pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    seam: &[EdgeId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    source_bounds(source)?;
    if faces.is_empty()
        || faces.len() > 4096
        || !(3..=64).contains(&seam.len())
        || seam.iter().collect::<BTreeSet<_>>().len() != seam.len()
        || !params.offset.is_finite()
    {
        return Err(invalid(
            "mirror weld requires 1..4096 source faces, 3..64 distinct seam edges and a finite plane",
        ));
    }
    validate(source)?;
    let (selected, vertices) = repetition::complete_selection(source, faces)?;
    if selected.iter().any(|id| {
        let f = &source.faces[id];
        !f.hole_starts.is_empty() || !(3..=64).contains(&f.vertices.len())
    }) {
        return Err(unsupported(
            "mirror weld selected faces require 3..64 corners without holes",
        ));
    }
    let half = component(source, &selected);
    one_component(&half)?;
    merge_vertices::manifold(&half)
        .map_err(|error| unsupported(format!("mirror weld source manifold: {error}")))?;
    let seam_vertices = closed_seam(&half, seam)?;
    let axis = params.axis.index();
    for vertex in &vertices {
        let coordinate = f64::from(source.vertices[vertex][axis]);
        let off_plane_seam = seam_vertices.contains(vertex) && coordinate != params.offset;
        let wrong_side = !seam_vertices.contains(vertex)
            && (coordinate - params.offset) * params.side.sign() <= 0.;
        if off_plane_seam || wrong_side {
            return Err(invalid(
                "mirror weld seam must lie exactly on the plane and every other vertex strictly on the retained side",
            ));
        }
    }
    if selected.iter().any(|id| {
        source.faces[id]
            .vertices
            .iter()
            .all(|v| seam_vertices.contains(v))
    }) {
        return Err(unsupported(
            "mirror weld cannot duplicate a face on its plane",
        ));
    }
    let seam_set = seam.iter().copied().collect::<BTreeSet<_>>();
    if half.edges.iter().any(|(id, e)| {
        e.vertices.iter().all(|v| seam_vertices.contains(v)) && !seam_set.contains(id)
    }) {
        return Err(unsupported(
            "mirror weld cannot retain an interior edge on its plane",
        ));
    }
    let source_features = features(&half)?;
    let mut mesh = source.clone();
    let mut mapping = BTreeMap::new();
    let mut targets = BTreeMap::new();
    for &vertex in &vertices {
        if seam_vertices.contains(&vertex) {
            mapping.insert(vertex, vertex);
            continue;
        }
        let p = source.vertices[&vertex].map(f64::from);
        let mut target = p;
        target[axis] = 2. * params.offset - p[axis];
        let actual = target.map(|v| v as f32);
        precision(p, target, actual, params.offset, source_features[&vertex])?;
        if (f64::from(actual[axis]) - params.offset) * params.side.sign() >= 0. {
            return Err(unsupported(
                "mirror weld reflected vertex does not survive on the opposite side",
            ));
        }
        let id = add_vertex(&mut mesh, actual)?;
        mapping.insert(vertex, id);
        targets.insert(id, target);
    }
    let mut mirrored = Vec::new();
    let mut provenance = BTreeMap::new();
    for &id in &selected {
        let old = &source.faces[&id];
        let mut face = old.clone();
        face.vertices = old.vertices.iter().map(|v| mapping[v]).collect();
        face.vertices[1..].reverse();
        face.corner_uvs[1..].reverse();
        let next = FaceId(alloc(&mut mesh)?);
        mesh.faces.insert(next, face);
        if let Some(uv) = source.game_attributes.uv1.get(&id) {
            let mut uv = uv.clone();
            uv[1..].reverse();
            mesh.game_attributes.uv1.insert(next, uv);
        }
        if let Some(colors) = source.game_attributes.colors.get(&id) {
            let mut colors = colors.clone();
            colors[1..].reverse();
            mesh.game_attributes.colors.insert(next, colors);
        }
        provenance.insert(next, vec![id]);
        mirrored.push(next);
    }
    rebuild_edges(&mut mesh)?;
    let policies = half
        .edges
        .values()
        .map(|edge| {
            (
                key(edge.vertices.map(|v| mapping[&v])),
                (edge.seam, edge.crease),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut mirrored_edges = Vec::new();
    for (&id, edge) in &mut mesh.edges {
        if let Some(&(seam, crease)) = policies.get(&key(edge.vertices)) {
            edge.seam = seam;
            edge.crease = crease;
            if !source.edges.contains_key(&id) {
                mirrored_edges.push(id);
            }
        }
    }
    if mesh.faces.len() > 8192 || mesh.vertices.len() > 32768 || mesh.edges.len() > 65536 {
        return Err(unsupported(
            "mirror weld result exceeds 8192 faces, 32768 vertices or 65536 edges",
        ));
    }
    validate(&mesh)?;
    orientation(&mesh, &targets, &mirrored)?;
    let completed = selected
        .iter()
        .copied()
        .chain(mirrored.iter().copied())
        .collect::<BTreeSet<_>>();
    let whole = component(&mesh, &completed);
    merge_vertices::manifold(&whole)
        .map_err(|error| unsupported(format!("mirror weld result manifold: {error}")))?;
    if game::counts(&whole)?.values().any(|count| *count != 2) {
        return Err(unsupported("mirror weld result must be closed"));
    }
    let result_features = features(&whole)?;
    for (&old, &new) in &mapping {
        if old != new {
            precision(
                source.vertices[&old].map(f64::from),
                targets[&new],
                mesh.vertices[&new],
                params.offset,
                source_features[&old].min(result_features[&new]),
            )?;
        }
    }
    solid_orientation::certify(&whole)?;
    spatial::reject_intersections_with_positions(&mesh, &targets)?;
    let mut precise = precise::PreciseMeshV1::from(&whole);
    for (&id, &target) in &targets {
        precise.vertices.insert(id, target);
    }
    solid_orientation::certify_polygon_targets(&whole, &precise)?;
    let all = completed.iter().copied().collect();
    let roles = BTreeMap::from([
        ("faces".into(), all),
        ("original".into(), selected.iter().copied().collect()),
        ("mirrored".into(), mirrored),
    ]);
    let mut planned = game::explicit_plan(source, mesh, roles)?;
    // Opt-in publication of already validated explicit offsets preserves all
    // original/reflected signed-zero payloads on both CPU and GPU executors.
    planned.literal_positions = true;
    planned.provenance.extend(provenance);
    planned
        .vertex_roles
        .insert("seam".into(), seam_vertices.iter().copied().collect());
    planned
        .edge_roles
        .insert("seam".into(), seam_set.into_iter().collect());
    planned.edge_roles.insert("mirrored".into(), mirrored_edges);
    Ok(planned)
}
