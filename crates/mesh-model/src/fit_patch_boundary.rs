//! Contour-driven position-only deformation of one existing quad disk.
use super::*;

#[allow(clippy::too_many_arguments)]
pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    points: &[[f32; 3]],
    landmarks: &[loop_shaping::CurveLandmark],
    pins: &[VertexId],
    strength: f32,
    params: &arap_deform::Params,
) -> Result<OperationPlan, ModelError> {
    if source.vertices.len() > 4096 || source.edges.len() > 8192 || source.faces.len() > 4096 {
        return Err(unsupported(
            "fit patch boundary source exceeds 4096 vertices, 8192 edges or 4096 faces",
        ));
    }
    let selected: BTreeSet<_> = faces.iter().copied().collect();
    if faces.is_empty()
        || faces.len() > 256
        || selected.len() != faces.len()
        || selected.iter().any(|f| !source.faces.contains_key(f))
    {
        return Err(invalid(
            "fit patch boundary requires 1..256 distinct live faces",
        ));
    }
    let mut quads = vec![];
    for &f in &selected {
        let face = &source.faces[&f];
        if face.vertices.len() != 4 || !face.hole_starts.is_empty() || face.quad_diagonal.is_none()
        {
            return Err(unsupported(
                "fit patch boundary requires explicit-diagonal quads without holes",
            ));
        }
        quads.push(face.vertices.clone());
    }
    let (boundary, _) = quad_junction::disk(&quads, None)?;
    let vertices: BTreeSet<_> = quads.iter().flatten().copied().collect();
    let boundary_set: BTreeSet<_> = boundary.iter().copied().collect();
    let interior: BTreeSet<_> = vertices.difference(&boundary_set).copied().collect();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| interior.contains(v)))
    {
        return Err(unsupported(
            "fit patch boundary interior cannot be attached outside the selected disk",
        ));
    }
    let mut edges = vec![];
    for i in 0..boundary.len() {
        let pair = key([boundary[i], boundary[(i + 1) % boundary.len()]]);
        let edge = source
            .edges
            .iter()
            .find(|(_, e)| key(e.vertices) == pair)
            .ok_or_else(|| invalid("fit patch boundary missing source edge"))?;
        edges.push(*edge.0);
    }
    // Generate only targets: a boundary-only mesh need not be a valid candidate.
    let fit = loop_shaping::fit_targets(source, &edges, points, landmarks, strength)?;
    let mut pinned: BTreeSet<_> = pins.iter().copied().collect();
    if pinned.len() != pins.len() || pinned.iter().any(|v| !vertices.contains(v)) {
        return Err(invalid(
            "fit patch boundary pins must be distinct selected patch vertices",
        ));
    }
    pinned.extend(fit.pins.iter().copied());
    let mut targets = BTreeMap::new();
    for (&v, &target) in &fit.targets {
        let old = source.vertices[&v].map(f64::from);
        let target = std::array::from_fn(|k| old[k] + (target[k] - old[k]) * f64::from(strength));
        if pinned.contains(&v) {
            if target != old {
                return Err(invalid(
                    "fit patch boundary pinned boundary vertex must equal its fitted target",
                ));
            }
        } else {
            targets.insert(v, target);
        }
    }
    // ARAP's target adapter retains the existing solve, rigid constraints,
    // convergence, represented-feature and complete final-candidate audits.
    let mut plan = arap_deform::build_targets(
        source,
        &vertices.iter().copied().collect::<Vec<_>>(),
        &pinned.iter().copied().collect::<Vec<_>>(),
        &targets,
        params,
    )?;
    // Exact rest constraints admit the source itself with zero ARAP energy.
    // The normalized solve can otherwise publish denormalization roundoff near
    // zero (for example 2e-16 at a free vertex initially at the origin). Keep
    // this canonical result only for exactly unchanged constraints, after the
    // complete solver and parameter/geometry audits above have succeeded.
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
    loop_shaping::audit_fit_targets(source, &fit, |v| plan.topology.vertices[&v].map(f64::from))?;
    // Retain contour fitting's stronger travel-relative boundary placement audit.
    for (&v, &target) in &targets {
        let old = source.vertices[&v].map(f64::from);
        let distance = |a: [f64; 3], b: [f64; 3]| {
            a.iter()
                .zip(b)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt()
        };
        let mut feature = f64::INFINITY;
        for e in source.edges.values().filter(|e| e.vertices.contains(&v)) {
            let [a, b] = e.vertices;
            feature = feature
                .min(distance(
                    source.vertices[&a].map(f64::from),
                    source.vertices[&b].map(f64::from),
                ))
                .min(distance(
                    plan.topology.vertices[&a].map(f64::from),
                    plan.topology.vertices[&b].map(f64::from),
                ));
        }
        let motion = distance(old, target);
        if motion > feature * 1e-12
            && (boundary_extrude::represented(target, feature.min(motion))?
                != plan.topology.vertices[&v]
                || plan.topology.vertices[&v] == source.vertices[&v])
        {
            return Err(unsupported(
                "fit patch boundary movement is unresolved at contour precision",
            ));
        }
    }
    plan.output_roles
        .insert("patch".into(), selected.into_iter().collect());
    plan.vertex_roles
        .insert("boundary".into(), boundary_set.into_iter().collect());
    plan.vertex_roles
        .insert("interior".into(), interior.into_iter().collect());
    plan.vertex_roles
        .insert("pins".into(), pinned.into_iter().collect());
    plan.edge_roles.insert("loop".into(), edges);
    Ok(plan)
}
