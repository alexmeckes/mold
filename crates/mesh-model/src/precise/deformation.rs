//! Shared publication contract for bounded, topology-preserving precise edits.
use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_plan(
    source: &PreciseMeshV1,
    faces: &[FaceId],
    pins: &[VertexId],
    targets: &BTreeMap<VertexId, [f64; 3]>,
    max_motion: f64,
    max_distance: f64,
    feature_scale: f64,
) -> Result<PreciseOperationPlanV1, ModelError> {
    validate(source)?;
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if selected.is_empty()
        || selected.len() != faces.len()
        || selected.iter().any(|f| !source.faces.contains_key(f))
        || [max_motion, max_distance]
            .iter()
            .any(|x| !x.is_finite() || *x <= 0. || *x > 1e6)
        || !feature_scale.is_finite()
        || feature_scale <= 0.
    {
        return Err(invalid(
            "precise deformation requires unique live faces and finite positive bounded motion/distance",
        ));
    }
    let polygons = faces
        .iter()
        .map(|f| source.faces[f].vertices.clone())
        .collect::<Vec<_>>();
    let (boundary, _) = quad_junction::disk(&polygons, None)?;
    let vertices = polygons.iter().flatten().copied().collect::<BTreeSet<_>>();
    let pinned = pins.iter().copied().collect::<BTreeSet<_>>();
    if pinned.len() != pins.len() || !pinned.is_subset(&vertices) {
        return Err(invalid(
            "precise deformation pins must be unique selected vertices",
        ));
    }
    let exterior = source
        .faces
        .iter()
        .filter(|(f, _)| !selected.contains(f))
        .flat_map(|(_, f)| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let fixed = boundary
        .iter()
        .copied()
        .chain(pinned.iter().copied())
        .chain(exterior)
        .collect::<BTreeSet<_>>();
    let mut topology = source.clone();
    for (&v, &p) in targets {
        if !vertices.contains(&v) || p.iter().any(|x| !x.is_finite()) {
            return Err(invalid(
                "precise deformation target must name a live selected vertex with finite coordinates",
            ));
        }
        if fixed.contains(&v) && p.map(f64::to_bits) != source.vertices[&v].map(f64::to_bits) {
            return Err(invalid(
                "precise deformation cannot move boundary, pins or exterior vertices",
            ));
        }
        topology.vertices.insert(v, p);
    }
    validate(&topology)?;
    let scale = feature_scale.min(dimensional::feature(
        &topology,
        &topology.faces.keys().copied().collect::<Vec<_>>(),
    )?);
    if vertices.iter().any(|v| {
        topology.vertices[v]
            .iter()
            .chain(source.vertices[v].iter())
            .any(|x| x.abs() > scale * 1e8)
    }) {
        return Err(unsupported(
            "precise deformation coordinate/feature conditioning exceeds 1e8",
        ));
    }
    let mut positions = Vec::new();
    for (&vertex, &target) in targets {
        let anchor = source.vertices[&vertex];
        if anchor.map(f64::to_bits) == target.map(f64::to_bits) {
            continue;
        }
        let delta = sub(target, anchor);
        let residual = delta.map(|x| x as f32);
        let offset = std::array::from_fn(|k| (delta[k] - f64::from(residual[k])) as f32);
        positions.push(PrecisePositionRecipeV1 {
            vertex,
            anchor_vertex: vertex,
            anchor,
            residual,
            offset,
            target,
            max_error: scale * 2e-6,
        });
    }
    let moved = positions.iter().map(|r| r.vertex).collect();
    let plan = PreciseOperationPlanV1 {
        authored_anchors: BTreeMap::new(),
        source: source.clone(),
        topology,
        positions,
        geometry_checks: vec![],
        audit: Some(PreciseAuditV1 {
            source_faces: faces.to_vec(),
            output_faces: faces.to_vec(),
            coarse_targets: targets.clone(),
            coarse_scale: scale,
            max_distance,
            max_motion,
            motion_origins: BTreeMap::new(),
        }),
        output_roles: BTreeMap::from([("faces".into(), faces.to_vec())]),
        vertex_roles: BTreeMap::from([
            ("moved".into(), moved),
            ("pinned".into(), pinned.into_iter().collect()),
            ("boundary".into(), boundary),
        ]),
        edge_roles: BTreeMap::new(),
        provenance: faces.iter().map(|&f| (f, vec![f])).collect(),
    };
    validate_plan(&plan)?;
    dimensional::publication_audit(&plan, &plan.topology)?;
    Ok(plan)
}
