//! Bounded character cage editing, explicit-surface retopology and derived detail levels.
use super::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReferenceSurface {
    pub mesh: PolyMesh,
    pub faces: Vec<FaceId>,
    pub max_distance: f32,
}

/// Query only the explicitly authorized reference faces. Returned triangle indices
/// belong to this filtered reference; face IDs remain those of the original mesh.
pub fn inspect_retopo_projection(
    reference: &ReferenceSurface,
    points: &[[f32; 3]],
) -> Result<conform::ProjectionReport, ModelError> {
    let target = filtered_reference(reference)?;
    let report = conform::inspect_projection(
        &target,
        points,
        &conform::Projection::Nearest,
        reference.max_distance,
        conform::NormalPolicy::HitTriangle,
        conform::AmbiguityPolicy::Canonical,
    )?;
    if report.samples.iter().any(Option::is_none) {
        return Err(unsupported(
            "retopology point misses the selected reference within max_distance",
        ));
    }
    Ok(report)
}
pub(crate) fn filtered_reference(reference: &ReferenceSurface) -> Result<PolyMesh, ModelError> {
    boundary_extrude::source_budget(&reference.mesh)?;
    if reference.faces.is_empty() || reference.faces.len() > 1024 {
        return Err(invalid(
            "retopology reference requires 1..1024 explicit faces",
        ));
    }
    let faces = select_faces(&reference.mesh, &reference.faces)?;
    if faces.len() != reference.faces.len() {
        return Err(invalid("retopology reference faces must be distinct"));
    }
    let mut target = reference.mesh.clone();
    target.faces.retain(|id, _| faces.contains(id));
    target
        .game_attributes
        .colors
        .retain(|id, _| faces.contains(id));
    target
        .game_attributes
        .uv1
        .retain(|id, _| faces.contains(id));
    let used: BTreeSet<_> = target
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect();
    target.vertices.retain(|v, _| used.contains(v));
    rebuild_edges(&mut target)?;
    Ok(target)
}
pub(crate) fn project(
    reference: &ReferenceSurface,
    points: &[[f32; 3]],
) -> Result<Vec<[f32; 3]>, ModelError> {
    let report = inspect_retopo_projection(reference, points)?;
    let triangles = triangulate(&filtered_reference(reference)?)?;
    represented_projection(&triangles, &report)
}

/// Lazily prepared once per operation, after the same selected-face, target and
/// first-query checks as `inspect_retopo_projection`. No mutable source is retained.
pub(crate) struct ReferenceProjection<'a> {
    reference: &'a ReferenceSurface,
    prepared: Option<conform::PreparedProjection>,
}
impl<'a> ReferenceProjection<'a> {
    pub(crate) fn new(reference: &'a ReferenceSurface) -> Self {
        Self {
            reference,
            prepared: None,
        }
    }

    pub(crate) fn inspect(
        &mut self,
        points: &[[f32; 3]],
    ) -> Result<conform::ProjectionReport, ModelError> {
        let points: Vec<_> = points.iter().map(|p| p.map(f64::from)).collect();
        if self.prepared.is_none() {
            let target = filtered_reference(self.reference)?;
            validate(&target)?;
            conform::validate_projection_points(&points, self.reference.max_distance)?;
            self.prepared = Some(conform::PreparedProjection::new_validated(
                &target,
                false,
                conform::NormalPolicy::HitTriangle,
            )?);
        }
        let report = self.prepared.as_ref().unwrap().inspect(
            &points,
            &conform::Projection::Nearest,
            self.reference.max_distance,
            conform::NormalPolicy::HitTriangle,
            conform::AmbiguityPolicy::Canonical,
        )?;
        if report.samples.iter().any(Option::is_none) {
            return Err(unsupported(
                "retopology point misses the selected reference within max_distance",
            ));
        }
        Ok(report)
    }

    pub(crate) fn project(
        &mut self,
        points: &[[f32; 3]],
    ) -> Result<(Vec<[f32; 3]>, conform::ProjectionReport), ModelError> {
        let report = self.inspect(points)?;
        let positions =
            represented_projection(&self.prepared.as_ref().unwrap().triangles, &report)?;
        Ok((positions, report))
    }
}

fn represented_projection(
    triangles: &Triangulation,
    report: &conform::ProjectionReport,
) -> Result<Vec<[f32; 3]>, ModelError> {
    report
        .samples
        .iter()
        .map(|sample| {
            let hit = sample.as_ref().unwrap();
            // Audit against the actual hit triangle, including narrow altitude.
            let p = triangles.mesh.triangles[hit.triangle]
                .map(|v| triangles.mesh.positions[v as usize]);
            let lengths = [(0, 1), (1, 2), (2, 0)].map(|(i, j)| {
                let d = sub(p[i], p[j]);
                dot(d, d).sqrt()
            });
            let area = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let altitude = dot(area, area).sqrt() / lengths.iter().copied().fold(0., f64::max);
            let scale = lengths.iter().copied().fold(altitude, f64::min);
            boundary_extrude::represented(hit.point, scale)
        })
        .collect()
}

/// Rotate one unmarked shared edge across a two-quad hexagonal disk. Both
/// alternatives are explicit; seams, crease edges and incompatible fields reject.
/// Curved disks retain vertices and corner samples, but change the sampled surface.
pub fn rotate_quad_edge(
    source: &PolyMesh,
    edge: EdgeId,
    rotation: u32,
) -> Result<OperationPlan, ModelError> {
    boundary_extrude::source_budget(source)?;
    if !(1..=2).contains(&rotation) {
        return Err(invalid("quad edge rotation must be 1 or 2"));
    }
    let shared = source
        .edges
        .get(&edge)
        .ok_or_else(|| invalid("missing quad rotation edge"))?;
    if shared.seam || shared.crease != 0. {
        return Err(unsupported("quad rotation cannot remove a seam or crease"));
    }
    let owners: Vec<_> = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.boundary_corner_pairs().is_ok_and(|pairs| {
                pairs
                    .iter()
                    .any(|&(i, j)| key([f.vertices[i], f.vertices[j]]) == key(shared.vertices))
            })
        })
        .map(|(&id, _)| id)
        .collect();
    if owners.len() != 2 {
        return Err(unsupported(
            "quad rotation requires exactly two incident faces",
        ));
    }
    let a = &source.faces[&owners[0]];
    let b = &source.faces[&owners[1]];
    if [a, b]
        .iter()
        .any(|f| f.vertices.len() != 4 || !f.hole_starts.is_empty())
        || a.material != b.material
        || a.shading != b.shading
    {
        return Err(unsupported(
            "quad rotation requires two quads with equal material and shading",
        ));
    }
    let mut boundary = BTreeMap::new();
    for f in [a, b] {
        for (i, j) in f.boundary_corner_pairs()? {
            if key([f.vertices[i], f.vertices[j]]) != key(shared.vertices)
                && boundary.insert(f.vertices[i], f.vertices[j]).is_some()
            {
                return Err(unsupported("quad pair is not a hexagonal disk"));
            }
        }
    }
    if boundary.len() != 6 {
        return Err(unsupported(
            "quad pair must have six distinct boundary vertices",
        ));
    }
    let start = shared.vertices[0];
    let mut ring = vec![start];
    for _ in 0..5 {
        ring.push(
            *boundary
                .get(ring.last().unwrap())
                .ok_or_else(|| unsupported("quad pair has inconsistent winding"))?,
        );
    }
    if boundary.get(&ring[5]) != Some(&start)
        || ring.iter().copied().collect::<BTreeSet<_>>().len() != 6
        || ring[3] != shared.vertices[1]
    {
        return Err(unsupported("quad pair is not an oriented hexagonal disk"));
    }
    let s = rotation as usize;
    let rings = [
        vec![
            ring[s],
            ring[(s + 1) % 6],
            ring[(s + 2) % 6],
            ring[(s + 3) % 6],
        ],
        vec![
            ring[(s + 3) % 6],
            ring[(s + 4) % 6],
            ring[(s + 5) % 6],
            ring[s],
        ],
    ];
    let new_pair = key([ring[s], ring[(s + 3) % 6]]);
    if source.edges.values().any(|e| key(e.vertices) == new_pair) {
        return Err(unsupported(
            "rotated diagonal already exists outside the disk",
        ));
    }
    let mut mesh = source.clone();
    let mut uv = BTreeMap::new();
    let mut uv1 = BTreeMap::new();
    let mut colors = BTreeMap::new();
    let has_uv1 = source.game_attributes.uv1.contains_key(&owners[0]);
    let has_colors = source.game_attributes.colors.contains_key(&owners[0]);
    if has_uv1 != source.game_attributes.uv1.contains_key(&owners[1])
        || has_colors != source.game_attributes.colors.contains_key(&owners[1])
    {
        return Err(unsupported(
            "quad rotation requires matching optional channel membership",
        ));
    }
    for &id in &owners {
        let f = &source.faces[&id];
        for (i, &v) in f.vertices.iter().enumerate() {
            if uv
                .insert(v, f.corner_uvs[i])
                .is_some_and(|old| old != f.corner_uvs[i])
            {
                return Err(unsupported(
                    "quad rotation cannot cross a UV0 discontinuity",
                ));
            }
            if has_uv1 {
                let value = source.game_attributes.uv1[&id][i];
                if uv1.insert(v, value).is_some_and(|old| old != value) {
                    return Err(unsupported(
                        "quad rotation cannot cross a UV1 discontinuity",
                    ));
                }
            }
            if has_colors {
                let value = source.game_attributes.colors[&id][i];
                if colors.insert(v, value).is_some_and(|old| old != value) {
                    return Err(unsupported(
                        "quad rotation cannot cross a corner color discontinuity",
                    ));
                }
            }
        }
    }
    for (&id, vertices) in owners.iter().zip(rings) {
        let f = mesh.faces.get_mut(&id).unwrap();
        f.corner_uvs = vertices.iter().map(|v| uv[v]).collect();
        if has_uv1 {
            mesh.game_attributes
                .uv1
                .insert(id, vertices.iter().map(|v| uv1[v]).collect());
        }
        if has_colors {
            mesh.game_attributes
                .colors
                .insert(id, vertices.iter().map(|v| colors[v]).collect());
        }
        f.vertices = vertices;
    }
    // All corner turns and old/new triangles must agree with the patch's
    // oriented area frame. This bounds accepted curvature to one regular disk.
    let mut normal = [0.; 3];
    for face in [a, b] {
        for tri in face_triangles(source, face)? {
            let p = tri.map(|i| source.vertices[&face.vertices[i]]);
            let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            for k in 0..3 {
                normal[k] += n[k];
            }
        }
    }
    for &id in &owners {
        let f = &mesh.faces[&id];
        for i in 0..4 {
            let before = sub(
                mesh.vertices[&f.vertices[i]],
                mesh.vertices[&f.vertices[(i + 3) % 4]],
            );
            let after = sub(
                mesh.vertices[&f.vertices[(i + 1) % 4]],
                mesh.vertices[&f.vertices[i]],
            );
            let turn = cross(before, after);
            if dot(turn, normal)
                <= dot(normal, normal).sqrt()
                    * dot(before, before).sqrt()
                    * dot(after, after).sqrt()
                    * 1e-8
            {
                return Err(unsupported(
                    "quad rotation requires strictly turning, consistently oriented corners",
                ));
            }
        }
        mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        if face_triangles(&mesh, &mesh.faces[&id]).is_err() {
            mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
        }
        for tri in face_triangles(&mesh, &mesh.faces[&id])? {
            let p = tri.map(|i| mesh.vertices[&mesh.faces[&id].vertices[i]]);
            if dot(normal, cross(sub(p[1], p[0]), sub(p[2], p[0]))) <= 0. {
                return Err(unsupported("quad rotation would invert patch orientation"));
            }
        }
    }
    rebuild_edges(&mut mesh)?;
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), owners.clone())]),
        owners.iter().map(|&id| (id, owners.clone())).collect(),
    )?;
    boundary_extrude::install_edge_role(&mut plan, "rotated", &BTreeSet::from([new_pair]));
    Ok(plan)
}

/// Move a 3/5 pole pair by one explicitly selected diagonal rotation.
/// The two source endpoints are 5/4 and the destination endpoints are 3/4.
/// All affected stars must be interior quad stars; positions remain exact.
pub fn relocate_quad_poles(
    source: &PolyMesh,
    edge: EdgeId,
    rotation: u32,
    max_distance: f32,
) -> Result<OperationPlan, ModelError> {
    if !max_distance.is_finite() || max_distance <= 0. || max_distance > 1e6 {
        return Err(invalid(
            "quad pole relocation max_distance must be in (0,1e6]",
        ));
    }
    let mut plan = rotate_quad_edge(source, edge, rotation)?;
    let old = source.edges[&edge].vertices;
    let new_edge = plan.edge_roles["rotated"][0];
    let new = plan.topology.edges[&new_edge].vertices;
    let degree = |v: VertexId| -> Result<usize, ModelError> {
        let edges: Vec<_> = source
            .edges
            .values()
            .filter(|e| e.vertices.contains(&v))
            .collect();
        let faces: Vec<_> = source
            .faces
            .values()
            .filter(|f| f.vertices.contains(&v))
            .collect();
        if faces.len() != edges.len()
            || faces
                .iter()
                .any(|f| f.vertices.len() != 4 || !f.hole_starts.is_empty())
            || edges.iter().any(|e| e.seam || e.crease != 0.)
        {
            return Err(unsupported(
                "quad pole relocation requires unprotected interior quad stars",
            ));
        }
        quad_junction::disk(
            &faces.iter().map(|f| f.vertices.clone()).collect::<Vec<_>>(),
            None,
        )?;
        Ok(edges.len())
    };
    let old_degrees = [degree(old[0])?, degree(old[1])?];
    let new_degrees = [degree(new[0])?, degree(new[1])?];
    if !matches!(old_degrees, [5, 4] | [4, 5]) || !matches!(new_degrees, [3, 4] | [4, 3]) {
        return Err(unsupported(
            "quad pole relocation requires source 5/4 and destination 3/4 valences",
        ));
    }
    let previous = vec![
        old[usize::from(old_degrees[0] != 5)],
        new[usize::from(new_degrees[0] != 3)],
    ];
    let pole_3 = old[usize::from(old_degrees[0] != 4)];
    let pole_5 = new[usize::from(new_degrees[0] != 4)];
    let faces = plan.output_roles["faces"].clone();
    quad_patch_replace::audit_distance(source, &faces, &plan.topology, &faces, max_distance)?;
    plan.output_roles.insert("patch".into(), faces);
    plan.vertex_roles.insert("pole_3".into(), vec![pole_3]);
    plan.vertex_roles.insert("pole_5".into(), vec![pole_5]);
    plan.vertex_roles.insert("previous_poles".into(), previous);
    plan.edge_roles.insert("relocated".into(), vec![new_edge]);
    Ok(plan)
}

/// Existing conforming bilinear/barycentric density construction; no remesher.
pub fn subdivide_density(
    source: &PolyMesh,
    faces: &[FaceId],
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    face_subdivide::build(source, faces, segments)
}

pub fn draw_quad(
    source: &PolyMesh,
    points: [[f32; 3]; 4],
    reference: &ReferenceSurface,
    material: u32,
) -> Result<OperationPlan, ModelError> {
    boundary_extrude::source_budget(source)?;
    let positions = project(reference, &points)?;
    let mut mesh = source.clone();
    let vertices: Vec<_> = positions
        .into_iter()
        .map(|p| add_vertex(&mut mesh, p))
        .collect::<Result<_, _>>()?;
    let id = add_face(
        &mut mesh,
        vertices.clone(),
        vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        material,
    )?;
    mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    face_triangles(&mesh, &mesh.faces[&id])?;
    rebuild_edges(&mut mesh)?;
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), vec![id])]),
        BTreeMap::new(),
    )?;
    plan.vertex_roles.insert("projected".into(), vertices);
    Ok(plan)
}

/// `points` correspond to the endpoints of the owner's directed boundary edge.
/// Existing boundary positions must already lie on the selected surface.
pub fn extrude_boundary_quad(
    source: &PolyMesh,
    edge: EdgeId,
    points: [[f32; 3]; 2],
    reference: &ReferenceSurface,
) -> Result<OperationPlan, ModelError> {
    boundary_extrude::source_budget(source)?;
    let e = source
        .edges
        .get(&edge)
        .ok_or_else(|| invalid("missing retopology boundary edge"))?;
    let mut owners = vec![];
    for (&id, f) in &source.faces {
        for (i, j) in f.boundary_corner_pairs()? {
            if key([f.vertices[i], f.vertices[j]]) == key(e.vertices) {
                owners.push((id, [f.vertices[i], f.vertices[j]]));
            }
        }
    }
    if owners.len() != 1 {
        return Err(unsupported(
            "retopology extrusion requires exactly one boundary owner",
        ));
    }
    let (owner, [a, b]) = owners[0];
    let old = project(reference, &[source.vertices[&a], source.vertices[&b]])?;
    let length = dot(sub(old[0], old[1]), sub(old[0], old[1])).sqrt();
    for (v, p) in [a, b].iter().zip(old) {
        let d = sub(source.vertices[v], p);
        if dot(d, d).sqrt() > length * 2e-6 {
            return Err(unsupported(
                "retopology boundary endpoints must lie on the selected reference",
            ));
        }
    }
    let projected = project(reference, &points)?;
    let mut mesh = source.clone();
    let c = add_vertex(&mut mesh, projected[0])?;
    let d = add_vertex(&mut mesh, projected[1])?;
    let id = boundary_extrude::side(source, &mut mesh, owner, [b, a], [b, a, c, d])?;
    boundary_extrude::mark_side_seams(&mut mesh, &[id])?;
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), vec![id])]),
        BTreeMap::from([(id, vec![owner])]),
    )?;
    plan.vertex_roles.insert("projected".into(), vec![c, d]);
    boundary_extrude::install_edge_role(&mut plan, "frontier", &BTreeSet::from([key([c, d])]));
    Ok(plan)
}

pub fn relax_on_surface(
    source: &PolyMesh,
    vertices: &[VertexId],
    reference: &ReferenceSurface,
    factor: f32,
    iterations: u32,
) -> Result<OperationPlan, ModelError> {
    boundary_extrude::source_budget(source)?;
    let moving: BTreeSet<_> = vertices.iter().copied().collect();
    if vertices.is_empty()
        || vertices.len() > 256
        || moving.len() != vertices.len()
        || vertices.iter().any(|v| !source.vertices.contains_key(v))
        || !factor.is_finite()
        || factor <= 0.
        || factor > 1.
        || !(1..=32).contains(&iterations)
    {
        return Err(invalid(
            "surface relax requires 1..256 distinct vertices, factor in (0,1], iterations in 1..32",
        ));
    }
    let mut mesh = source.clone();
    for _ in 0..iterations {
        let points: Vec<_> = vertices.iter().map(|v| mesh.vertices[v]).collect();
        let report = inspect_retopo_projection(reference, &points)?;
        let mut candidates = vec![];
        for (i, &v) in vertices.iter().enumerate() {
            let neighbors: BTreeSet<_> = mesh
                .edges
                .values()
                .filter(|e| e.vertices.contains(&v))
                .flat_map(|e| e.vertices)
                .filter(|u| *u != v)
                .collect();
            if neighbors.is_empty() {
                return Err(unsupported("surface relax requires connected vertices"));
            }
            let p = mesh.vertices[&v].map(f64::from);
            let average: [f64; 3] = std::array::from_fn(|k| {
                neighbors
                    .iter()
                    .map(|u| f64::from(mesh.vertices[u][k]))
                    .sum::<f64>()
                    / neighbors.len() as f64
            });
            let delta: [f64; 3] = std::array::from_fn(|k| average[k] - p[k]);
            let n = report.samples[i].as_ref().unwrap().normal;
            let along = dot(delta, n);
            let candidate =
                std::array::from_fn(|k| p[k] + f64::from(factor) * (delta[k] - along * n[k]));
            let scale = neighbors
                .iter()
                .map(|u| {
                    let d = sub(mesh.vertices[u], mesh.vertices[&v]);
                    dot(d, d).sqrt()
                })
                .fold(f64::INFINITY, f64::min);
            candidates.push(boundary_extrude::represented(candidate, scale)?);
        }
        for (&v, p) in vertices.iter().zip(project(reference, &candidates)?) {
            mesh.vertices.insert(v, p);
        }
        for f in mesh
            .faces
            .values_mut()
            .filter(|f| f.vertices.iter().any(|v| moving.contains(v)))
        {
            if f.vertices.len() == 4 && f.hole_starts.is_empty() {
                f.quad_diagonal.get_or_insert(QuadDiagonal::ZeroTwo);
            }
        }
        validate(&mesh)?;
        for f in source.faces.values() {
            if !f.vertices.iter().any(|v| moving.contains(v)) {
                continue;
            }
            for tri in face_triangles(source, f)? {
                let old = tri.map(|i| source.vertices[&f.vertices[i]]);
                let new = tri.map(|i| mesh.vertices[&f.vertices[i]]);
                if dot(
                    cross(sub(old[1], old[0]), sub(old[2], old[0])),
                    cross(sub(new[1], new[0]), sub(new[2], new[0])),
                ) <= 0.
                {
                    return Err(unsupported(
                        "surface relax would invert an original face triangle",
                    ));
                }
            }
        }
    }
    let affected: Vec<_> = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().any(|v| moving.contains(v)))
        .map(|(&id, _)| id)
        .collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected.clone())]),
        affected.iter().map(|&id| (id, vec![id])).collect(),
    )?;
    plan.vertex_roles
        .insert("projected".into(), vertices.to_vec());
    Ok(plan)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SubdivisionEvaluation {
    pub cage: PolyMesh,
    pub levels: u32,
    pub mesh: PolyMesh,
}
fn refine(mesh: &PolyMesh) -> Result<PolyMesh, ModelError> {
    if mesh.faces.is_empty() || mesh.faces.len() > 4096 || mesh.vertices.len() > 16384 {
        return Err(unsupported(
            "derived subdivision requires 1..4096 faces and at most 16384 vertices at each input level",
        ));
    }
    evaluate_reference(&plan(
        mesh,
        &Operation::Subdivide {
            faces: mesh.faces.keys().copied().collect(),
        },
    )?)
}
pub fn evaluate_subdivision(
    cage: &PolyMesh,
    levels: u32,
) -> Result<SubdivisionEvaluation, ModelError> {
    if levels > 4 {
        return Err(invalid("derived subdivision supports 0..4 levels"));
    }
    boundary_extrude::source_budget(cage)?;
    let mut mesh = cage.clone();
    for _ in 0..levels {
        mesh = refine(&mesh)?;
    }
    Ok(SubdivisionEvaluation {
        cage: cage.clone(),
        levels,
        mesh,
    })
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DetailDisplacement {
    pub level: u32,
    pub vertex: VertexId,
    pub displacement: [f32; 3],
}
/// Structural cage correspondence, stored separately so deserialized cage edits
/// cannot silently change the meaning of sparse derived vertex IDs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CageCorrespondence {
    pub vertices: Vec<VertexId>,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub faces: BTreeMap<FaceId, PolyFace>,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub edges: BTreeMap<EdgeId, PolyEdge>,
    pub attributes: game::Attributes,
    pub next_id: u64,
}
impl CageCorrespondence {
    fn capture(cage: &PolyMesh) -> Self {
        Self {
            vertices: cage.vertices.keys().copied().collect(),
            faces: cage.faces.clone(),
            edges: cage.edges.clone(),
            attributes: cage.game_attributes.clone(),
            next_id: cage.next_id,
        }
    }
    fn matches(&self, cage: &PolyMesh) -> bool {
        self.vertices
            .iter()
            .copied()
            .eq(cage.vertices.keys().copied())
            && self.faces == cage.faces
            && self.edges == cage.edges
            && self.attributes == cage.game_attributes
            && self.next_id == cage.next_id
    }
}

/// Frozen cage topology with sparse, world-space residuals at derived levels.
/// Applying a residual before the next refinement propagates it to finer levels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MultiresHierarchy {
    pub version: u32,
    pub cage: PolyMesh,
    pub levels: u32,
    pub detail: Vec<DetailDisplacement>,
    pub correspondence: CageCorrespondence,
}
impl MultiresHierarchy {
    pub fn new(cage: PolyMesh, levels: u32) -> Result<Self, ModelError> {
        evaluate_subdivision(&cage, levels)?;
        let correspondence = CageCorrespondence::capture(&cage);
        Ok(Self {
            version: 1,
            cage,
            levels,
            detail: vec![],
            correspondence,
        })
    }
    pub fn set_detail(
        &mut self,
        level: u32,
        vertex: VertexId,
        displacement: [f32; 3],
    ) -> Result<(), ModelError> {
        let mut candidate = self.clone();
        candidate
            .detail
            .retain(|d| d.level != level || d.vertex != vertex);
        candidate.detail.push(DetailDisplacement {
            level,
            vertex,
            displacement,
        });
        candidate.evaluate()?;
        *self = candidate;
        Ok(())
    }
    pub fn evaluate(&self) -> Result<SubdivisionEvaluation, ModelError> {
        if self.version != 1 {
            return Err(unsupported("unsupported multires hierarchy version"));
        }
        if !self.correspondence.matches(&self.cage) {
            return Err(unsupported(
                "multires cage differs from frozen correspondence",
            ));
        }
        if self.levels > 4
            || self.detail.len() > 16384
            || self.detail.iter().any(|d| {
                d.level == 0
                    || d.level > self.levels
                    || d.displacement
                        .iter()
                        .any(|v| !v.is_finite() || v.abs() > 1e6)
            })
        {
            return Err(invalid(
                "multires detail requires levels 1..4, at most 16384 bounded finite residuals",
            ));
        }
        boundary_extrude::source_budget(&self.cage)?;
        let mut seen = BTreeSet::new();
        let mut mesh = self.cage.clone();
        for level in 1..=self.levels {
            mesh = refine(&mesh)?;
            for d in self.detail.iter().filter(|d| d.level == level) {
                if !seen.insert((d.level, d.vertex)) {
                    return Err(invalid("duplicate multires detail correspondence"));
                }
                let p = *mesh.vertices.get(&d.vertex).ok_or_else(|| {
                    invalid("multires residual references a missing level vertex")
                })?;
                let scale = mesh
                    .edges
                    .values()
                    .filter(|e| e.vertices.contains(&d.vertex))
                    .map(|e| {
                        let delta =
                            sub(mesh.vertices[&e.vertices[0]], mesh.vertices[&e.vertices[1]]);
                        dot(delta, delta).sqrt()
                    })
                    .fold(f64::INFINITY, f64::min);
                let represented = boundary_extrude::represented(
                    std::array::from_fn(|k| f64::from(p[k]) + f64::from(d.displacement[k])),
                    scale,
                )?;
                if (0..3).any(|k| d.displacement[k] != 0. && represented[k] == p[k]) {
                    return Err(unsupported(
                        "multires residual component is unresolved in f32",
                    ));
                }
                mesh.vertices.insert(d.vertex, represented);
            }
            for f in mesh.faces.values_mut() {
                if f.vertices.len() == 4 {
                    f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
                }
            }
            validate(&mesh)?;
        }
        Ok(SubdivisionEvaluation {
            cage: self.cage.clone(),
            levels: self.levels,
            mesh,
        })
    }
    /// Apply bounded character shaping at one evaluated level and accumulate its
    /// positional delta into that level's residuals. Upper-level world-space
    /// residuals remain unchanged; the coarse cage is never edited.
    pub fn sculpt_level(
        &self,
        level: u32,
        vertices: &[VertexId],
        seeds: &[VertexId],
        pins: &[VertexId],
        masks: &[character_shape::VertexMaskGroup],
        params: &character_shape::CharacterShapeParams,
    ) -> Result<Self, ModelError> {
        self.evaluate()?;
        if level == 0 || level > self.levels {
            return Err(invalid(
                "multires sculpt level must be in 1..=hierarchy levels",
            ));
        }
        let mut prefix = self.clone();
        prefix.levels = level;
        prefix.detail.retain(|d| d.level <= level);
        let before = prefix.evaluate()?.mesh;
        let edited = evaluate_reference(&character_shape::build(
            &before, vertices, seeds, pins, masks, params,
        )?)?;
        if before.faces != edited.faces
            || before.edges != edited.edges
            || before.game_attributes != edited.game_attributes
            || before.next_id != edited.next_id
            || before.vertices.keys().ne(edited.vertices.keys())
        {
            return Err(unsupported(
                "multires sculpt must preserve level correspondence",
            ));
        }
        let mut detail: BTreeMap<_, _> = self
            .detail
            .iter()
            .map(|d| ((d.level, d.vertex), d.displacement))
            .collect();
        for (&vertex, &p) in &edited.vertices {
            let old = before.vertices[&vertex];
            if p == old {
                continue;
            }
            let previous = detail.get(&(level, vertex)).copied().unwrap_or([0.; 3]);
            let scale = before
                .edges
                .values()
                .filter(|e| e.vertices.contains(&vertex))
                .map(|e| {
                    let d = sub(
                        before.vertices[&e.vertices[0]],
                        before.vertices[&e.vertices[1]],
                    );
                    dot(d, d).sqrt()
                })
                .fold(f64::INFINITY, f64::min);
            let residual = boundary_extrude::represented(
                std::array::from_fn(|k| {
                    f64::from(previous[k]) + f64::from(p[k]) - f64::from(old[k])
                }),
                scale,
            )?;
            if (0..3).any(|k| p[k] != old[k] && residual[k] == previous[k]) {
                return Err(unsupported(
                    "multires sculpt residual change is unresolved in f32",
                ));
            }
            detail.insert((level, vertex), residual);
        }
        let mut candidate = self.clone();
        candidate.detail = detail
            .into_iter()
            .map(|((level, vertex), displacement)| DetailDisplacement {
                level,
                vertex,
                displacement,
            })
            .collect();
        candidate.evaluate()?;
        Ok(candidate)
    }

    /// Position edits only: topology, IDs, allocation cursor, attributes, materials,
    /// shading and crease/seam masks must match the frozen cage exactly.
    pub fn rebuild(&self, cage: PolyMesh) -> Result<Self, ModelError> {
        if self.version != 1 {
            return Err(unsupported("unsupported multires hierarchy version"));
        }
        if !self.correspondence.matches(&cage) {
            return Err(unsupported(
                "multires rebuild requires unchanged frozen cage topology, IDs, attributes and subdivision masks",
            ));
        }
        let candidate = Self {
            version: self.version,
            cage,
            levels: self.levels,
            detail: self.detail.clone(),
            correspondence: self.correspondence.clone(),
        };
        candidate.evaluate()?;
        Ok(candidate)
    }
}

#[cfg(test)]
mod prepared_projection_tests {
    use super::*;

    fn reference(text: &str) -> ReferenceSurface {
        let mesh = obj::import_obj(text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        ReferenceSurface {
            faces: mesh.faces.keys().copied().collect(),
            mesh,
            max_distance: 1.,
        }
    }

    fn check_queries(reference: &ReferenceSurface, queries: &[Vec<[f32; 3]>]) {
        let mut prepared = ReferenceProjection::new(reference);
        for points in queries {
            let expected = inspect_retopo_projection(reference, points);
            let actual = prepared.inspect(points);
            match (expected, actual) {
                (Ok(expected), Ok(actual)) => assert_eq!(actual, expected),
                (Err(expected), Err(actual)) => {
                    assert_eq!(actual.to_string(), expected.to_string())
                }
                (expected, actual) => panic!("projection parity: {expected:?} != {actual:?}"),
            }
            let expected = project(reference, points);
            let actual = prepared.project(points).map(|(positions, _)| positions);
            match (expected, actual) {
                (Ok(expected), Ok(actual)) => assert_eq!(actual, expected),
                (Err(expected), Err(actual)) => {
                    assert_eq!(actual.to_string(), expected.to_string())
                }
                (expected, actual) => panic!("placement parity: {expected:?} != {actual:?}"),
            }
        }
    }

    #[test]
    fn prepared_reference_preserves_selected_faces_and_query_rejections() {
        let mut selected = reference(
            "v 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 0.5\nv 2 0 0.5\nv 0 2 0.5\nf 1 2 3\nf 4 5 6\n",
        );
        selected.faces.truncate(1);
        let report = ReferenceProjection::new(&selected)
            .inspect(&[[0.25, 0.25, 0.5]])
            .unwrap();
        assert_eq!(report.samples[0].as_ref().unwrap().point[2], 0.);
        assert_eq!(report.samples[0].as_ref().unwrap().face, selected.faces[0]);
        check_queries(
            &selected,
            &[
                vec![[0.25, 0.25, 0.5], [0., 0., 0.]],
                vec![[0.25, 0.25, 2.]],
                vec![],
                vec![[f32::NAN, 0., 0.]],
                vec![[0., 0., 0.]; 1025],
                vec![[0.5, 0.5, 0.1]],
            ],
        );
        selected.faces.push(selected.faces[0]);
        check_queries(&selected, &[vec![[0., 0., 0.]]]);
    }

    #[test]
    fn prepared_reference_preserves_feature_ambiguity_and_narrow_triangle_placement() {
        let folded = reference("v 0 0 0\nv 1 0 0\nv 0 1 0\nv 0 0 1\nf 1 2 3\nf 2 1 4\n");
        let report = ReferenceProjection::new(&folded)
            .inspect(&[[0.25, 0., 0.]])
            .unwrap();
        let sample = report.samples[0].as_ref().unwrap();
        assert!(sample.ambiguous);
        assert_eq!(sample.feature_candidates, 2);
        assert_eq!(sample.normal_face, folded.faces[0]);
        check_queries(
            &folded,
            &[
                vec![[0.25, 0., 0.]],
                vec![[0., 0., 0.]],
                vec![[0.2, 0.1, 0.1], [0.2, 0.1, -0.1]],
            ],
        );
        let narrow = reference("v 0 0 0\nv 10 0 0\nv 0 0.0001 0\nf 1 2 3\n");
        check_queries(
            &narrow,
            &[
                vec![[2.5, 0.000025, 0.1]],
                vec![[10., 0., 0.], [0., 0.0001, 0.]],
                vec![[-1., 0., 0.]],
            ],
        );
    }
}
