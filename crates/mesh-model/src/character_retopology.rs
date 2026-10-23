//! Authored, boundary-preserving quad construction on an explicit sampled surface.
use super::*;
use character_topology::{ReferenceSurface, inspect_retopo_projection};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StripParameters {
    /// First source vertex in the boundary owner's winding. For an open chain
    /// this must identify its unique directed start; for a loop it chooses phase.
    pub anchor: [f32; 3],
    pub anchor_tolerance: f32,
    /// One point per ordered boundary vertex, without repeating a loop's start.
    pub frontier: Vec<[f32; 3]>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BridgeParameters {
    pub first_anchor: [f32; 3],
    pub second_anchor: [f32; 3],
    pub anchor_tolerance: f32,
    /// Cubic centerline control positions; endpoints are the source loop centers.
    pub controls: [[f32; 3]; 2],
    pub segments: u32,
}

struct Boundary {
    vertices: Vec<VertexId>,
    owners: BTreeMap<[VertexId; 2], FaceId>,
    closed: bool,
}

fn boundary(
    source: &PolyMesh,
    edges: &[EdgeId],
    anchor: [f32; 3],
    tolerance: f32,
) -> Result<Boundary, ModelError> {
    if edges.is_empty()
        || edges.len() > 256
        || edges.iter().collect::<BTreeSet<_>>().len() != edges.len()
        || !tolerance.is_finite()
        || tolerance <= 0.
        || anchor.iter().any(|v| !v.is_finite())
    {
        return Err(invalid(
            "retopology boundary requires 1..256 distinct edges and a finite anchor with positive tolerance",
        ));
    }
    let selected = edges
        .iter()
        .map(|id| {
            source
                .edges
                .get(id)
                .map(|e| key(e.vertices))
                .ok_or_else(|| invalid("missing retopology boundary edge"))
        })
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut incident = BTreeMap::<_, Vec<_>>::new();
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            let [a, b] = [f.vertices[i], f.vertices[j]];
            if selected.contains(&key([a, b])) {
                incident.entry(key([a, b])).or_default().push((id, a, b));
            }
        }
    }
    let mut next = BTreeMap::new();
    let mut previous = BTreeMap::new();
    let mut owners = BTreeMap::new();
    for pair in selected {
        let values = incident
            .get(&pair)
            .ok_or_else(|| invalid("boundary edge has no incident face"))?;
        if values.len() != 1 {
            return Err(unsupported(
                "retopology requires one incident owner per selected boundary edge",
            ));
        }
        let (owner, a, b) = values[0];
        if next.insert(a, b).is_some() || previous.insert(b, a).is_some() {
            return Err(unsupported(
                "retopology boundary branches or has mixed winding",
            ));
        }
        owners.insert(pair, owner);
    }
    let all = next
        .keys()
        .chain(previous.keys())
        .copied()
        .collect::<BTreeSet<_>>();
    let matches = all
        .iter()
        .copied()
        .filter(|v| {
            let d = sub(source.vertices[v], anchor);
            dot(d, d) <= f64::from(tolerance).powi(2)
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err(invalid(
            "retopology anchor must identify exactly one selected vertex within tolerance",
        ));
    }
    let starts = next
        .keys()
        .filter(|v| !previous.contains_key(v))
        .copied()
        .collect::<Vec<_>>();
    let closed = starts.is_empty();
    if starts.len() > 1 || (!closed && starts[0] != matches[0]) {
        return Err(invalid(
            "retopology open-chain anchor must identify its unique owner-winding start",
        ));
    }
    let start = matches[0];
    let mut vertices = vec![start];
    let mut cursor = start;
    while let Some(v) = next.remove(&cursor) {
        cursor = v;
        if cursor != start {
            vertices.push(cursor);
        }
    }
    if !next.is_empty()
        || (closed && cursor != start)
        || (!closed && cursor == start)
        || vertices.iter().copied().collect::<BTreeSet<_>>().len() != vertices.len()
        || vertices.len() != edges.len() + usize::from(!closed)
    {
        return Err(unsupported(
            "retopology requires one simple connected boundary chain or loop",
        ));
    }
    Ok(Boundary {
        vertices,
        owners,
        closed,
    })
}

fn source_budget(source: &PolyMesh) -> Result<(), ModelError> {
    if source.edges.len() > 32768 {
        return Err(unsupported("retopology exceeds 32768 source edges"));
    }
    boundary_extrude::source_budget(source)
}

/// Existing samples are immutable pins. Their tolerance uses the smallest
/// selected incident edge, so a nearby layer cannot silently move a boundary.
fn check_pins(
    source: &PolyMesh,
    vertices: &[VertexId],
    pairs: &BTreeSet<[VertexId; 2]>,
    reference: &ReferenceSurface,
) -> Result<(), ModelError> {
    for batch in vertices.chunks(1024) {
        let points = batch.iter().map(|v| source.vertices[v]).collect::<Vec<_>>();
        let report = inspect_retopo_projection(reference, &points)?;
        for (&v, sample) in batch.iter().zip(report.samples) {
            let hit = sample.unwrap();
            let scale = pairs
                .iter()
                .filter(|p| p.contains(&v))
                .map(|p| {
                    let d = sub(source.vertices[&p[0]], source.vertices[&p[1]]);
                    dot(d, d).sqrt()
                })
                .fold(f64::INFINITY, f64::min);
            let d: [f64; 3] =
                std::array::from_fn(|k| f64::from(source.vertices[&v][k]) - hit.point[k]);
            if !scale.is_finite() || scale <= 0. || dot(d, d).sqrt() > scale * 2e-6 {
                return Err(unsupported(
                    "retopology pinned boundary must already lie on the selected reference within edge-relative 2e-6 tolerance",
                ));
            }
        }
    }
    Ok(())
}

type ProjectedSamples = (Vec<[f32; 3]>, Vec<[f64; 3]>);

fn projected(
    reference: &ReferenceSurface,
    points: &[[f32; 3]],
) -> Result<ProjectedSamples, ModelError> {
    let mut positions = vec![];
    let mut precise = vec![];
    for batch in points.chunks(1024) {
        // Reuse the original hit-triangle altitude/representation audit.
        positions.extend(character_topology::project(reference, batch)?);
        precise.extend(
            inspect_retopo_projection(reference, batch)?
                .samples
                .into_iter()
                .map(|s| s.unwrap().point),
        );
    }
    Ok((positions, precise))
}

/// Check final sampled scale, not merely the unprojected guide dimensions.
fn audit_final(
    mesh: &PolyMesh,
    faces: &[FaceId],
    targets: &BTreeMap<VertexId, [f64; 3]>,
    operands: &[[f32; 3]],
) -> Result<(), ModelError> {
    let mut scale = f64::INFINITY;
    for id in faces {
        let f = &mesh.faces[id];
        for triangle in face_triangles(mesh, f)? {
            let p = triangle.map(|i| {
                targets
                    .get(&f.vertices[i])
                    .copied()
                    .unwrap_or(mesh.vertices[&f.vertices[i]].map(f64::from))
            });
            let delta = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
            let n = cross(delta(p[1], p[0]), delta(p[2], p[0]));
            let area = dot(n, n).sqrt();
            for i in 0..3 {
                let d = delta(p[i], p[(i + 1) % 3]);
                let length = dot(d, d).sqrt();
                scale = scale.min(length).min(area / length);
            }
        }
    }
    if !scale.is_finite() || scale <= 0. {
        return Err(unsupported(
            "projected retopology has unresolved triangle scale",
        ));
    }
    for &p in targets.values() {
        boundary_extrude::represented(p, scale)?;
    }
    for &p in operands {
        boundary_extrude::represented(p.map(f64::from), scale)?;
    }
    for id in faces {
        for v in &mesh.faces[id].vertices {
            boundary_extrude::represented(mesh.vertices[v].map(f64::from), scale)?;
        }
    }
    Ok(())
}

pub fn extrude_strip(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &StripParameters,
    reference: &ReferenceSurface,
) -> Result<OperationPlan, ModelError> {
    source_budget(source)?;
    let boundary = boundary(source, edges, params.anchor, params.anchor_tolerance)?;
    if params.frontier.len() != boundary.vertices.len()
        || params.frontier.iter().flatten().any(|v| !v.is_finite())
    {
        return Err(invalid(
            "retopology strip requires one finite frontier point per ordered boundary vertex",
        ));
    }
    let pairs = boundary.owners.keys().copied().collect();
    check_pins(source, &boundary.vertices, &pairs, reference)?;
    let (positions, precise) = projected(reference, &params.frontier)?;
    let mut mesh = source.clone();
    let inserted = positions
        .into_iter()
        .map(|p| add_vertex(&mut mesh, p))
        .collect::<Result<Vec<_>, _>>()?;
    let mut faces = vec![];
    let mut frontier = BTreeSet::new();
    let mut provenance = BTreeMap::new();
    for i in 0..edges.len() {
        let j = (i + 1) % boundary.vertices.len();
        let [a, b] = [boundary.vertices[i], boundary.vertices[j]];
        let owner = boundary.owners[&key([a, b])];
        let id = boundary_extrude::side(
            source,
            &mut mesh,
            owner,
            [b, a],
            [b, a, inserted[i], inserted[j]],
        )?;
        faces.push(id);
        frontier.insert(key([inserted[i], inserted[j]]));
        provenance.insert(id, vec![owner]);
    }
    boundary_extrude::mark_side_seams(&mut mesh, &faces)?;
    // Preserve existing seam/crease data even at the attached source boundary.
    for (&id, edge) in &source.edges {
        mesh.edges.insert(id, edge.clone());
    }
    audit_final(
        &mesh,
        &faces,
        &inserted.iter().copied().zip(precise).collect(),
        &params.frontier,
    )?;
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), faces.clone()), ("strip".into(), faces)]),
        provenance,
    )?;
    plan.vertex_roles.insert("source".into(), boundary.vertices);
    plan.vertex_roles.insert("projected".into(), inserted);
    boundary_extrude::install_edge_role(&mut plan, "boundary", &pairs);
    boundary_extrude::install_edge_role(&mut plan, "frontier", &frontier);
    Ok(plan)
}

/// Project a validated bounded planner's new vertices, then rebuild its literal
/// recipes with all original roles, fields and provenance retained.
fn project_plan(
    source: &PolyMesh,
    base: OperationPlan,
    new_vertices: &[VertexId],
    new_faces: &[FaceId],
    reference: &ReferenceSurface,
    projection_normal: Option<[f32; 3]>,
) -> Result<OperationPlan, ModelError> {
    let mut mesh = base.topology.clone();
    let points = new_vertices
        .iter()
        .map(|v| mesh.vertices[v])
        .collect::<Vec<_>>();
    let (positions, precise) = projected(reference, &points)?;
    for (&v, p) in new_vertices.iter().zip(positions) {
        mesh.vertices.insert(v, p);
    }
    for id in new_faces {
        let face = &mesh.faces[id];
        for triangle in face_triangles(&mesh, face)? {
            let p = triangle.map(|i| mesh.vertices[&face.vertices[i]]);
            let old = triangle.map(|i| base.topology.vertices[&face.vertices[i]]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let before = cross(sub(old[1], old[0]), sub(old[2], old[0]));
            if dot(n, before) <= 0.
                || projection_normal.is_some_and(|normal| dot(n, normal.map(f64::from)) <= 0.)
            {
                return Err(unsupported(
                    "surface projection folds or inverts a generated retopology triangle",
                ));
            }
        }
    }
    audit_final(
        &mesh,
        new_faces,
        &new_vertices.iter().copied().zip(precise).collect(),
        &points,
    )?;
    let mut result = detail_plan::finish(source, mesh, base.output_roles, base.provenance)?;
    result.vertex_roles = base.vertex_roles;
    result
        .vertex_roles
        .insert("projected".into(), new_vertices.to_vec());
    result.edge_roles = base.edge_roles;
    Ok(result)
}

pub fn bridge_loops(
    source: &PolyMesh,
    first: &[EdgeId],
    second: &[EdgeId],
    params: &BridgeParameters,
    reference: &ReferenceSurface,
) -> Result<OperationPlan, ModelError> {
    if first.len() != second.len()
        || !(3..=64).contains(&first.len())
        || !(2..=16).contains(&params.segments)
    {
        return Err(invalid(
            "retopology bridge requires equal loops of 3..64 edges and 2..16 segments",
        ));
    }
    source_budget(source)?;
    let a = boundary(source, first, params.first_anchor, params.anchor_tolerance)?;
    let b = boundary(
        source,
        second,
        params.second_anchor,
        params.anchor_tolerance,
    )?;
    if !a.closed || !b.closed || a.vertices.iter().any(|v| b.vertices.contains(v)) {
        return Err(invalid(
            "retopology bridge requires disjoint closed boundary loops",
        ));
    }
    for bound in [&a, &b] {
        check_pins(
            source,
            &bound.vertices,
            &bound.owners.keys().copied().collect(),
            reference,
        )?;
    }
    let mut base = curved_bridge::build(
        source,
        first,
        second,
        params.first_anchor,
        params.second_anchor,
        params.anchor_tolerance,
        params.controls,
        params.segments,
        1.,
        0.,
    )?;
    let inserted = base.vertex_roles["inserted"].clone();
    let faces = base.output_roles["bridge"].clone();
    base.output_roles.remove("loft");
    project_plan(source, base, &inserted, &faces, reference, None)
}

pub fn fill_patch(
    source: &PolyMesh,
    edges: &[EdgeId],
    params: &nonplanar_quad_fill::Parameters,
    reference: &ReferenceSurface,
) -> Result<OperationPlan, ModelError> {
    source_budget(source)?;
    // The existing Coons planner owns anchor resolution, matched side counts,
    // fields, topology budgets and the explicit nonfolding projection contract.
    let base = nonplanar_quad_fill::build(source, edges, params)?;
    let pins = edges
        .iter()
        .flat_map(|e| source.edges[e].vertices)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let pairs = edges
        .iter()
        .map(|e| key(source.edges[e].vertices))
        .collect();
    check_pins(source, &pins, &pairs, reference)?;
    let inserted = base.vertex_roles["interior"].clone();
    let faces = base.output_roles["fill"].clone();
    project_plan(
        source,
        base,
        &inserted,
        &faces,
        reference,
        Some(params.projection_normal),
    )
}
