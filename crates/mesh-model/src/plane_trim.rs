//! Selected closed-component trim with authored binary64 planes and exact,
//! independently bounded binary32 publication. Legacy PlaneCut is unchanged.
use super::*;
mod domain;
mod ideal_cap;
use num_rational::BigRational as R;
use num_traits::{Signed, Zero};
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plane<T = f64> {
    pub origin: [T; 3],
    pub normal: [T; 3],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum KeepSide {
    Positive,
    Negative,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<T = f64> {
    pub plane: Plane<T>,
    pub keep: KeepSide,
    pub cap: bool,
    pub material: u32,
    /// Exact L-infinity error from immutable rational targets to published f32.
    pub max_rounding_error: T,
}
fn r(v: f64) -> R {
    R::from_float(v).expect("validated finite binary64")
}
fn bounded(value: R) -> Result<R, ModelError> {
    if value.numer().bits() > 4096 || value.denom().bits() > 4096 {
        return Err(unsupported(
            "ordinary plane trim exact arithmetic exceeds 4096-bit bound",
        ));
    }
    Ok(value)
}
fn triangle_keys(triangles: &[[usize; 3]]) -> Vec<[usize; 3]> {
    let mut keys = triangles
        .iter()
        .map(|t| {
            let first = (0..3).min_by_key(|&i| t[i]).unwrap();
            [t[first], t[(first + 1) % 3], t[(first + 2) % 3]]
        })
        .collect::<Vec<_>>();
    keys.sort();
    keys
}
fn frozen_source(source: &PolyMesh) -> Result<precise::PreciseMeshV1, ModelError> {
    let mut working = precise::PreciseMeshV1::from(source);
    for (&id, face) in &source.faces {
        if face.vertices.len() == 4 && face.quad_diagonal.is_none() {
            let physical = triangle_keys(&face_triangles(source, face)?);
            working.faces.get_mut(&id).unwrap().quad_diagonal =
                Some(if physical == triangle_keys(&[[0, 1, 2], [0, 2, 3]]) {
                    QuadDiagonal::ZeroTwo
                } else if physical == triangle_keys(&[[0, 1, 3], [1, 2, 3]]) {
                    QuadDiagonal::OneThree
                } else {
                    return Err(unsupported(
                        "ordinary plane trim cannot freeze source quad triangles",
                    ));
                });
        }
        if triangle_keys(&face_triangles(source, face)?)
            != triangle_keys(&precise::face_indices(&working, &working.faces[&id])?)
        {
            return Err(unsupported(
                "ordinary plane trim working surface differs from source triangles",
            ));
        }
    }
    Ok(working)
}
/// Read an authored-plane section without baking or modifying an ordinary mesh.
///
/// The whole source must be an oriented manifold within the same source bounds
/// as `PlaneTrim`; unrelated ordinary polygons are retained unchanged. Targets
/// must contain simple triangles or quads and must be complete
/// closed components (1..2048 faces and at most 2048 physical triangles), each
/// strictly split by the plane, with no source vertex on it. Actual ordinary
/// quad triangles are frozen privately; no source records or IDs are changed.
///
/// The shared exact solver removes only rationally collinear stations, returns
/// 3..64 physical corners per rim / at most 64 total corners per region, and
/// preserves contributing source-face ancestry. Its deterministic orthonormal
/// frame depends only on the authored plane. World binary64 conversion and frame
/// roundtrip retain the solver's source-feature-relative 1e-12 bounds. This is a
/// report, not binary32 geometry publication or a new modeling session.
pub fn inspect_section(
    source: &PolyMesh,
    faces: &[FaceId],
    plane: &Plane,
) -> Result<precise::cutting::SectionReport, ModelError> {
    let input = domain::prepare(source, faces, plane, "ordinary section", None)?;
    precise::cutting::inspect_section(
        &input.working,
        faces,
        &precise::cutting::Plane {
            origin: plane.origin,
            normal: plane.normal,
        },
    )
}
fn transverse(
    source: &PolyMesh,
    faces: &[FaceId],
    plane: &Plane,
) -> Result<BTreeMap<VertexId, bool>, ModelError> {
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    let vertices = faces
        .iter()
        .flat_map(|id| source.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    if source
        .faces
        .iter()
        .any(|(id, f)| !selected.contains(id) && f.vertices.iter().any(|v| vertices.contains(v)))
    {
        return Err(unsupported(
            "ordinary plane trim needs complete source face components",
        ));
    }
    let mut owners = BTreeMap::<[VertexId; 2], Vec<FaceId>>::new();
    for id in faces {
        for (a, b) in source.faces[id].boundary_corner_pairs()? {
            owners
                .entry(key([
                    source.faces[id].vertices[a],
                    source.faces[id].vertices[b],
                ]))
                .or_default()
                .push(*id);
        }
    }
    let mut adjacent = BTreeMap::<FaceId, Vec<FaceId>>::new();
    for owners in owners.values() {
        let [a, b] = owners.as_slice() else {
            return Err(unsupported(
                "ordinary plane trim selected components must be closed",
            ));
        };
        adjacent.entry(*a).or_default().push(*b);
        adjacent.entry(*b).or_default().push(*a);
    }
    let normal = plane.normal.map(r);
    let origin = plane.origin.map(r);
    let offset = bounded((0..3).map(|k| &normal[k] * &origin[k]).sum())?;
    let mut signs = BTreeMap::new();
    for v in vertices {
        let p = source.vertices[&v].map(|x| r(f64::from(x)));
        let distance = bounded((0..3).map(|k| &normal[k] * &p[k]).sum::<R>() - &offset)?;
        if distance.is_zero() {
            return Err(unsupported(
                "ordinary plane trim requires transverse cuts away from source vertices",
            ));
        }
        signs.insert(v, distance.is_positive());
    }
    let mut unseen = selected;
    while let Some(start) = unseen.pop_first() {
        let mut pending = vec![start];
        let mut positive = false;
        let mut negative = false;
        while let Some(id) = pending.pop() {
            for v in &source.faces[&id].vertices {
                positive |= signs[v];
                negative |= !signs[v];
            }
            for next in &adjacent[&id] {
                if unseen.remove(next) {
                    pending.push(*next);
                }
            }
        }
        if !positive || !negative {
            return Err(unsupported(
                "ordinary plane trim must transversely split each selected component",
            ));
        }
    }
    Ok(signs)
}
// Binary search finite nonnegative binary32 encodings, whose bit ordering is
// numeric ordering. Compare exact dyadics/rationals at every step; this neither
// relies on rational->f64 rounding nor permits saturation beyond f32::MAX.
pub(crate) fn nearest_f32(value: &R) -> Result<f32, ModelError> {
    let magnitude = value.abs();
    if magnitude > r(f64::from(f32::MAX)) {
        return Err(unsupported(
            "ordinary plane trim target exceeds finite binary32",
        ));
    }
    if magnitude.is_zero() {
        return Ok(0.);
    }
    let (mut lo, mut hi) = (0u32, 0x7f7fffffu32);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if r(f64::from(f32::from_bits(mid))) <= magnitude {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut bits = lo;
    if lo < 0x7f7fffff {
        let below = &magnitude - r(f64::from(f32::from_bits(lo)));
        let above = r(f64::from(f32::from_bits(lo + 1))) - &magnitude;
        if above < below || above == below && lo & 1 != 0 {
            bits += 1;
        }
    }
    if value.is_negative() {
        bits |= 1 << 31;
    }
    Ok(f32::from_bits(bits))
}
fn feature(mesh: &precise::PreciseMeshV1, actual: Option<&PolyMesh>) -> Result<f64, ModelError> {
    let mut feature = f64::INFINITY;
    for face in mesh.faces.values() {
        for triangle in precise::face_indices(mesh, face)? {
            let p = triangle.map(|i| {
                let id = face.vertices[i];
                actual.map_or(mesh.vertices[&id], |m| m.vertices[&id].map(f64::from))
            });
            let minus = |a: [f64; 3], b: [f64; 3]| std::array::from_fn(|k| a[k] - b[k]);
            let normal = cross(minus(p[1], p[0]), minus(p[2], p[0]));
            let area = dot(normal, normal).sqrt();
            for i in 0..3 {
                let d = minus(p[i], p[(i + 1) % 3]);
                let length = dot(d, d).sqrt();
                feature = feature.min(length).min(area / length);
            }
        }
    }
    if !feature.is_finite() || feature <= 0. {
        return Err(unsupported(
            "ordinary plane trim has collapsed or unresolved local feature",
        ));
    }
    Ok(feature)
}
fn exact_normal(points: [[R; 3]; 3]) -> Result<[R; 3], ModelError> {
    let a = std::array::from_fn::<_, 3, _>(|k| &points[1][k] - &points[0][k]);
    let b = std::array::from_fn::<_, 3, _>(|k| &points[2][k] - &points[0][k]);
    Ok([
        bounded(&a[1] * &b[2] - &a[2] * &b[1])?,
        bounded(&a[2] * &b[0] - &a[0] * &b[2])?,
        bounded(&a[0] * &b[1] - &a[1] * &b[0])?,
    ])
}
fn audit_triangles(
    source: &PolyMesh,
    ideal: &precise::PreciseMeshV1,
    actual: &PolyMesh,
    targets: &BTreeMap<VertexId, [R; 3]>,
) -> Result<(), ModelError> {
    for (&id, expected) in &ideal.faces {
        let face = actual
            .faces
            .get(&id)
            .ok_or_else(|| invalid("ordinary plane trim missing physical result face"))?;
        let triangles = face_triangles(actual, face)?;
        if triangle_keys(&triangles) != triangle_keys(&precise::face_indices(ideal, expected)?) {
            return Err(unsupported(
                "ordinary plane trim publication changed a physical diagonal",
            ));
        }
        for triangle in triangles {
            let ids = triangle.map(|i| face.vertices[i]);
            let a = exact_normal(ids.map(|v| {
                targets
                    .get(&v)
                    .cloned()
                    .unwrap_or_else(|| source.vertices[&v].map(|x| r(f64::from(x))))
            }))?;
            let b = exact_normal(ids.map(|v| actual.vertices[&v].map(|x| r(f64::from(x)))))?;
            let d = bounded((0..3).map(|k| &a[k] * &b[k]).sum())?;
            let aa = bounded(a.iter().map(|x| x * x).sum())?;
            let bb = bounded(b.iter().map(|x| x * x).sum())?;
            if d <= R::zero()
                || bounded(&d * &d * R::from_integer(1_000_000_000_000u64.into()))?
                    <= bounded(aa * bb)?
            {
                return Err(unsupported(
                    "ordinary plane trim rounding inverts or ambiguously rotates a physical triangle",
                ));
            }
        }
    }
    Ok(())
}
// Private audit data is retained only for a combined ordinary parting build.
// The existing trim path performs the same work and drops these owned values.
pub(crate) struct ConversionAudit {
    pub(crate) ideal: precise::PreciseMeshV1,
    pub(crate) targets: BTreeMap<VertexId, [R; 3]>,
    pub(crate) precise_scale: f64,
    pub(crate) published_scale: f64,
}
pub(crate) fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    build_internal(source, faces, params, false, None).map(|(plan, _)| plan)
}
pub(crate) fn build_audited(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
    cap_work: &mut usize,
) -> Result<(OperationPlan, ConversionAudit), ModelError> {
    let (plan, audit) = build_internal(source, faces, params, true, Some(cap_work))?;
    Ok((plan, audit.expect("requested private trim audit")))
}
fn build_internal(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
    retain_audit: bool,
    cap_work: Option<&mut usize>,
) -> Result<(OperationPlan, Option<ConversionAudit>), ModelError> {
    let domain::Input {
        signs,
        working,
        selected_only,
    } = domain::prepare(
        source,
        faces,
        &params.plane,
        "ordinary plane trim",
        Some(params.max_rounding_error),
    )?;
    let protected_feature = if selected_only {
        domain::protected_feature(source, faces)?
    } else {
        f64::INFINITY
    };
    let precise::cutting::OrdinaryTrimData {
        plan: cut,
        targets,
        source_scale,
    } = precise::cutting::ordinary_trim_data(
        &working,
        faces,
        &precise::cutting::TrimParams {
            plane: precise::cutting::Plane {
                origin: params.plane.origin,
                normal: params.plane.normal,
            },
            keep: match params.keep {
                KeepSide::Positive => boolean::CutSide::Positive,
                KeepSide::Negative => boolean::CutSide::Negative,
            },
            cap: params.cap,
            material: params.material,
        },
        params.max_rounding_error,
        protected_feature,
    )?;
    let ideal = &cut.topology;
    let mut mesh = PolyMesh {
        game_attributes: ideal.game_attributes.clone(),
        vertices: BTreeMap::new(),
        faces: ideal.faces.clone(),
        edges: ideal.edges.clone(),
        next_id: ideal.next_id,
    };
    for (&id, &point) in &ideal.vertices {
        let actual = if let Some(&old) = source.vertices.get(&id) {
            if point.map(f64::to_bits) != old.map(|x| f64::from(x).to_bits()) {
                return Err(unsupported(
                    "ordinary plane trim attempted to move a retained source coordinate",
                ));
            }
            old
        } else {
            let target = targets
                .get(&id)
                .ok_or_else(|| invalid("ordinary plane trim missing exact target"))?;
            [
                nearest_f32(&target[0])?,
                nearest_f32(&target[1])?,
                nearest_f32(&target[2])?,
            ]
        };
        mesh.vertices.insert(id, actual);
    }
    if selected_only {
        domain::restore(source, faces, &signs, &mut mesh)?;
    }
    for (&id, old) in &source.vertices {
        let kept = signs
            .get(&id)
            .is_none_or(|positive| *positive == matches!(params.keep, KeepSide::Positive));
        if kept
            && mesh
                .vertices
                .get(&id)
                .is_none_or(|actual| actual.map(f32::to_bits) != old.map(f32::to_bits))
        {
            return Err(unsupported(
                "ordinary plane trim lost a retained source vertex identity",
            ));
        }
    }
    let selected_faces = faces.iter().copied().collect::<BTreeSet<_>>();
    for id in source.faces.keys() {
        if !selected_faces.contains(id) && !mesh.faces.contains_key(id) {
            return Err(unsupported(
                "ordinary plane trim removed an unselected source face",
            ));
        }
    }
    for (&id, old) in &source.faces {
        if let Some(face) = mesh.faces.get(&id) {
            let expected = working.faces.get(&id).unwrap_or(old);
            if face != expected
                || mesh.game_attributes.uv1.get(&id) != source.game_attributes.uv1.get(&id)
                || mesh.game_attributes.colors.get(&id) != source.game_attributes.colors.get(&id)
            {
                return Err(unsupported(
                    "ordinary plane trim kernel changed a retained source face",
                ));
            }
            // Restore signed-zero payloads and the original logical quad flag;
            // the private explicit diagonal only froze its existing triangles.
            mesh.faces.insert(id, old.clone());
            if let Some(field) = source.game_attributes.uv1.get(&id) {
                mesh.game_attributes.uv1.insert(id, field.clone());
            }
            if let Some(field) = source.game_attributes.colors.get(&id) {
                mesh.game_attributes.colors.insert(id, field.clone());
            }
        }
    }
    // Rational field arithmetic has no signed-zero payload. At corners that
    // reuse an original parent vertex, retain that exact authored sample after
    // verifying the shared kernel returned the same numerical field value.
    let cap_faces = cut.output_roles["caps"]
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    for (&id, parents) in &cut.provenance {
        if cap_faces.contains(&id) || source.faces.contains_key(&id) || parents.len() != 1 {
            continue;
        }
        let parent = &source.faces[&parents[0]];
        let face = mesh
            .faces
            .get_mut(&id)
            .ok_or_else(|| invalid("ordinary plane trim missing descendant face"))?;
        for (corner, vertex) in face.vertices.iter().enumerate() {
            let Some(original) = parent.vertices.iter().position(|v| v == vertex) else {
                continue;
            };
            if face.corner_uvs[corner] != parent.corner_uvs[original] {
                return Err(unsupported(
                    "ordinary plane trim changed a retained UV0 corner",
                ));
            }
            face.corner_uvs[corner] = parent.corner_uvs[original];
            if let Some(field) = source.game_attributes.uv1.get(&parents[0]) {
                let out = mesh
                    .game_attributes
                    .uv1
                    .get_mut(&id)
                    .ok_or_else(|| invalid("ordinary plane trim lost descendant UV1"))?;
                if out[corner] != field[original] {
                    return Err(unsupported(
                        "ordinary plane trim changed a retained UV1 corner",
                    ));
                }
                out[corner] = field[original];
            }
            if let Some(field) = source.game_attributes.colors.get(&parents[0]) {
                let out = mesh
                    .game_attributes
                    .colors
                    .get_mut(&id)
                    .ok_or_else(|| invalid("ordinary plane trim lost descendant color"))?;
                if out[corner] != field[original] {
                    return Err(unsupported(
                        "ordinary plane trim changed a retained color corner",
                    ));
                }
                out[corner] = field[original];
            }
        }
    }
    let surviving_pairs = mesh
        .faces
        .values()
        .map(|face| {
            face.boundary_corner_pairs().map(|pairs| {
                pairs
                    .into_iter()
                    .map(|(a, b)| key([face.vertices[a], face.vertices[b]]))
                    .collect::<Vec<_>>()
            })
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect::<BTreeSet<_>>();
    for (&id, old) in &source.edges {
        if let Some(actual) = mesh.edges.get(&id) {
            if actual.vertices != old.vertices
                || actual.seam != old.seam
                || actual.crease.to_bits() != old.crease.to_bits()
            {
                return Err(unsupported(
                    "ordinary plane trim changed a retained edge record or reused its identity",
                ));
            }
        } else if surviving_pairs.contains(&key(old.vertices)) {
            return Err(unsupported(
                "ordinary plane trim lost an unchanged source edge identity",
            ));
        }
    }
    if mesh.faces.len() > 16384 || mesh.vertices.len() > 32768 || mesh.edges.len() > 49152 {
        return Err(unsupported(
            "ordinary plane trim result exceeds 16384 faces, 32768 vertices or 49152 edges",
        ));
    }
    domain::triangles(&mesh, 32768, "ordinary plane trim result")?;
    let ideal_feature = feature(ideal, None)?;
    // The old full-source exact solver uses every output physical triangle in
    // its f64 publication bound. Restore that global bound for a selected-only
    // working domain before any binary32 conversion is accepted.
    if selected_only {
        let global_feature = ideal_feature.min(protected_feature);
        let bound = r(global_feature.min(source_scale) * 1e-12);
        for (&id, target) in &targets {
            let point = ideal.vertices[&id];
            if point.iter().any(|x| x.abs() > global_feature * 1e8) {
                return Err(unsupported(
                    "ordinary plane trim exact conversion exceeds global feature-relative coordinate range 1e8",
                ));
            }
            for k in 0..3 {
                if bounded((r(point[k]) - &target[k]).abs())? > bound {
                    return Err(unsupported(
                        "ordinary plane trim exact conversion exceeds global source/result feature-relative bound",
                    ));
                }
            }
        }
    }
    let scale = source_scale
        .min(ideal_feature)
        .min(feature(ideal, Some(&mesh))?)
        .min(protected_feature);
    let own = r(params.max_rounding_error);
    let relative = r(scale * 2e-6);
    let used = mesh
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let mut rounded = BTreeMap::<[u32; 3], [R; 3]>::new();
    for id in used {
        let point = mesh.vertices[&id];
        let exact = targets
            .get(&id)
            .cloned()
            .unwrap_or_else(|| source.vertices[&id].map(|x| r(f64::from(x))));
        let key = point.map(|x| if x == 0. { 0 } else { x.to_bits() });
        if rounded
            .insert(key, exact.clone())
            .is_some_and(|old| old != exact)
        {
            return Err(unsupported(
                "ordinary plane trim distinct exact vertices collapse under binary32 conversion",
            ));
        }
        if targets.contains_key(&id) {
            for k in 0..3 {
                let error = bounded((r(f64::from(point[k])) - &exact[k]).abs())?;
                if error > own || error > relative || f64::from(point[k]).abs() > scale * 1e8 {
                    let displacement =
                        num_traits::ToPrimitive::to_f64(&error).unwrap_or(f64::INFINITY);
                    return Err(unsupported(format!(
                        "ordinary plane trim binary32 conversion exceeds authored L-infinity or local feature bound: vertex={} axis={k} error={displacement:e} authored_limit={:e} local_limit={:e} coordinate={:e} coordinate_limit={:e}",
                        id.0,
                        params.max_rounding_error,
                        scale * 2e-6,
                        f64::from(point[k]),
                        scale * 1e8,
                    )));
                }
            }
        }
    }
    audit_triangles(source, ideal, &mesh, &targets)?;
    if let Some(work) = cap_work {
        ideal_cap::audit_with_work(
            source,
            faces,
            ideal,
            &cap_faces,
            &targets,
            &params.plane,
            work,
        )?;
    } else {
        ideal_cap::audit(source, faces, ideal, &cap_faces, &targets, &params.plane)?;
    }
    merge_vertices::manifold(&mesh)
        .map_err(|e| unsupported(format!("ordinary plane trim result manifold: {e}")))?;
    validate(&mesh)?;
    if params.cap {
        let result_faces = cut.output_roles["faces"]
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        let mut selected = mesh.clone();
        selected.faces.retain(|id, _| result_faces.contains(id));
        selected
            .game_attributes
            .uv1
            .retain(|id, _| result_faces.contains(id));
        selected
            .game_attributes
            .colors
            .retain(|id, _| result_faces.contains(id));
        prune(&mut selected);
        selected.edges.retain(|_, edge| {
            edge.vertices
                .iter()
                .all(|v| selected.vertices.contains_key(v))
        });
        solid_orientation::certify(&selected)?;
    }
    let mut roles = cut.output_roles;
    if selected_only {
        roles.insert(
            "untouched".into(),
            source
                .faces
                .keys()
                .filter(|id| !selected_faces.contains(*id))
                .copied()
                .collect(),
        );
    }
    let mut plan = game::explicit_plan(source, mesh, roles)?;
    plan.provenance.extend(cut.provenance);
    plan.literal_positions = true;
    let audit = retain_audit.then(|| ConversionAudit {
        ideal: cut.topology,
        targets,
        precise_scale: source_scale.min(ideal_feature).min(protected_feature),
        published_scale: scale,
    });
    Ok((plan, audit))
}
/// Proven on-source edge lineage for a validated literal trim plan and its
/// post-validated executor output. Existing IDs map only to themselves. A cut
/// edge is identity-anchored at its retained endpoint and at the exact plane
/// intersection; cap ancestry and unrelated same-position geometry are excluded.
pub fn edge_descendants(
    plan: &OperationPlan,
    output: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
    requested: &BTreeSet<EdgeId>,
) -> Result<BTreeMap<EdgeId, Vec<EdgeId>>, ModelError> {
    if requested.len().saturating_mul(output.edges.len()) > 4_000_000 {
        return Err(unsupported(
            "ordinary plane trim edge ancestry exceeds 4m pair budget",
        ));
    }
    if requested.is_empty() {
        return Ok(BTreeMap::new());
    }
    if plan.source.faces.len() > 4096
        || plan.source.vertices.len() > 16384
        || plan.source.edges.len() > 32768
        || output.faces.len() > 16384
        || output.vertices.len() > 32768
        || output.edges.len() > 49152
    {
        return Err(unsupported(
            "ordinary plane trim edge ancestry exceeds source/result domain bounds",
        ));
    }

    if !plan.literal_positions
        || params
            .plane
            .origin
            .iter()
            .chain(&params.plane.normal)
            .any(|v| !v.is_finite())
        || params.plane.normal == [0.; 3]
        || !params.max_rounding_error.is_finite()
        || params.max_rounding_error < 0.
    {
        return Err(invalid(
            "ordinary plane trim ancestry requires its validated literal plan and finite controls",
        ));
    }
    let source = &plan.source;
    let selected = faces.iter().copied().collect::<BTreeSet<_>>();
    if faces.is_empty()
        || faces.len() > 2048
        || selected.len() != faces.len()
        || faces.iter().any(|f| !source.faces.contains_key(f))
    {
        return Err(invalid(
            "ordinary plane trim ancestry requires its selected source faces",
        ));
    }
    let mut source_owners = BTreeMap::<[VertexId; 2], BTreeSet<FaceId>>::new();
    for (&id, face) in &source.faces {
        for (a, b) in face.boundary_corner_pairs()? {
            source_owners
                .entry(key([face.vertices[a], face.vertices[b]]))
                .or_default()
                .insert(id);
        }
    }
    let output_pairs = output
        .edges
        .iter()
        .map(|(&id, e)| (key(e.vertices), id))
        .collect::<BTreeMap<_, _>>();
    if output_pairs.len() != output.edges.len() {
        return Err(invalid(
            "ordinary plane trim ancestry has ambiguous output edge records",
        ));
    }
    let mut output_owners = BTreeMap::<EdgeId, Vec<FaceId>>::new();
    for (&id, face) in &output.faces {
        for (a, b) in face.boundary_corner_pairs()? {
            let edge = output_pairs
                .get(&key([face.vertices[a], face.vertices[b]]))
                .ok_or_else(|| invalid("ordinary plane trim ancestry missing output edge"))?;
            output_owners.entry(*edge).or_default().push(id);
        }
    }
    let caps = plan
        .output_roles
        .get("caps")
        .ok_or_else(|| invalid("ordinary plane trim ancestry missing cap domain"))?
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    let normal = params.plane.normal.map(r);
    let origin = params.plane.origin.map(r);
    let offset = bounded((0..3).map(|k| &normal[k] * &origin[k]).sum())?;
    let same_edge = |a: &PolyEdge, b: &PolyEdge| {
        a.vertices == b.vertices && a.seam == b.seam && a.crease.to_bits() == b.crease.to_bits()
    };
    let mut result = BTreeMap::new();
    for (&id, old) in source.edges.iter().filter(|(id, _)| requested.contains(id)) {
        let [Some(a), Some(b)] = old.vertices.map(|v| source.vertices.get(&v).copied()) else {
            return Err(invalid(
                "ordinary plane trim ancestry source edge has a missing position",
            ));
        };
        let source_positions = [a, b];
        if source_positions.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid(
                "ordinary plane trim ancestry source edge has a nonfinite position",
            ));
        }
        if let Some(edge) = output.edges.get(&id) {
            if !same_edge(edge, old)
                || !plan
                    .topology
                    .edges
                    .get(&id)
                    .is_some_and(|e| same_edge(e, old))
                || old.vertices.iter().zip(source_positions).any(|(v, old)| {
                    output
                        .vertices
                        .get(v)
                        .is_none_or(|p| p.map(f32::to_bits) != old.map(f32::to_bits))
                })
            {
                return Err(invalid(
                    "ordinary plane trim ancestry changed a preserved edge record",
                ));
            }
            result.insert(id, vec![id]);
            continue;
        }
        if plan.topology.edges.contains_key(&id) {
            return Err(invalid(
                "ordinary plane trim ancestry lost a preserved edge identity",
            ));
        }
        let owners = source_owners
            .get(&key(old.vertices))
            .ok_or_else(|| invalid("ordinary plane trim ancestry missing source owner"))?;
        if owners.is_disjoint(&selected) {
            return Err(invalid(
                "ordinary plane trim ancestry cannot remap a protected component",
            ));
        }
        if owners.len() != 2 || !owners.is_subset(&selected) {
            return Err(invalid(
                "ordinary plane trim ancestry requires complete closed source components",
            ));
        }
        let points = source_positions.map(|p| p.map(|x| r(f64::from(x))));
        let distance = points
            .each_ref()
            .map(|p| bounded((0..3).map(|k| &normal[k] * &p[k]).sum::<R>() - &offset))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        if distance.iter().any(R::is_zero) {
            return Err(unsupported(
                "ordinary plane trim ancestry requires transverse source edges",
            ));
        }
        let kept = distance
            .iter()
            .map(|d| d.is_positive() == matches!(params.keep, KeepSide::Positive))
            .collect::<Vec<_>>();
        if kept[0] && kept[1] {
            return Err(invalid(
                "ordinary plane trim ancestry lost a wholly retained edge",
            ));
        }
        if !kept[0] && !kept[1] {
            result.insert(id, vec![]);
            continue;
        }
        let retained_index = usize::from(!kept[0]);
        let retained = old.vertices[retained_index];
        if output.vertices.get(&retained).is_none_or(|p| {
            p.map(f32::to_bits) != source_positions[retained_index].map(f32::to_bits)
        }) {
            return Err(invalid(
                "ordinary plane trim ancestry lost its retained endpoint",
            ));
        }
        let t = bounded(&distance[0] / (&distance[0] - &distance[1]))?;
        let target = std::array::from_fn::<_, 3, _>(|k| {
            &points[0][k] + &t * (&points[1][k] - &points[0][k])
        });
        let rounded = [
            nearest_f32(&target[0])?,
            nearest_f32(&target[1])?,
            nearest_f32(&target[2])?,
        ];
        if (0..3)
            .any(|k| (r(f64::from(rounded[k])) - &target[k]).abs() > r(params.max_rounding_error))
        {
            return Err(unsupported(
                "ordinary plane trim ancestry target exceeds authored rounding bound",
            ));
        }
        let mut children = vec![];
        for (&child, edge) in &output.edges {
            let other = if edge.vertices[0] == retained {
                edge.vertices[1]
            } else if edge.vertices[1] == retained {
                edge.vertices[0]
            } else {
                continue;
            };
            if other.0 < source.next_id
                || source.vertices.contains_key(&other)
                || !output
                    .vertices
                    .get(&other)
                    .is_some_and(|p| p.map(f32::to_bits) == rounded.map(f32::to_bits))
                || !plan
                    .topology
                    .vertices
                    .get(&other)
                    .is_some_and(|p| p.map(f32::to_bits) == rounded.map(f32::to_bits))
                || !plan
                    .topology
                    .edges
                    .get(&child)
                    .is_some_and(|e| same_edge(e, edge))
            {
                continue;
            }
            let mut parents = BTreeSet::new();
            let mut on_source = true;
            for face in output_owners.get(&child).into_iter().flatten() {
                if caps.contains(face) || output.faces.get(face) != plan.topology.faces.get(face) {
                    on_source = false;
                    break;
                }
                match plan.provenance.get(face).map(Vec::as_slice) {
                    Some([parent]) if owners.contains(parent) => {
                        parents.insert(*parent);
                    }
                    _ => {
                        on_source = false;
                        break;
                    }
                }
            }
            if on_source && &parents == owners {
                children.push(child);
            }
        }
        if children.len() != 1 {
            return Err(invalid(
                "ordinary plane trim ancestry has no unique proven source-edge descendant",
            ));
        }
        result.insert(id, children);
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigInt;
    #[test]
    fn finite_binary32_nearest_is_exact_at_ties_subnormals_and_range_edges() {
        let third = R::new(1.into(), 3.into());
        assert_eq!(nearest_f32(&third).unwrap().to_bits(), 0x3eaaaaab);
        assert_eq!(nearest_f32(&(-&third)).unwrap().to_bits(), 0xbeaaaaab);
        let one = 1f32;
        let next = one.next_up();
        let after = next.next_up();
        let midpoint = (&r(f64::from(one)) + r(f64::from(next))) / R::from_integer(2.into());
        assert_eq!(nearest_f32(&midpoint).unwrap().to_bits(), one.to_bits());
        let midpoint = (&r(f64::from(next)) + r(f64::from(after))) / R::from_integer(2.into());
        assert_eq!(nearest_f32(&midpoint).unwrap().to_bits(), after.to_bits());
        let half_subnormal = R::new(1.into(), BigInt::from(1) << 150usize);
        assert_eq!(nearest_f32(&half_subnormal).unwrap().to_bits(), 0);
        assert_eq!(nearest_f32(&(-half_subnormal)).unwrap().to_bits(), 1 << 31);
        assert_eq!(nearest_f32(&r(f64::from(f32::MAX))).unwrap(), f32::MAX);
        let invisible = R::new(1.into(), BigInt::from(1) << 200usize);
        assert!(nearest_f32(&(r(f64::from(f32::MAX)) + &invisible)).is_err());
        assert!(nearest_f32(&(-r(f64::from(f32::MAX)) - &invisible)).is_err());
        // A perturbation below binary64 resolution still chooses the correct
        // side of a binary32 midpoint; no intermediate f64 rounding is trusted.
        let midpoint = (r(f64::from(one)) + r(f64::from(next))) / R::from_integer(2.into());
        assert_eq!(nearest_f32(&(&midpoint + &invisible)).unwrap(), next);
        assert_eq!(nearest_f32(&(&midpoint - &invisible)).unwrap(), one);
    }
}
