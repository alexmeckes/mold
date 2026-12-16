//! Explicit, bounded binary64 logical geometry. Legacy `PolyMesh` remains f32.
use crate::*;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreciseMeshV1 {
    #[serde(default, skip_serializing_if = "game::Attributes::is_empty")]
    pub game_attributes: game::Attributes,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub vertices: BTreeMap<VertexId, [f64; 3]>,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub faces: BTreeMap<FaceId, PolyFace>,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub edges: BTreeMap<EdgeId, PolyEdge>,
    pub next_id: u64,
}

/// Compare all finite mesh payload bits, excluding only the allocator high-water mark.
/// Returns `None` for nonfinite payloads; callers needing serializer equality must
/// retain their original serialization path for that unsupported domain. This does
/// not validate geometry. Numeric IDs, corner/ring order and channel presence count.
pub fn finite_bits_equal_ignoring_allocator(a: &PreciseMeshV1, b: &PreciseMeshV1) -> Option<bool> {
    fn finite(mesh: &PreciseMeshV1) -> bool {
        // Exhaustive patterns force review if any serializable payload grows.
        let PreciseMeshV1 {
            game_attributes,
            vertices,
            faces,
            edges,
            next_id: _,
        } = mesh;
        let game::Attributes { colors, uv1 } = game_attributes;
        vertices.values().flatten().all(|x| x.is_finite())
            && faces.values().all(|face| {
                let PolyFace {
                    quad_diagonal: _,
                    shading: _,
                    vertices: _,
                    corner_uvs,
                    material: _,
                    hole_starts: _,
                    hole_names: _,
                } = face;
                corner_uvs.iter().flatten().all(|x| x.is_finite())
            })
            && edges.values().all(|edge| {
                let PolyEdge {
                    vertices: _,
                    seam: _,
                    crease,
                } = edge;
                crease.is_finite()
            })
            && colors.values().flatten().flatten().all(|x| x.is_finite())
            && uv1.values().flatten().flatten().all(|x| x.is_finite())
    }
    if !finite(a) || !finite(b) {
        return None;
    }
    Some(
        a.vertices.keys().eq(b.vertices.keys())
            && reconstruction::field_bits_equal(a, b)
            && a.vertices
                .iter()
                .all(|(id, p)| p.map(f64::to_bits) == b.vertices[id].map(f64::to_bits)),
    )
}

impl Default for PreciseMeshV1 {
    fn default() -> Self {
        Self {
            game_attributes: Default::default(),
            vertices: BTreeMap::new(),
            faces: BTreeMap::new(),
            edges: BTreeMap::new(),
            next_id: 1,
        }
    }
}

impl From<&PolyMesh> for PreciseMeshV1 {
    fn from(source: &PolyMesh) -> Self {
        Self {
            game_attributes: source.game_attributes.clone(),
            vertices: source
                .vertices
                .iter()
                .map(|(&v, &p)| (v, p.map(f64::from)))
                .collect(),
            faces: source.faces.clone(),
            edges: source.edges.clone(),
            next_id: source.next_id,
        }
    }
}

/// The configured executor computes local residual addition in f32. The anchor
/// is immutable binary64 metadata; publication reconstructs and audits in f64.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PrecisePositionRecipeV1 {
    pub vertex: VertexId,
    pub anchor_vertex: VertexId,
    pub anchor: [f64; 3],
    pub residual: [f32; 3],
    pub offset: [f32; 3],
    pub target: [f64; 3],
    pub max_error: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreciseOperationPlanV1 {
    /// Immutable authored f64 anchors for constructor vertices absent from source.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "deserialize_authored_anchors"
    )]
    pub authored_anchors: BTreeMap<VertexId, [f64; 3]>,
    #[serde(default)]
    pub geometry_checks: Vec<PreciseGeometryCheckV1>,
    #[serde(default)]
    pub audit: Option<PreciseAuditV1>,
    pub source: PreciseMeshV1,
    pub topology: PreciseMeshV1,
    pub positions: Vec<PrecisePositionRecipeV1>,
    pub output_roles: BTreeMap<String, Vec<FaceId>>,
    pub vertex_roles: BTreeMap<String, Vec<VertexId>>,
    pub edge_roles: BTreeMap<String, Vec<EdgeId>>,
    pub provenance: BTreeMap<FaceId, Vec<FaceId>>,
}

fn deserialize_authored_anchors<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<VertexId, [f64; 3]>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct Anchors;
    impl<'de> serde::de::Visitor<'de> for Anchors {
        type Value = BTreeMap<VertexId, [f64; 3]>;
        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("unique authored anchors keyed by canonical unsigned decimal IDs")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut entries: A,
        ) -> Result<Self::Value, A::Error> {
            let mut result = BTreeMap::new();
            while let Some((key, anchor)) = entries.next_entry::<String, [f64; 3]>()? {
                let id = key.parse::<u64>().map_err(serde::de::Error::custom)?;
                if key != id.to_string() {
                    return Err(serde::de::Error::custom(
                        "mesh ID map keys must be canonical unsigned decimals",
                    ));
                }
                if result.insert(VertexId(id), anchor).is_some() {
                    return Err(serde::de::Error::custom("duplicate authored anchor ID"));
                }
            }
            Ok(result)
        }
    }
    deserializer.deserialize_map(Anchors)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreciseGeometryCheckV1 {
    UnionPlacement {
        check: Box<cutting::UnionPlacementCheck>,
    },
    CutPlacement {
        check: Box<cutting::CutPlacementCheck>,
    },
    /// Retained original endpoints for exact decoded seam-placement motion bounds.
    StitchMotion {
        check: connections::StitchMotionCheck,
    },
    /// Outward closed-shell certificate restricted to one appended constructor.
    ConstructedSolid {
        faces: Vec<FaceId>,
    },
    /// Exact closed-shell outward orientation and alternating nesting certificate.
    SolidOrientation,
    QuadShell {
        check: shell::ShellCheck,
    },
    BoundaryBlending {
        check: blending::BoundaryCheck,
    },
    SurfaceFit {
        check: Box<reconstruction::ReconstructionCheck>,
    },
    ConstrainedFairing {
        check: Box<fairing::FairingCheck>,
    },
    FixedPoint {
        neighbors: Vec<(VertexId, Vec<VertexId>)>,
        scale: f64,
        tolerance: f64,
    },
    PositiveAreaFrame {
        faces: Vec<FaceId>,
        normal: [f64; 3],
    },
    CornerDeficit {
        quads: Vec<[VertexId; 4]>,
        normal: [f64; 3],
        margin: f64,
        scale: f64,
        tolerance: f64,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PreciseAuditV1 {
    pub source_faces: Vec<FaceId>,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub coarse_targets: BTreeMap<VertexId, [f64; 3]>,
    pub coarse_scale: f64,
    pub output_faces: Vec<FaceId>,
    pub max_distance: f64,
    #[serde(default, deserialize_with = "deserialize_id_map")]
    pub motion_origins: BTreeMap<VertexId, VertexId>,
    pub max_motion: f64,
}

pub mod blending;
pub mod connections;
pub mod constructors;
pub mod cutting;
mod deformation;
mod dimensional;
pub mod export;
pub use export::PreciseQuantizationReport;
pub mod fairing;
pub mod influence;
pub mod placement;
pub mod profile_solid;
pub(crate) mod profile_triangulation;
mod quad;
pub mod queries;
pub mod reconstruction;
mod shell;
pub mod solid_detail;
pub use solid_detail::rounded_detail;
mod subdivision;
pub use shell::{PreciseQuadShellParams, PreciseVertexThicknessWeight, plan_quad_shell};
fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
pub(crate) type PreciseTriangle = (FaceId, [VertexId; 3], [[f64; 3]; 3]);
pub(crate) fn face_indices(
    mesh: &PreciseMeshV1,
    face: &PolyFace,
) -> Result<Vec<[usize; 3]>, ModelError> {
    face.ring_ranges()?;
    if !face.hole_starts.is_empty() || !(3..=4).contains(&face.vertices.len()) {
        return Err(unsupported(
            "precise v1 supports simple triangles and quads",
        ));
    }
    if face.vertices.len() == 3 {
        if face.quad_diagonal.is_some() {
            return Err(invalid("triangle has quad diagonal"));
        }
        return Ok(vec![[0, 1, 2]]);
    }
    if let Some(d) = face.quad_diagonal {
        return quad::triangles(mesh, face, d);
    }
    let p = face
        .vertices
        .iter()
        .map(|v| {
            mesh.vertices
                .get(v)
                .copied()
                .ok_or_else(|| invalid("missing precise face vertex"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let length = norm(n);
    let extent = p.iter().map(|&q| norm(sub(q, p[0]))).fold(0., f64::max);
    if length == 0. || !length.is_finite() {
        return Err(invalid("degenerate precise polygon"));
    }
    if p.iter()
        .any(|&q| dot(sub(q, p[0]), n).abs() / length > extent.max(1e-20) * 1e-5)
    {
        return Err(unsupported("nonplanar polygon"));
    }
    quad::triangles(mesh, face, QuadDiagonal::ZeroTwo)
        .or_else(|_| quad::triangles(mesh, face, QuadDiagonal::OneThree))
}
pub(crate) fn triangles(mesh: &PreciseMeshV1) -> Result<Vec<PreciseTriangle>, ModelError> {
    let mut out = Vec::new();
    for (&id, face) in &mesh.faces {
        for t in face_indices(mesh, face)? {
            let ids = t.map(|i| face.vertices[i]);
            out.push((id, ids, ids.map(|v| mesh.vertices[&v])));
            if out.len() > spatial::MAX_TRIANGLES {
                return Err(unsupported(
                    "spatial derived-triangle budget exceeds 1000000",
                ));
            }
        }
    }
    Ok(out)
}
pub fn validate(mesh: &PreciseMeshV1) -> Result<(), ModelError> {
    validated_triangles(mesh).map(drop)
}

fn validated_triangles(mesh: &PreciseMeshV1) -> Result<Vec<PreciseTriangle>, ModelError> {
    mesh.game_attributes.validate_faces(&mesh.faces)?;
    if mesh.vertices.len() > 100000 || mesh.faces.len() > 100000 {
        return Err(unsupported("100000 entity budget"));
    }
    if mesh.next_id == 0
        || mesh
            .vertices
            .values()
            .flatten()
            .any(|x| !x.is_finite() || x.abs() > f64::from(f32::MAX))
    {
        return Err(invalid(
            "precise positions must be finite model-domain coordinates",
        ));
    }
    let mut ids = BTreeSet::new();
    for id in mesh
        .vertices
        .keys()
        .map(|v| v.0)
        .chain(mesh.faces.keys().map(|v| v.0))
        .chain(mesh.edges.keys().map(|v| v.0))
    {
        if id == 0 || id >= mesh.next_id || !ids.insert(id) {
            return Err(invalid("persistent ID uniqueness/high-water violation"));
        }
    }
    let mut wanted = BTreeSet::new();
    for f in mesh.faces.values() {
        if f.vertices.iter().copied().collect::<BTreeSet<_>>().len() != f.vertices.len()
            || f.vertices.iter().any(|v| !mesh.vertices.contains_key(v))
            || f.corner_uvs.len() != f.vertices.len()
            || f.corner_uvs.iter().flatten().any(|x| !x.is_finite())
        {
            return Err(invalid(
                "invalid precise face connectivity or corner fields",
            ));
        }
        for (a, b) in f.boundary_corner_pairs()? {
            wanted.insert(key([f.vertices[a], f.vertices[b]]));
        }
    }
    let mut found = BTreeSet::new();
    for e in mesh.edges.values() {
        if e.vertices[0] == e.vertices[1]
            || !e.crease.is_finite()
            || !(0.0..=1.0).contains(&e.crease)
            || !found.insert(key(e.vertices))
        {
            return Err(invalid("invalid edge metadata"));
        }
    }
    if wanted != found {
        return Err(invalid("edge table does not match polygon boundaries"));
    }
    #[derive(Default)]
    struct Fan {
        faces: Vec<FaceId>,
        links: Vec<(FaceId, FaceId)>,
        boundary_edges: usize,
    }
    let mut fans = BTreeMap::<VertexId, Fan>::new();
    let mut incidence: BTreeMap<[VertexId; 2], Vec<(FaceId, VertexId, VertexId)>> = BTreeMap::new();
    for (&id, f) in &mesh.faces {
        for &v in &f.vertices {
            fans.entry(v).or_default().faces.push(id);
        }
        for (a, b) in f.boundary_corner_pairs()? {
            let (a, b) = (f.vertices[a], f.vertices[b]);
            incidence.entry(key([a, b])).or_default().push((id, a, b));
        }
    }
    for (pair, owners) in incidence {
        match owners.as_slice() {
            [_] => {
                for v in pair {
                    fans.get_mut(&v).unwrap().boundary_edges += 1;
                }
            }
            [(left, a, b), (right, c, d)] if a == d && b == c => {
                for v in pair {
                    fans.get_mut(&v).unwrap().links.push((*left, *right));
                }
            }
            _ => {
                return Err(invalid(
                    "precise faces require oriented manifold edge incidence",
                ));
            }
        }
    }
    // Only vertices belonging to faces have a fan. Isolated precise vertices
    // remain valid. The ordered map preserves the prior first-error order.
    for fan in fans.into_values() {
        if fan.boundary_edges != 0 && fan.boundary_edges != 2 {
            return Err(invalid("precise vertex boundary fan branches"));
        }
        let mut adjacency = BTreeMap::<FaceId, Vec<FaceId>>::new();
        for (a, b) in fan.links {
            adjacency.entry(a).or_default().push(b);
            adjacency.entry(b).or_default().push(a);
        }
        let mut pending = vec![fan.faces[0]];
        let mut visited = BTreeSet::new();
        while let Some(f) = pending.pop() {
            if visited.insert(f)
                && let Some(next) = adjacency.get(&f)
            {
                pending.extend(next);
            }
        }
        // Face connectivity was checked above. Each face contributes once per
        // vertex and every link joins two members of that same incident set.
        if visited.len() != fan.faces.len() {
            return Err(invalid(
                "precise vertex incident faces do not form a connected fan",
            ));
        }
    }
    let ts = triangles(mesh)?;
    spatial::reject_precise_triangles(mesh, &ts)?;
    Ok(ts)
}
pub fn validate_plan(plan: &PreciseOperationPlanV1) -> Result<(), ModelError> {
    validate_plan_triangles(plan).map(drop)
}

fn validate_plan_triangles(
    plan: &PreciseOperationPlanV1,
) -> Result<Vec<PreciseTriangle>, ModelError> {
    validate(&plan.source)?;
    let ideal = validated_triangles(&plan.topology)?;
    for check in &plan.geometry_checks {
        if let PreciseGeometryCheckV1::UnionPlacement { check } = check {
            cutting::union::check_binding(plan, check)?;
        }
        if let PreciseGeometryCheckV1::CutPlacement { check } = check {
            cutting::check_binding(plan, check)?;
        }
        if let PreciseGeometryCheckV1::StitchMotion { check } = check {
            connections::check_stitch_motion_binding(&plan.source, &plan.topology, check)?;
        }
        if matches!(check, PreciseGeometryCheckV1::SolidOrientation) {
            crate::solid_orientation::certify_precise(&plan.source)?;
        }
        if let PreciseGeometryCheckV1::SurfaceFit { check } = check {
            let radius = f64::from(check.solver.max_displacement);
            if !reconstruction::source_equal(&check.source, &plan.source)
                || !plan.audit.as_ref().is_some_and(|a| {
                    a.source_faces == check.faces
                        && a.output_faces == check.faces
                        && a.max_motion == radius
                        && a.max_distance == radius
                })
            {
                return Err(invalid(
                    "surface-fit check differs from immutable plan source or publication bounds",
                ));
            }
        }
    }
    dimensional::geometry_checks(&plan.geometry_checks, &plan.topology)?;
    let scale = dimensional::feature(
        &plan.topology,
        &plan.topology.faces.keys().copied().collect::<Vec<_>>(),
    )?;
    if let Some(a) = &plan.audit
        && (a
            .coarse_targets
            .keys()
            .any(|v| !plan.source.vertices.contains_key(v))
            || a.coarse_targets.values().flatten().any(|x| !x.is_finite())
            || !a.coarse_scale.is_finite()
            || a.coarse_scale <= 0.
            || a.source_faces.is_empty()
            || a.source_faces.len() > 256
            || a.output_faces.is_empty()
            || a.source_faces
                .iter()
                .any(|f| !plan.source.faces.contains_key(f))
            || a.output_faces
                .iter()
                .any(|f| !plan.topology.faces.contains_key(f))
            || !a.max_motion.is_finite()
            || a.max_motion <= 0.
            || !a.max_distance.is_finite()
            || a.max_distance <= 0.
            || a.max_distance > 1e6
            || a.motion_origins.iter().any(|(v, o)| {
                !plan.topology.vertices.contains_key(v) || !plan.source.vertices.contains_key(o)
            }))
    {
        return Err(invalid(
            "invalid precise operation publication audit context",
        ));
    }
    for (vertex, anchor) in &plan.authored_anchors {
        if vertex.0 < plan.source.next_id
            || !plan.topology.vertices.contains_key(vertex)
            || anchor
                .iter()
                .any(|x| !x.is_finite() || x.abs() > scale * 1e8)
            || !plan
                .positions
                .iter()
                .any(|r| r.anchor_vertex == *vertex && r.vertex == *vertex)
        {
            return Err(invalid("invalid authored precise constructor anchor"));
        }
    }
    let mut seen = BTreeSet::new();
    for r in &plan.positions {
        if !seen.insert(r.vertex)
            || !plan.topology.vertices.contains_key(&r.vertex)
            || (plan.authored_anchors.contains_key(&r.anchor_vertex)
                && (r.vertex != r.anchor_vertex || r.vertex.0 < plan.source.next_id))
            || plan
                .source
                .vertices
                .get(&r.anchor_vertex)
                .or_else(|| plan.authored_anchors.get(&r.anchor_vertex))
                .is_none_or(|p| p.map(f64::to_bits) != r.anchor.map(f64::to_bits))
            || !r.max_error.is_finite()
            || r.max_error <= 0.
            || r.max_error > scale * 2e-6
            || r.anchor
                .iter()
                .chain(r.target.iter())
                .any(|x| !x.is_finite())
            || r.residual
                .iter()
                .chain(r.offset.iter())
                .any(|x| !x.is_finite())
        {
            return Err(invalid("invalid precise recipe or immutable source anchor"));
        }
        let pair = evaluate_residual_pair(r);
        let p = decode_residual_pair(r.anchor, pair);
        if pair.iter().flatten().any(|x| !x.is_finite())
            || p.iter().any(|x| !x.is_finite())
            || (0..3).any(|k| (p[k] - r.target[k]).abs() > r.max_error)
            || plan.topology.vertices[&r.vertex] != r.target
        {
            return Err(unsupported(format!(
                "precise recipe exceeds dimension-relative placement bound: vertex={} anchor_vertex={} anchor={:?} residual={:?} offset={:?} target={:?} actual={:?} error={:.17e} bound={:.17e}",
                r.vertex.0,
                r.anchor_vertex.0,
                r.anchor,
                r.residual,
                r.offset,
                r.target,
                p,
                (0..3)
                    .map(|k| (p[k] - r.target[k]).abs())
                    .fold(0., f64::max),
                r.max_error
            )));
        }
    }
    if plan
        .topology
        .vertices
        .iter()
        .any(|(v, p)| plan.source.vertices.get(v) != Some(p) && !seen.contains(v))
    {
        return Err(invalid("precise plan omits changed vertex recipe"));
    }
    for values in plan.output_roles.values() {
        if values.iter().copied().collect::<BTreeSet<_>>().len() != values.len()
            || values.iter().any(|v| !plan.topology.faces.contains_key(v))
        {
            return Err(invalid("precise output has missing face"));
        }
    }
    for values in plan.vertex_roles.values() {
        if values.iter().copied().collect::<BTreeSet<_>>().len() != values.len()
            || values
                .iter()
                .any(|v| !plan.topology.vertices.contains_key(v))
        {
            return Err(invalid("precise output has missing vertex"));
        }
    }
    for values in plan.edge_roles.values() {
        if values.iter().copied().collect::<BTreeSet<_>>().len() != values.len()
            || values.iter().any(|v| !plan.topology.edges.contains_key(v))
        {
            return Err(invalid("precise output has missing edge"));
        }
    }
    for (descendant, parents) in &plan.provenance {
        if !plan.topology.faces.contains_key(descendant)
            || parents.is_empty()
            || parents.iter().copied().collect::<BTreeSet<_>>().len() != parents.len()
            || parents.iter().any(|f| !plan.source.faces.contains_key(f))
        {
            return Err(invalid(
                "precise provenance requires unique live source parents and live descendant",
            ));
        }
    }
    Ok(ideal)
}
pub fn publish(
    plan: &PreciseOperationPlanV1,
    outputs: &[PreciseResidualPairV1],
) -> Result<PreciseMeshV1, ModelError> {
    let ideal_triangles = validate_plan_triangles(plan)?;
    if outputs.len() != plan.positions.len() {
        return Err(invalid("precise executor result count mismatch"));
    }
    let mut mesh = plan.topology.clone();
    let mut exact_positions = true;
    for (r, &q) in plan.positions.iter().zip(outputs) {
        let p = decode_residual_pair(r.anchor, q);
        if q.iter().flatten().any(|x| !x.is_finite())
            || (0..3).any(|k| (p[k] - r.target[k]).abs() > r.max_error)
        {
            return Err(unsupported(format!(
                "precise executor exceeds dimension-relative placement bound: vertex={} pair={:?} actual={:?} target={:?} error={:.17e} bound={:.17e}",
                r.vertex.0,
                q,
                p,
                r.target,
                (0..3)
                    .map(|k| (p[k] - r.target[k]).abs())
                    .fold(0., f64::max),
                r.max_error
            )));
        }
        let target = mesh
            .vertices
            .get_mut(&r.vertex)
            .expect("validated recipe vertex");
        exact_positions &= target.map(f64::to_bits) == p.map(f64::to_bits);
        *target = p;
    }
    // The private clone differs only at decoded recipe positions. Exact bit
    // agreement (including signed zero) preserves the validated topology,
    // contact result, triangle diagonals and every requested geometry check.
    let changed_triangles = if exact_positions {
        None
    } else {
        let triangles = validated_triangles(&mesh)?;
        dimensional::geometry_checks(&plan.geometry_checks, &mesh)?;
        Some(triangles)
    };
    dimensional::publication_audit(plan, &mesh)?;
    let actual_triangles = changed_triangles.as_deref().unwrap_or(&ideal_triangles);
    for ((_, ids, ideal), (_, actual_ids, actual)) in ideal_triangles.iter().zip(actual_triangles) {
        if ids != actual_ids
            || dot(
                cross(sub(ideal[1], ideal[0]), sub(ideal[2], ideal[0])),
                cross(sub(actual[1], actual[0]), sub(actual[2], actual[0])),
            ) <= 0.
        {
            return Err(unsupported("precise publication reverses target triangle"));
        }
    }
    Ok(mesh)
}
/// GPU output high residual and its compensated low roundoff, in that order.
pub type PreciseResidualPairV1 = [[f32; 3]; 2];
/// Knuth TwoSum using the same explicit binary32 operations as the GPU kernel.
pub fn evaluate_residual_pair(recipe: &PrecisePositionRecipeV1) -> PreciseResidualPairV1 {
    let mut result = [[0.; 3]; 2];
    for (k, (&a, &b)) in recipe.residual.iter().zip(&recipe.offset).enumerate() {
        let sum = a + b;
        let bb = sum - a;
        let error = (a - (sum - bb)) + (b - bb);
        result[0][k] = sum;
        result[1][k] = error;
    }
    result
}
pub fn decode_residual_pair(anchor: [f64; 3], pair: PreciseResidualPairV1) -> [f64; 3] {
    std::array::from_fn(|k| anchor[k] + (f64::from(pair[0][k]) + f64::from(pair[1][k])))
}

pub fn execute_reference(plan: &PreciseOperationPlanV1) -> Result<PreciseMeshV1, ModelError> {
    let outputs = plan
        .positions
        .iter()
        .map(evaluate_residual_pair)
        .collect::<Vec<_>>();
    publish(plan, &outputs)
}
pub fn plan(
    source: &PreciseMeshV1,
    operation: &Operation,
) -> Result<PreciseOperationPlanV1, ModelError> {
    match operation {
        Operation::DimensionalProfileJunction { faces, params } => {
            dimensional::build(source, faces, params)
        }
        Operation::Subdivide { faces } => subdivision::build(source, faces),
        Operation::BoundaryBlendingRows {
            faces,
            pins,
            params,
        } => blending::build(source, faces, pins, params),
        Operation::SubdivisionSurfaceFit {
            faces,
            pins,
            params,
        } => reconstruction::build_with_report(source, faces, pins, params).map(|(plan, _)| plan),
        Operation::SubdivisionConstrainedFair {
            faces,
            pins,
            params,
        } => fairing::build_with_report(source, faces, pins, params).map(|(plan, _)| plan),
        _ => Err(unsupported(
            "precise v1 supports dimensional_profile_junction, binary-crease subdivide, boundary_blending_rows and position-constrained subdivision_constrained_fair",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn small_triangle() -> PreciseMeshV1 {
        let mut mesh = PreciseMeshV1::default();
        let origin = 1024.123456789;
        mesh.vertices = BTreeMap::from([
            (VertexId(1), [origin, 0., 0.]),
            (VertexId(2), [origin + 1e-7, 0., 0.]),
            (VertexId(3), [origin, 1e-7, 0.]),
        ]);
        mesh.faces.insert(
            FaceId(4),
            PolyFace {
                quad_diagonal: None,
                shading: Default::default(),
                vertices: vec![VertexId(1), VertexId(2), VertexId(3)],
                corner_uvs: vec![[0., 0.], [1., 0.], [0., 1.]],
                material: 7,
                hole_starts: vec![],
                hole_names: vec![],
            },
        );
        mesh.next_id = 5;
        for (a, b) in [(1, 2), (2, 3), (3, 1)] {
            let id = EdgeId(mesh.next_id);
            mesh.next_id += 1;
            mesh.edges.insert(
                id,
                PolyEdge {
                    vertices: [VertexId(a), VertexId(b)],
                    seam: false,
                    crease: 0.,
                },
            );
        }
        mesh
    }
    #[test]
    fn indexed_precise_fans_keep_isolated_vertices_and_topology_diagnostics() {
        fn from_triangles(triangles: &[[usize; 3]]) -> PreciseMeshV1 {
            let mut mesh = PolyMesh::default();
            let vertices = [
                [0., 0., 0.],
                [1., 0., 0.],
                [0., 1., 0.],
                [0., 0., 1.],
                [-1., 0., 0.],
                [0., -1., 0.],
                [0., 0., -1.],
            ]
            .map(|point| add_vertex(&mut mesh, point).unwrap());
            for triangle in triangles {
                add_face(
                    &mut mesh,
                    triangle.map(|i| vertices[i]).to_vec(),
                    vec![[0.; 2]; 3],
                    0,
                )
                .unwrap();
            }
            rebuild_edges(&mut mesh).unwrap();
            PreciseMeshV1::from(&mesh)
        }
        fn reason(mesh: &PreciseMeshV1) -> String {
            match validate(mesh) {
                Err(ModelError::Invalid(text)) => text,
                other => panic!("expected invalid precise topology, got {other:?}"),
            }
        }
        let tetra = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        validate(&from_triangles(&[])).unwrap();
        validate(&from_triangles(&[[0, 1, 2]])).unwrap();
        validate(&from_triangles(&tetra)).unwrap();
        let mut two = tetra.to_vec();
        two.extend([[0, 4, 5], [0, 6, 4], [0, 5, 6], [4, 6, 5]]);
        assert_eq!(
            reason(&from_triangles(&two)),
            "precise vertex incident faces do not form a connected fan"
        );
        assert_eq!(
            reason(&from_triangles(&[[0, 1, 2], [0, 4, 5]])),
            "precise vertex boundary fan branches"
        );
        assert_eq!(
            reason(&from_triangles(&[[0, 1, 2], [0, 1, 3], [0, 4, 5]])),
            "precise faces require oriented manifold edge incidence"
        );
    }
    #[test]
    fn canonical_geometry_survives_below_world_f32_spacing() {
        let mesh = small_triangle();
        assert_eq!(
            mesh.vertices[&VertexId(1)][0] as f32,
            mesh.vertices[&VertexId(2)][0] as f32
        );
        validate(&mesh).unwrap();
        let json = serde_json::to_string(&mesh).unwrap();
        let recovered: PreciseMeshV1 = serde_json::from_str(&json).unwrap();
        assert_eq!(mesh, recovered);
    }
    #[test]
    fn canonical_exact_contacts_reject_overlapping_disconnected_faces() {
        let mut mesh = small_triangle();
        let old = mesh.faces[&FaceId(4)].clone();
        let mut ids = vec![];
        for v in old.vertices.iter() {
            let id = VertexId(mesh.next_id);
            mesh.next_id += 1;
            mesh.vertices.insert(id, mesh.vertices[v]);
            ids.push(id);
        }
        let id = FaceId(mesh.next_id);
        mesh.next_id += 1;
        let mut f = old;
        f.vertices = ids.clone();
        mesh.faces.insert(id, f);
        for i in 0..3 {
            let id = EdgeId(mesh.next_id);
            mesh.next_id += 1;
            mesh.edges.insert(
                id,
                PolyEdge {
                    vertices: [ids[i], ids[(i + 1) % 3]],
                    seam: false,
                    crease: 0.,
                },
            );
        }
        assert!(matches!(
            validate(&mesh),
            Err(ModelError::Intersection { .. })
        ));
    }
    #[test]
    fn source_anchor_provenance_cannot_be_replaced_by_target() {
        let source = small_triangle();
        let mut topology = source.clone();
        let v = VertexId(1);
        let mut target = source.vertices[&v];
        target[2] = 1e-9;
        topology.vertices.insert(v, target);
        let recipe = PrecisePositionRecipeV1 {
            vertex: v,
            anchor_vertex: v,
            anchor: target,
            residual: [0.; 3],
            offset: [0.; 3],
            target,
            max_error: 1e-14,
        };
        let plan = PreciseOperationPlanV1 {
            authored_anchors: BTreeMap::new(),
            geometry_checks: vec![],
            source,
            topology,
            positions: vec![recipe],
            audit: None,
            output_roles: BTreeMap::new(),
            vertex_roles: BTreeMap::new(),
            edge_roles: BTreeMap::new(),
            provenance: BTreeMap::new(),
        };
        assert!(validate_plan(&plan).is_err());
    }
    #[test]
    fn precise_plan_rejects_duplicate_roles_and_dangling_provenance() {
        let source = small_triangle();
        let mut plan = PreciseOperationPlanV1 {
            authored_anchors: BTreeMap::new(),
            geometry_checks: vec![],
            topology: source.clone(),
            source,
            positions: vec![],
            audit: None,
            output_roles: BTreeMap::new(),
            vertex_roles: BTreeMap::new(),
            edge_roles: BTreeMap::new(),
            provenance: BTreeMap::new(),
        };
        validate_plan(&plan).unwrap();
        plan.output_roles
            .insert("faces".into(), vec![FaceId(4), FaceId(4)]);
        assert!(validate_plan(&plan).is_err());
        plan.output_roles.clear();
        plan.provenance.insert(FaceId(4), vec![FaceId(999)]);
        assert!(validate_plan(&plan).is_err());
        plan.provenance.clear();
        plan.provenance.insert(FaceId(999), vec![FaceId(4)]);
        assert!(validate_plan(&plan).is_err());
    }
    #[test]
    fn precise_publication_checks_actual_sub_f32_contact_and_accepts_a_real_gap() {
        let gap = 2f64.powi(-40);
        let mut source = PolyMesh::default();
        for z in [0., gap as f32] {
            let ids = [[0., 0., z], [1., 0., z], [0., 1., z]]
                .map(|p| crate::add_vertex(&mut source, p).unwrap());
            crate::add_face(&mut source, ids.to_vec(), vec![[0.; 2]; 3], 0).unwrap();
        }
        crate::rebuild_edges(&mut source).unwrap();
        let mut source = PreciseMeshV1::from(&source);
        // A genuinely authored sub-binary32 ordinate on both sheets.
        for p in source.vertices.values_mut() {
            p[2] += 1.;
        }
        let ids = source.faces.values().last().unwrap().vertices.clone();
        let plan = PreciseOperationPlanV1 {
            topology: source.clone(),
            positions: ids
                .iter()
                .map(|&vertex| PrecisePositionRecipeV1 {
                    vertex,
                    anchor_vertex: vertex,
                    anchor: source.vertices[&vertex],
                    target: source.vertices[&vertex],
                    residual: [0.; 3],
                    offset: [0.; 3],
                    max_error: 2. * gap,
                })
                .collect(),
            source,
            authored_anchors: BTreeMap::new(),
            geometry_checks: vec![],
            audit: None,
            output_roles: BTreeMap::new(),
            edge_roles: BTreeMap::new(),
            vertex_roles: BTreeMap::new(),
            provenance: BTreeMap::new(),
        };
        let outputs = |z: f64| vec![[[0., 0., z as f32], [0.; 3]]; 3];
        let same = publish(&plan, &outputs(0.)).unwrap();
        assert_eq!(same, plan.topology);
        let separated = publish(&plan, &outputs(-gap / 2.)).unwrap();
        assert_eq!(separated.vertices[&ids[0]][2], 1. + gap / 2.);
        let contact = publish(&plan, &outputs(-gap)).unwrap_err();
        assert!(
            matches!(contact, ModelError::Intersection { .. }),
            "{contact:?}"
        );
        let mismatch = publish(&plan, &outputs(4. * gap)).unwrap_err();
        assert!(
            mismatch
                .to_string()
                .contains("dimension-relative placement bound")
        );
    }

    #[test]
    fn finite_operands_with_overflowing_two_sum_reject_before_publication() {
        let source = small_triangle();
        let vertex = VertexId(1);
        let recipe = PrecisePositionRecipeV1 {
            vertex,
            anchor_vertex: vertex,
            anchor: source.vertices[&vertex],
            residual: [f32::MAX, 0., 0.],
            offset: [f32::MAX, 0., 0.],
            target: source.vertices[&vertex],
            max_error: 1e-14,
        };
        assert!(
            evaluate_residual_pair(&recipe)
                .iter()
                .flatten()
                .any(|x| !x.is_finite())
        );
        let plan = PreciseOperationPlanV1 {
            authored_anchors: BTreeMap::new(),
            source: source.clone(),
            topology: source,
            geometry_checks: vec![],
            audit: None,
            positions: vec![recipe],
            output_roles: BTreeMap::new(),
            vertex_roles: BTreeMap::new(),
            edge_roles: BTreeMap::new(),
            provenance: BTreeMap::new(),
        };
        assert!(
            validate_plan(&plan)
                .unwrap_err()
                .to_string()
                .contains("dimension-relative placement bound")
        );
    }
}
