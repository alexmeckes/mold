//! Position-only shaping of explicitly selected simple edge loops and chains.
use super::*;

struct Path {
    vertices: Vec<VertexId>,
    closed: bool,
}

fn path(source: &PolyMesh, edges: &[EdgeId], minimum: usize) -> Result<Path, ModelError> {
    if !(minimum..=256).contains(&edges.len()) {
        return Err(invalid(
            "loop shaping requires a bounded selection of 2..256 edges (3 or more for a loop)",
        ));
    }
    if source.faces.len() > 4096 || source.vertices.len() > 16384 || source.edges.len() > 32768 {
        return Err(unsupported(
            "loop shaping source exceeds 4096 faces, 16384 vertices or 32768 edges",
        ));
    }
    let selected = edges.iter().copied().collect::<BTreeSet<_>>();
    if selected.len() != edges.len() || selected.iter().any(|id| !source.edges.contains_key(id)) {
        return Err(invalid("loop shaping requires distinct live edges"));
    }
    let mut adjacent = BTreeMap::<VertexId, BTreeSet<VertexId>>::new();
    for id in selected {
        let [a, b] = source.edges[&id].vertices;
        adjacent.entry(a).or_default().insert(b);
        adjacent.entry(b).or_default().insert(a);
    }
    if adjacent.values().any(|v| v.is_empty() || v.len() > 2) {
        return Err(invalid(
            "loop shaping selected edges must be a simple unbranched loop or chain",
        ));
    }
    let ends = adjacent
        .iter()
        .filter(|(_, n)| n.len() == 1)
        .map(|(&v, _)| v)
        .collect::<Vec<_>>();
    let closed = ends.is_empty();
    if !closed && ends.len() != 2 {
        return Err(invalid(
            "loop shaping selected edges must be one simple loop or chain",
        ));
    }
    let start = if closed {
        *adjacent.keys().next().unwrap()
    } else {
        ends[0]
    };
    let mut vertices = vec![start];
    let mut previous = None;
    let mut current = start;
    loop {
        let next = adjacent[&current]
            .iter()
            .copied()
            .find(|v| Some(*v) != previous);
        let Some(next) = next else { break };
        if next == start {
            break;
        }
        if vertices.contains(&next) {
            return Err(invalid("loop shaping selected edges repeat a vertex"));
        }
        vertices.push(next);
        previous = Some(current);
        current = next;
    }
    if vertices.len() != adjacent.len() || (closed && vertices.len() < 3) {
        return Err(invalid("loop shaping selected edges must be connected"));
    }
    let selected_vertices = adjacent.keys().copied().collect::<BTreeSet<_>>();
    let affected = source
        .faces
        .values()
        .filter(|face| face.vertices.iter().any(|v| selected_vertices.contains(v)))
        .collect::<Vec<_>>();
    if affected.is_empty() || affected.len() > 1024 {
        return Err(unsupported("loop shaping requires 1..1024 affected faces"));
    }
    if affected
        .iter()
        .any(|face| !face.hole_starts.is_empty() || !(3..=64).contains(&face.vertices.len()))
    {
        return Err(unsupported(
            "loop shaping affected faces require 3..64 corners and no holes",
        ));
    }
    // All operation-specific source/selection/face budgets precede the full
    // source geometry and spatial-contact audit.
    boundary_extrude::source_budget(source)?;
    Ok(Path { vertices, closed })
}

fn strength(value: f32) -> Result<f64, ModelError> {
    if !value.is_finite() || value <= 0. || value > 1. {
        return Err(invalid("loop shaping strength must be finite in (0,1]"));
    }
    Ok(f64::from(value))
}

fn planar(mesh: &PolyMesh, face: &PolyFace) -> Result<(), ModelError> {
    let origin = mesh.vertices[&face.vertices[0]];
    let mut normal = [0.; 3];
    for pair in face.vertices[1..].windows(2) {
        let n = cross(
            sub(mesh.vertices[&pair[0]], origin),
            sub(mesh.vertices[&pair[1]], origin),
        );
        for k in 0..3 {
            normal[k] += n[k];
        }
    }
    let length = dot(normal, normal).sqrt();
    if !length.is_finite() || length == 0. {
        return Err(unsupported("loop shaping collapses an ordinary polygon"));
    }
    let normal = normal.map(|v| v / length);
    let extent = face
        .vertices
        .iter()
        .map(|v| sub(mesh.vertices[v], origin))
        .map(|d| dot(d, d).sqrt())
        .fold(0., f64::max);
    if face
        .vertices
        .iter()
        .any(|v| dot(sub(mesh.vertices[v], origin), normal).abs() > extent * 2e-7)
    {
        return Err(unsupported(
            "loop shaping requires ordinary affected polygons to remain planar; explicit quad diagonals are retained without reprofile",
        ));
    }
    Ok(())
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}

fn finish(
    source: &PolyMesh,
    edges: &[EdgeId],
    targets: BTreeMap<VertexId, [f64; 3]>,
    pins: Option<Vec<VertexId>>,
    strength: f64,
    projection_operand_scale: Option<f64>,
) -> Result<OperationPlan, ModelError> {
    let mut precise = BTreeMap::new();
    for (&id, target) in &targets {
        let old = source.vertices[&id].map(f64::from);
        precise.insert(
            id,
            std::array::from_fn::<_, 3, _>(|k| old[k] + (target[k] - old[k]) * strength),
        );
    }
    let position = |v: VertexId| {
        precise
            .get(&v)
            .copied()
            .unwrap_or(source.vertices[&v].map(f64::from))
    };
    let mut mesh = source.clone();
    let mut moved = BTreeSet::new();
    for (&id, &p) in &precise {
        let old = source.vertices[&id].map(f64::from);
        let mut feature = f64::INFINITY;
        for edge in source.edges.values().filter(|e| e.vertices.contains(&id)) {
            let [a, b] = edge.vertices;
            feature = feature
                .min(distance(
                    source.vertices[&a].map(f64::from),
                    source.vertices[&b].map(f64::from),
                ))
                .min(distance(position(a), position(b)));
        }
        if !feature.is_finite() || feature <= 0. {
            return Err(unsupported("loop shaping collapses an incident edge"));
        }
        let motion = distance(p, old);
        // A large ellipse frame can catastrophically cancel while projecting
        // nearby source vertices, even when the represented output looks local.
        // Audit operands before the no-op branch so cancellation cannot hide as
        // arithmetic noise. Meaningful motion tightens the same relative bound.
        if let Some(scale) = projection_operand_scale {
            let dimension = if motion <= feature * 1e-12 {
                feature
            } else {
                feature.min(motion)
            };
            if scale > dimension * 1e8 {
                return Err(unsupported(
                    "circularize loop projection operands exceed dimension-relative conditioning bound",
                ));
            }
        }
        // Avoid publishing floating-point arithmetic noise as an intended edit.
        if motion <= feature * 1e-12 {
            continue;
        }
        let represented = boundary_extrude::represented(p, feature.min(motion))?;
        if represented == source.vertices[&id] {
            return Err(unsupported("loop shaping movement is unresolved in f32"));
        }
        mesh.vertices.insert(id, represented);
        moved.insert(id);
    }
    let affected = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().any(|v| targets.contains_key(v)))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    if affected.is_empty() || affected.len() > 1024 {
        return Err(unsupported("loop shaping requires 1..1024 affected faces"));
    }
    for id in &affected {
        let face = &source.faces[id];
        if !face.hole_starts.is_empty() || !(3..=64).contains(&face.vertices.len()) {
            return Err(unsupported(
                "loop shaping affected faces require 3..64 corners and no holes",
            ));
        }
        if face.quad_diagonal.is_none() {
            planar(source, face)?;
            planar(&mesh, &mesh.faces[id])?;
        }
        let old = face_triangles(source, face)?;
        face_triangles(&mesh, &mesh.faces[id])?;
        for triangle in old {
            let before = triangle.map(|i| source.vertices[&face.vertices[i]]);
            let after = triangle.map(|i| mesh.vertices[&face.vertices[i]]);
            let n = cross(sub(before[1], before[0]), sub(before[2], before[0]));
            let m = cross(sub(after[1], after[0]), sub(after[2], after[0]));
            if dot(n, m) <= 0. {
                return Err(unsupported(
                    "loop shaping would invert or collapse an affected source triangle",
                ));
            }
        }
    }
    let provenance = affected.iter().map(|&id| (id, vec![id])).collect();
    let mut plan = detail_plan::finish(
        source,
        mesh,
        BTreeMap::from([("faces".into(), affected)]),
        provenance,
    )?;
    plan.vertex_roles
        .insert("moved".into(), moved.into_iter().collect());
    if let Some(pins) = pins {
        plan.vertex_roles.insert("pins".into(), pins);
    }
    plan.edge_roles.insert(
        "loop".into(),
        edges
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    );
    Ok(plan)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_circularize(
    source: &PolyMesh,
    edges: &[EdgeId],
    center: [f32; 3],
    normal: [f32; 3],
    axis: [f32; 3],
    radii: [f32; 2],
    value: f32,
) -> Result<OperationPlan, ModelError> {
    let strength = strength(value)?;
    if center
        .iter()
        .chain(&normal)
        .chain(&axis)
        .chain(&radii)
        .any(|v| !v.is_finite())
        || radii.iter().any(|&r| r <= 0.)
    {
        return Err(invalid(
            "circularize loop requires finite frame coordinates and positive finite radii",
        ));
    }
    let normal = normal.map(f64::from);
    let axis = axis.map(f64::from);
    let nl = dot(normal, normal).sqrt();
    let al = dot(axis, axis).sqrt();
    if nl == 0. || al == 0. || (dot(normal, axis) / nl / al).abs() > 1e-6 {
        return Err(invalid(
            "circularize loop requires nonzero perpendicular normal and axis",
        ));
    }
    let n = normal.map(|v| v / nl);
    let u = axis.map(|v| v / al);
    let v = cross(n, u);
    let vl = dot(v, v).sqrt();
    let v = v.map(|x| x / vl);
    // Orthogonalize the tiny accepted frame roundoff deterministically.
    let u = cross(v, n);
    let path = path(source, edges, 3)?;
    if !path.closed {
        return Err(invalid(
            "circularize loop requires a closed simple edge loop",
        ));
    }
    let center = center.map(f64::from);
    let radii = radii.map(f64::from);
    let mut targets = BTreeMap::new();
    let mut projection_operand_scale = center
        .into_iter()
        .chain(radii)
        .map(f64::abs)
        .fold(0., f64::max);
    for id in path.vertices {
        let d = std::array::from_fn::<_, 3, _>(|k| f64::from(source.vertices[&id][k]) - center[k]);
        projection_operand_scale = d
            .into_iter()
            .map(f64::abs)
            .fold(projection_operand_scale, f64::max);
        let x = dot(d, u) / radii[0];
        let y = dot(d, v) / radii[1];
        let length = x.hypot(y);
        if length == 0. || !length.is_finite() {
            return Err(invalid(
                "circularize loop source vertex projects to the ellipse center",
            ));
        }
        // Dot-product error in source-minus-center is amplified by the
        // smallest radius, radial normalization, and the largest output radius.
        // Carry that conservative world-space error scale into the same local
        // conditioning audit, including for a computed no-op. This also rejects
        // numerically manufactured directions on the frame-normal axis.
        let offset_scale = d.into_iter().map(f64::abs).fold(0., f64::max);
        let direction_scale =
            radii[0].max(radii[1]) * offset_scale / radii[0].min(radii[1]) / length;
        projection_operand_scale = projection_operand_scale.max(direction_scale);
        targets.insert(
            id,
            std::array::from_fn(|k| {
                center[k] + u[k] * radii[0] * x / length + v[k] * radii[1] * y / length
            }),
        );
    }
    finish(
        source,
        edges,
        targets,
        None,
        strength,
        Some(projection_operand_scale),
    )
}

pub(crate) fn build_space(
    source: &PolyMesh,
    edges: &[EdgeId],
    pins: &[VertexId],
    value: f32,
) -> Result<OperationPlan, ModelError> {
    let strength = strength(value)?;
    if pins.len() > 256 {
        return Err(invalid("space loop requires at most 256 explicit pins"));
    }
    let mut path = path(source, edges, 2)?;
    let mut pins_set = pins.iter().copied().collect::<BTreeSet<_>>();
    if pins_set.len() != pins.len() || pins_set.iter().any(|v| !path.vertices.contains(v)) {
        return Err(invalid(
            "space loop pins must be distinct selected-path vertices",
        ));
    }
    if path.closed {
        let Some(first) = pins_set.first() else {
            return Err(invalid(
                "space loop requires an explicit pin for a closed loop",
            ));
        };
        let offset = path.vertices.iter().position(|v| v == first).unwrap();
        path.vertices.rotate_left(offset);
        path.vertices.push(path.vertices[0]);
    } else {
        pins_set.insert(path.vertices[0]);
        pins_set.insert(*path.vertices.last().unwrap());
    }
    let pin_indices = path
        .vertices
        .iter()
        .enumerate()
        .filter(|(_, v)| pins_set.contains(v))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let mut targets = BTreeMap::new();
    for pair in pin_indices.windows(2) {
        let span = &path.vertices[pair[0]..=pair[1]];
        let points = span
            .iter()
            .map(|v| source.vertices[v].map(f64::from))
            .collect::<Vec<_>>();
        let mut lengths = vec![0.];
        for pair in points.windows(2) {
            lengths.push(lengths.last().unwrap() + distance(pair[0], pair[1]));
        }
        let total = *lengths.last().unwrap();
        if total <= 0. || !total.is_finite() {
            return Err(unsupported(
                "space loop requires positive source arc lengths",
            ));
        }
        for (i, &id) in span.iter().enumerate() {
            if i == 0 || i + 1 == span.len() {
                targets.insert(id, points[i]);
                continue;
            }
            let goal = total * i as f64 / (span.len() - 1) as f64;
            let j = lengths
                .partition_point(|&t| t <= goal)
                .min(lengths.len() - 1)
                - 1;
            let t = (goal - lengths[j]) / (lengths[j + 1] - lengths[j]);
            targets.insert(
                id,
                std::array::from_fn(|k| points[j][k] + (points[j + 1][k] - points[j][k]) * t),
            );
        }
    }
    finish(
        source,
        edges,
        targets,
        Some(pins_set.into_iter().collect()),
        strength,
        None,
    )
}

/// Explicit geometric correspondence on a closed selected loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurveLandmark {
    /// Exact represented source position; must uniquely identify a selected vertex.
    pub source: [f32; 3],
    pub point_index: u32,
    pub pinned: bool,
}

pub(crate) struct CurveTargets {
    pub targets: BTreeMap<VertexId, [f64; 3]>,
    pub pins: Vec<VertexId>,
    errors: BTreeMap<VertexId, f64>,
    strength: f64,
}

pub(crate) fn fit_targets(
    source: &PolyMesh,
    edges: &[EdgeId],
    points: &[[f32; 3]],
    landmarks: &[CurveLandmark],
    value: f32,
) -> Result<CurveTargets, ModelError> {
    curve_targets(source, edges, points, landmarks, value, false)
}

fn curve_targets(
    source: &PolyMesh,
    edges: &[EdgeId],
    points: &[[f32; 3]],
    landmarks: &[CurveLandmark],
    value: f32,
    open: bool,
) -> Result<CurveTargets, ModelError> {
    let strength = strength(value)?;
    if !((if open { 2 } else { 3 })..=1024).contains(&points.len())
        || !((if open { 2 } else { 3 })..=256).contains(&landmarks.len())
        || points.iter().flatten().any(|v| !v.is_finite())
        || landmarks
            .iter()
            .flat_map(|v| v.source)
            .any(|v| !v.is_finite())
    {
        return Err(invalid(if open {
            "fit edge chain requires 2..1024 finite points and 2..256 finite landmarks"
        } else {
            "fit loop curve requires 3..1024 finite points and 3..256 finite landmarks"
        }));
    }
    if landmarks[0].point_index != 0
        || landmarks
            .windows(2)
            .any(|v| v[0].point_index >= v[1].point_index)
        || landmarks.last().unwrap().point_index as usize >= points.len()
    {
        return Err(invalid(
            "curve fitting landmark point indices must start at zero and strictly increase within points",
        ));
    }
    let mut path = path(source, edges, if open { 2 } else { 3 })?;
    if path.closed == open {
        return Err(invalid(if open {
            "fit edge chain requires one open simple chain"
        } else {
            "fit loop curve requires one closed simple loop"
        }));
    }
    let mut anchors = Vec::new();
    let mut pins = Vec::new();
    for landmark in landmarks {
        let matches = path
            .vertices
            .iter()
            .copied()
            .filter(|v| source.vertices[v] == landmark.source)
            .collect::<Vec<_>>();
        if matches.len() != 1 || anchors.contains(&matches[0]) {
            return Err(invalid(
                "curve fitting source landmarks must uniquely identify distinct selected vertices by exact represented position",
            ));
        }
        let id = matches[0];
        if landmark.pinned {
            if points[landmark.point_index as usize] != landmark.source {
                return Err(invalid(
                    "curve fitting pinned landmark must equal its authored point",
                ));
            }
            pins.push(id);
        }
        anchors.push(id);
    }
    if open {
        if anchors[0] == *path.vertices.last().unwrap() {
            path.vertices.reverse();
        }
        if anchors[0] != path.vertices[0]
            || *anchors.last().unwrap() != *path.vertices.last().unwrap()
            || landmarks.last().unwrap().point_index as usize != points.len() - 1
            || !landmarks[0].pinned
            || !landmarks.last().unwrap().pinned
        {
            return Err(invalid(
                "fit edge chain requires pinned endpoint landmarks at first and last authored points",
            ));
        }
    } else {
        let offset = path.vertices.iter().position(|v| *v == anchors[0]).unwrap();
        path.vertices.rotate_left(offset);
    }
    let ordered = |vertices: &[VertexId]| {
        let indices = anchors
            .iter()
            .map(|v| vertices.iter().position(|x| x == v).unwrap())
            .collect::<Vec<_>>();
        indices.windows(2).all(|v| v[0] < v[1])
    };
    if !ordered(&path.vertices) {
        if !open {
            path.vertices[1..].reverse();
        }
        if !ordered(&path.vertices) {
            return Err(invalid(
                "curve landmarks must follow authored traversal order",
            ));
        }
    }
    let points64 = points.iter().map(|v| v.map(f64::from)).collect::<Vec<_>>();
    let mut segments = Vec::with_capacity(points.len());
    for i in 0..points.len() - usize::from(open) {
        let length = distance(points64[i], points64[(i + 1) % points.len()]);
        if !length.is_finite() || length <= 0. {
            return Err(invalid(if open {
                "fit edge chain consecutive authored points must differ"
            } else {
                "fit loop curve consecutive points including closure must differ"
            }));
        }
        segments.push(length);
    }
    let mut targets = BTreeMap::new();
    let mut errors = BTreeMap::new();
    let mut indices = anchors
        .iter()
        .map(|v| path.vertices.iter().position(|x| x == v).unwrap())
        .collect::<Vec<_>>();
    indices.push(path.vertices.len());
    for span in 0..landmarks.len() - usize::from(open) {
        let a = landmarks[span].point_index as usize;
        let b = landmarks
            .get(span + 1)
            .map_or(points.len(), |v| v.point_index as usize);
        let count = indices[span + 1] - indices[span];
        // Each landmark interval owns its own arc chart. Unsampled detours in
        // other intervals must not perturb a local interval by prefix subtraction.
        let mut lengths = vec![0.];
        for &length in &segments[a..b] {
            lengths.push(lengths.last().unwrap() + length);
        }
        let total = *lengths.last().unwrap();
        for i in 0..count {
            let id = path.vertices[indices[span] + i];
            if i == 0 {
                targets.insert(id, points64[a]);
                errors.insert(id, 0.);
                continue;
            }
            let goal = total * i as f64 / count as f64;
            let j = lengths.partition_point(|&v| v <= goal).min(b - a) - 1;
            let t = (goal - lengths[j]) / segments[a + j];
            let left = points64[a + j];
            let right = points64[(a + j + 1) % points.len()];
            let target = std::array::from_fn(|k| left[k] + (right[k] - left[k]) * t);
            // Conservative forward-error allowance for lengths, naive positive
            // prefix sums, goal/subtraction and coordinate interpolation. Audit
            // against actual local geometry below, before f32 publication can
            // conceal arithmetic error in an already inaccurate f64 target.
            let coordinate_scale = left
                .into_iter()
                .chain(right)
                .map(f64::abs)
                .fold(0., f64::max);
            let error = f64::EPSILON * 32. * ((b - a + 4) as f64 * total + coordinate_scale);
            targets.insert(id, target);
            errors.insert(id, error);
        }
    }
    if open {
        targets.insert(*anchors.last().unwrap(), *points64.last().unwrap());
        errors.insert(*anchors.last().unwrap(), 0.);
    }
    Ok(CurveTargets {
        targets,
        pins,
        errors,
        strength,
    })
}

pub(crate) fn audit_fit_targets(
    source: &PolyMesh,
    fit: &CurveTargets,
    position: impl Fn(VertexId) -> [f64; 3],
) -> Result<(), ModelError> {
    let CurveTargets {
        targets,
        errors,
        strength,
        ..
    } = fit;
    let strength = *strength;
    for (&id, &error) in errors {
        let mut feature = f64::INFINITY;
        for edge in source.edges.values().filter(|e| e.vertices.contains(&id)) {
            let [a, b] = edge.vertices;
            feature = feature
                .min(distance(
                    source.vertices[&a].map(f64::from),
                    source.vertices[&b].map(f64::from),
                ))
                .min(distance(position(a), position(b)));
        }
        let motion = distance(targets[&id], source.vertices[&id].map(f64::from)) * strength;
        let dimension = if motion <= feature * 1e-12 {
            feature
        } else {
            feature.min(motion)
        };
        if error * strength > dimension * 1e-8 {
            return Err(unsupported(
                "curve fitting sampled span exceeds local arithmetic conditioning bound",
            ));
        }
    }
    Ok(())
}

pub(crate) fn build_fit(
    source: &PolyMesh,
    edges: &[EdgeId],
    points: &[[f32; 3]],
    landmarks: &[CurveLandmark],
    value: f32,
) -> Result<OperationPlan, ModelError> {
    let fit = fit_targets(source, edges, points, landmarks, value)?;
    audit_fit_targets(source, &fit, |v| {
        let old = source.vertices[&v].map(f64::from);
        fit.targets.get(&v).map_or(old, |target| {
            std::array::from_fn(|k| old[k] + (target[k] - old[k]) * fit.strength)
        })
    })?;
    finish(
        source,
        edges,
        fit.targets,
        Some(fit.pins),
        fit.strength,
        None,
    )
}

/// Fit an open chain with exact, pinned endpoint correspondence.
pub(crate) fn build_fit_chain(
    source: &PolyMesh,
    edges: &[EdgeId],
    points: &[[f32; 3]],
    landmarks: &[CurveLandmark],
    value: f32,
    deformation: Option<&ChainDeformation>,
) -> Result<OperationPlan, ModelError> {
    if deformation.is_some_and(|d| d.vertices.is_empty() || d.vertices.len() > 4096) {
        return Err(invalid(
            "fit edge chain deformation requires 1..4096 explicit region vertices",
        ));
    }
    if deformation.is_some()
        && (source.vertices.len() > 4096 || source.edges.len() > 8192 || source.faces.len() > 4096)
    {
        return Err(unsupported(
            "fit edge chain deformation source exceeds 4096 vertices, 8192 edges or 4096 faces",
        ));
    }
    let fit = curve_targets(source, edges, points, landmarks, value, true)?;
    audit_fit_targets(source, &fit, |v| {
        let old = source.vertices[&v].map(f64::from);
        // Region deformation has no boundary-only intermediate. Audit local
        // arithmetic against source features now and the solved geometry below.
        if deformation.is_some() {
            return old;
        }
        fit.targets.get(&v).map_or(old, |target| {
            std::array::from_fn(|k| old[k] + (target[k] - old[k]) * fit.strength)
        })
    })?;
    let mut plan = if let Some(deformation) = deformation {
        let selected = deformation
            .vertices
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if selected.len() != deformation.vertices.len()
            || fit.targets.keys().any(|v| !selected.contains(v))
        {
            return Err(invalid(
                "fit edge chain deformation region must contain every chain vertex without duplicates",
            ));
        }
        let pinned = fit.pins.iter().copied().collect::<BTreeSet<_>>();
        let targets = fit
            .targets
            .iter()
            .filter(|(v, _)| !pinned.contains(v))
            .map(|(&v, &p)| {
                let old = source.vertices[&v].map(f64::from);
                (
                    v,
                    std::array::from_fn(|k| old[k] + (p[k] - old[k]) * fit.strength),
                )
            })
            .collect();
        let mut plan = arap_deform::build_targets(
            source,
            &deformation.vertices,
            &fit.pins,
            &targets,
            &deformation.params,
        )?;
        // The exact source is canonical when all hard constraints are unchanged.
        // Validate the solver and parameters first, then avoid denormalization noise.
        if targets
            .iter()
            .all(|(&v, &target)| target == source.vertices[&v].map(f64::from))
        {
            let mut exact =
                detail_plan::finish(source, source.clone(), plan.output_roles, plan.provenance)?;
            exact.vertex_roles = plan.vertex_roles;
            exact.vertex_roles.insert("moved".into(), vec![]);
            exact.edge_roles = plan.edge_roles;
            plan = exact;
        }
        audit_fit_targets(source, &fit, |v| plan.topology.vertices[&v].map(f64::from))?;
        for (&v, &target) in &targets {
            let old = source.vertices[&v].map(f64::from);
            let motion = distance(old, target);
            let feature = source
                .edges
                .values()
                .filter(|e| e.vertices.contains(&v))
                .map(|e| {
                    let [a, b] = e.vertices;
                    distance(
                        source.vertices[&a].map(f64::from),
                        source.vertices[&b].map(f64::from),
                    )
                    .min(distance(
                        plan.topology.vertices[&a].map(f64::from),
                        plan.topology.vertices[&b].map(f64::from),
                    ))
                })
                .fold(f64::INFINITY, f64::min);
            if motion > feature * 1e-12
                && (boundary_extrude::represented(target, feature.min(motion))?
                    != plan.topology.vertices[&v]
                    || plan.topology.vertices[&v] == source.vertices[&v])
            {
                return Err(unsupported(
                    "fit edge chain movement unresolved at contour precision",
                ));
            }
        }
        plan.vertex_roles.insert("pins".into(), fit.pins.clone());
        plan.vertex_roles
            .insert("region".into(), deformation.vertices.clone());
        plan
    } else {
        finish(
            source,
            edges,
            fit.targets,
            Some(fit.pins),
            fit.strength,
            None,
        )?
    };
    plan.edge_roles.remove("loop");
    plan.edge_roles.insert(
        "chain".into(),
        edges
            .iter()
            .copied()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect(),
    );
    Ok(plan)
}

/// Optional explicit ARAP active vertex region. Exterior vertices remain fixed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChainDeformation {
    pub vertices: Vec<VertexId>,
    pub params: arap_deform::Params,
}
