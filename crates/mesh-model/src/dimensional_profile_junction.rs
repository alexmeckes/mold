//! Dimension-controlled bounded T/Y/X profile junction disks.
//! The complete selected boundary, including incoming sections, stays exact.
//! The center fan and its first collar are rebuilt. Dimensional guides affect
//! selected interior controls; inverse-normal routes leave unclaimed controls
//! unchanged before core reconstruction. Incoming mouths and the exterior stay exact.
//! This is not a general full-profile remesher or a continuity solver.
//!
//! `shape` resolves the source layout and audits coarse guide placement. Legacy
//! guide mapping and physical band targets live in `sections`; `normal_sections`
//! transports station edits through the inverse map in `normal_chart`. `core`
//! constructs the central patch. This entry point composes those stages and
//! checks the complete result against the original source.
use super::*;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundNormalPolicy {
    #[default]
    HitTriangle,
    AreaWeightedGeometric,
}
impl BackgroundNormalPolicy {
    pub fn is_default(&self) -> bool {
        *self == Self::HitTriangle
    }
}

/// Background coordinate interpretation. The default preserves existing replay.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundMapping {
    #[default]
    Nearest,
    NormalOffset,
}
impl BackgroundMapping {
    pub fn is_default(&self) -> bool {
        *self == Self::Nearest
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhysicalBands {
    /// Nine inclusive contiguous spans: transition, collar, wall, floor collar, floor, and the mirrored four bands.
    pub spans: [[u32; 2]; 9],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Incoming<S = f64> {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bands: Option<PhysicalBands>,
    pub boundary_start: u32,
    pub boundary_count: u32,
    /// Interior target lip-to-lip width in legacy mode; with explicit physical
    /// bands, width between virtual sharp wall/shoulder corners before filleting.
    /// The existing incoming mouth stays fixed.
    pub width: S,
    /// Signed floor depth: positive recesses, negative raised profiles.
    pub depth: S,
    /// Radius of the rounded upper shoulder; bounded by width/4 and abs(depth).
    pub shoulder_radius: S,
    /// Distance inward from the fixed mouth over which dimensions take effect.
    pub blend_length: S,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Params<S = f64> {
    #[serde(default, skip_serializing_if = "BackgroundMapping::is_default")]
    pub background_mapping: BackgroundMapping,
    #[serde(default, skip_serializing_if = "BackgroundNormalPolicy::is_default")]
    pub background_normal: BackgroundNormalPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<character_topology::ReferenceSurface>,
    pub boundary_anchor: [S; 3],
    pub center_anchor: [S; 3],
    /// Exactly one radial neighbor within anchor_tolerance; starts oriented pairing.
    pub radial_anchor: [S; 3],
    /// Maximum ideal and represented motion of original coarse dimensional
    /// controls and corresponding alternating-core vertices. Generated quartet
    /// grids have no vertex correspondence and use max_distance instead.
    pub max_motion: S,
    pub iterations: u32,
    /// Maximum remaining positive corner-area deficit divided by the squared
    /// shortest core-boundary edge. The generated area target is the larger of
    /// 0.01 times that square and a conservative world-coordinate f32 spacing
    /// times the longest core edge; this does not relax final precision audits.
    /// For fans above ten, this instead bounds the generated quartet grid's
    /// represented harmonic fixed-point residual divided by minimum edge length.
    /// Actual represented convexity, contact and distance checks remain mandatory.
    pub tolerance: S,
    pub anchor_tolerance: S,
    /// Alternating pairing phase for six/ eight/ten fans; one boundary-station
    /// orientation shift for generated twelve/fourteen/sixteen-fan quartet grids.
    pub phase: u32,
    pub max_distance: S,
    pub incoming: Vec<Incoming<S>>,
}

pub fn build(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    validate_controls(faces, params)?;
    if params
        .incoming
        .iter()
        .any(|s| s.bands.is_some() != params.background.is_some())
    {
        return Err(invalid(
            "dimensional background requires explicit physical bands on every incoming section",
        ));
    }
    if params.background.is_none()
        && params.background_normal != BackgroundNormalPolicy::HitTriangle
    {
        return Err(invalid(
            "dimensional geometric normal policy requires an explicit background",
        ));
    }
    if params.background_mapping == BackgroundMapping::NormalOffset
        && (params.background.is_none()
            || params.background_normal != BackgroundNormalPolicy::AreaWeightedGeometric)
    {
        return Err(invalid(
            "normal_offset mapping requires background and area_weighted_geometric normals",
        ));
    }
    let stage = shape::prepare(source, faces, params)?;
    let mut staged_params = params.clone();
    staged_params.center_anchor = stage.mesh.vertices[&stage.center].map(f64::from);
    staged_params.radial_anchor = stage.mesh.vertices[&stage.radial].map(f64::from);
    let mut plan = build_core(&stage.mesh, source, faces, &staged_params)?;
    let retired = stage
        .controls
        .iter()
        .copied()
        .filter(|v| !plan.topology.vertices.contains_key(v))
        .collect::<Vec<_>>();
    let generated = &plan.vertex_roles["interior"];
    let alternating = faces
        .iter()
        .filter(|id| source.faces[id].vertices.contains(&stage.center))
        .count()
        <= 10;
    if alternating {
        if generated.len() != retired.len() {
            return Err(invalid(
                "dimensional alternating core lost source correspondence",
            ));
        }
        for (&v, &origin) in generated.iter().zip(&retired) {
            let delta = std::array::from_fn(|k| {
                f64::from(plan.topology.vertices[&v][k]) - f64::from(source.vertices[&origin][k])
            });
            if dot(delta, delta).sqrt() > params.max_motion {
                return Err(unsupported(
                    "dimensional composed core exceeds original-source max_motion",
                ));
            }
        }
    }
    let final_faces = plan.output_roles["patch"].clone();
    quad_patch_replace::audit_distance(
        source,
        faces,
        &plan.topology,
        &final_faces,
        floor(params.max_distance)?,
    )
    .map_err(|e| context(e, "composed distance audit"))?;
    let controls = final_faces
        .iter()
        .flat_map(|id| plan.topology.faces[id].vertices.iter().copied())
        .filter(|v| !plan.vertex_roles["boundary"].contains(v))
        .collect::<BTreeSet<_>>();
    plan.vertex_roles
        .insert("dimension_controls".into(), controls.into_iter().collect());
    let mut completed =
        detail_plan::finish(source, plan.topology, plan.output_roles, plan.provenance)?;
    completed.vertex_roles = plan.vertex_roles;
    completed.edge_roles = plan.edge_roles;
    Ok(completed)
}
fn validate_controls(faces: &[FaceId], params: &Params) -> Result<(), ModelError> {
    if faces.is_empty()
        || faces.len() > 256
        || params.phase > 1
        || !(1..=4096).contains(&params.iterations)
        || !params.tolerance.is_finite()
        || params.tolerance <= 0.
        || params.tolerance > 1.
        || !params.max_motion.is_finite()
        || params.max_motion <= 0.
        || params.max_motion > 1e6
        || !(3..=4).contains(&params.incoming.len())
        || params.incoming.iter().any(|s| {
            [s.width, s.shoulder_radius, s.blend_length]
                .iter()
                .any(|x| !x.is_finite() || *x <= 0. || *x > 1e6)
                || !s.depth.is_finite()
                || s.depth == 0.
                || s.depth.abs() > 1e6
                || s.shoulder_radius > s.width * 0.25
                || s.shoulder_radius > s.depth.abs()
        })
        || !params.anchor_tolerance.is_finite()
        || params.anchor_tolerance <= 0.
        || !params.max_distance.is_finite()
        || params.max_distance <= 0.
        || params.max_distance > 1e6
        || params
            .boundary_anchor
            .iter()
            .chain(&params.center_anchor)
            .chain(&params.radial_anchor)
            .any(|x| !x.is_finite())
    {
        return Err(invalid(
            "profile junction requires 1..256 distinct quads, three or four dimensional incoming sections, phase 0 or 1, finite anchors and positive bounded tolerances",
        ));
    }
    Ok(())
}

fn build_core(
    source: &PolyMesh,
    original_source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<OperationPlan, ModelError> {
    validate_controls(faces, params)?;
    boundary_extrude::source_budget(source)?;
    let selected = select_faces(source, faces)?;
    if selected.len() != faces.len() {
        return Err(invalid("profile junction source faces must be distinct"));
    }
    let original = selected
        .iter()
        .map(|id| {
            let f = &source.faces[id];
            if f.vertices.len() != 4 || !f.hole_starts.is_empty() {
                return Err(unsupported(
                    "profile junction requires source quads without holes",
                ));
            }
            Ok(f.vertices.clone())
        })
        .collect::<Result<Vec<_>, ModelError>>()?;
    let (mut boundary, _) = quad_junction::disk(&original, None)?;
    let unique_anchor = |ids: &[VertexId], anchor: [f64; 3]| -> Result<VertexId, ModelError> {
        let mut ranked = ids
            .iter()
            .map(|&v| {
                let d = std::array::from_fn(|k| f64::from(source.vertices[&v][k]) - anchor[k]);
                (dot(d, d), v)
            })
            .collect::<Vec<_>>();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        if ranked
            .iter()
            .filter(|(d, _)| *d <= params.anchor_tolerance.powi(2))
            .count()
            != 1
        {
            return Err(invalid(
                "profile junction anchors must match exactly one source vertex within tolerance",
            ));
        }
        Ok(ranked[0].1)
    };
    let anchor = unique_anchor(&boundary, params.boundary_anchor)?;
    let start = boundary.iter().position(|v| *v == anchor).unwrap();
    boundary.rotate_left(start);
    let bset = boundary.iter().copied().collect::<BTreeSet<_>>();
    let all = original.iter().flatten().copied().collect::<BTreeSet<_>>();
    let interior = all.difference(&bset).copied().collect::<Vec<_>>();
    let interior_set = interior.iter().copied().collect::<BTreeSet<_>>();
    if source.faces.iter().any(|(id, face)| {
        !selected.contains(id) && face.vertices.iter().any(|v| interior_set.contains(v))
    }) {
        return Err(unsupported(
            "dimensional junction selected interior vertices require complete source face fans",
        ));
    }
    let center = unique_anchor(&interior, params.center_anchor)?;
    let mut star = original
        .iter()
        .filter(|q| q.contains(&center))
        .map(|q| {
            let mut q = q.clone();
            let i = q.iter().position(|v| *v == center).unwrap();
            q.rotate_left(i);
            q
        })
        .collect::<Vec<_>>();
    let spokes = star.len();
    if !(6..=16).contains(&spokes) || spokes % 2 != 0 {
        return Err(unsupported(
            "profile junction requires a complete even six-to-sixteen-quad interior star",
        ));
    }
    // Anchor ordering in topology, independent of face input ordering.
    let radial = unique_anchor(
        &star.iter().map(|q| q[1]).collect::<Vec<_>>(),
        params.radial_anchor,
    )?;
    let initial = star.iter().position(|q| q[1] == radial).unwrap();
    let mut ordered = vec![star.remove(initial)];
    while !star.is_empty() {
        let next = star
            .iter()
            .position(|q| q[1] == ordered.last().unwrap()[3])
            .ok_or_else(|| unsupported("profile junction star must form one oriented fan"))?;
        ordered.push(star.remove(next));
    }
    if ordered.last().unwrap()[3] != ordered[0][1] {
        return Err(unsupported("profile junction star must close"));
    }
    // One complete edge-adjacent collar around the central star. This small
    // core alone is replaced; the selected full-profile disk has its own cap.
    let star_pairs = ordered
        .iter()
        .flat_map(|q| (0..4).map(move |i| key([q[i], q[(i + 1) % 4]])))
        .collect::<BTreeSet<_>>();
    let core_faces = selected
        .iter()
        .filter(|id| {
            let q = &source.faces[id].vertices;
            (0..4).any(|i| star_pairs.contains(&key([q[i], q[(i + 1) % 4]])))
        })
        .copied()
        .collect::<Vec<_>>();
    if core_faces.len() > 64 {
        return Err(unsupported(
            "profile junction generated core exceeds 64 faces",
        ));
    }
    let core_original = core_faces
        .iter()
        .map(|id| source.faces[id].vertices.clone())
        .collect::<Vec<_>>();
    let (mut core_boundary, _) = quad_junction::disk(&core_original, None)?;
    if spokes > 10 {
        let origin = source.vertices[&center].map(f64::from);
        let direction = std::array::from_fn(|k| f64::from(source.vertices[&radial][k]) - origin[k]);
        let alignment = |v: VertexId| {
            let d = std::array::from_fn(|k| f64::from(source.vertices[&v][k]) - origin[k]);
            dot(d, direction) / dot(d, d).sqrt()
        };
        let start = core_boundary
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| alignment(**a).total_cmp(&alignment(**b)).then(b.cmp(a)))
            .unwrap()
            .0;
        let start = (start + params.phase as usize) % core_boundary.len();
        core_boundary.rotate_left(start);
    }
    let core_boundary_set = core_boundary.iter().copied().collect::<BTreeSet<_>>();
    let core_all = core_original
        .iter()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>();
    let core_interior = core_all
        .difference(&core_boundary_set)
        .copied()
        .collect::<Vec<_>>();
    if !core_interior.contains(&center) || !core_boundary_set.is_disjoint(&bset) {
        return Err(unsupported(
            "profile junction requires a complete interior core and surrounding full-profile collar",
        ));
    }
    let mut quads = core_original
        .iter()
        .filter(|q| !q.contains(&center))
        .cloned()
        .collect::<Vec<_>>();
    for i in (params.phase as usize..spokes + params.phase as usize).step_by(2) {
        let a = &ordered[i % spokes];
        let b = &ordered[(i + 1) % spokes];
        // Remove center--a[3], replacing it by a[1]--b[2].
        quads.push(vec![a[1], a[2], a[3], b[2]]);
        quads.push(vec![a[1], b[2], b[3], center]);
    }
    let ids = core_boundary
        .iter()
        .chain(&core_interior)
        .copied()
        .collect::<Vec<_>>();
    let indices = ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i as u32))
        .collect::<BTreeMap<_, _>>();
    let topology = quad_junction::QuadJunctionTopology::Authored {
        quads: quads
            .iter()
            .map(|q| std::array::from_fn(|k| indices[&q[k]]))
            .collect(),
    };
    let mut claimed = BTreeSet::new();
    let mut sections = vec![];
    for incoming in &params.incoming {
        let start = incoming.boundary_start as usize;
        let count = incoming.boundary_count as usize;
        if start >= boundary.len() || count < 5 || count > boundary.len() {
            return Err(invalid(
                "profile junction incoming sections require at least five consecutive boundary vertices",
            ));
        }
        let section = (0..count)
            .map(|i| boundary[(start + i) % boundary.len()])
            .collect::<Vec<_>>();
        if section.iter().any(|v| !claimed.insert(*v)) {
            return Err(invalid(
                "profile junction incoming sections must be disjoint",
            ));
        }
        sections.push(section);
    }
    let mut points = ids
        .iter()
        .map(|v| source.vertices[v].map(f64::from))
        .collect::<Vec<_>>();
    let n = core_boundary.len();
    let scale = (0..n)
        .map(|i| {
            let d = std::array::from_fn(|k| points[i][k] - points[(i + 1) % n][k]);
            dot(d, d).sqrt()
        })
        .fold(f64::INFINITY, f64::min);
    if !scale.is_finite() || scale <= 0. {
        return Err(invalid("profile junction core has invalid scale"));
    }
    // Source area frame: rigid transforms and source winding determine the
    // chart, never a fixed world axis. Corrections remain tangent to this frame.
    let mut normal = [0.; 3];
    for q in &core_original {
        for i in 0..4 {
            let origin = source.vertices[&center].map(f64::from);
            let a = std::array::from_fn(|k| f64::from(source.vertices[&q[i]][k]) - origin[k]);
            let b =
                std::array::from_fn(|k| f64::from(source.vertices[&q[(i + 1) % 4]][k]) - origin[k]);
            let cross = cross(a, b);
            for k in 0..3 {
                normal[k] += cross[k];
            }
        }
    }
    let length = dot(normal, normal).sqrt();
    if !length.is_finite() || length <= 0. {
        return Err(unsupported(
            "profile junction core requires a resolvable area frame",
        ));
    }
    let normal = normal.map(|v| v / length);
    let local_quads = quads
        .iter()
        .map(|q| std::array::from_fn::<_, 4, _>(|k| indices[&q[k]] as usize))
        .collect::<Vec<_>>();
    // A scale-only area target can leave an oblique thin core unresolved at
    // its world-coordinate f32 spacing. Increase (never relax) that target so
    // the existing precision audit has room to represent distinct corners.
    let magnitude = points.iter().flatten().map(|x| x.abs()).fold(0., f64::max);
    let longest = local_quads
        .iter()
        .flat_map(|q| (0..4).map(move |i| [q[i], q[(i + 1) % 4]]))
        .map(|[a, b]| {
            let d = std::array::from_fn(|k| points[a][k] - points[b][k]);
            dot(d, d).sqrt()
        })
        .fold(0., f64::max);
    let margin = (0.01 * scale * scale).max(magnitude * f64::from(f32::EPSILON) * longest * 64.);
    let deficit = |p: &[[f64; 3]]| {
        local_quads
            .iter()
            .flat_map(|q| (0..4).map(move |i| [q[(i + 3) % 4], q[i], q[(i + 1) % 4]]))
            .map(|[a, b, c]| {
                let ab = std::array::from_fn(|k| p[b][k] - p[a][k]);
                let bc = std::array::from_fn(|k| p[c][k] - p[b][k]);
                (margin - dot(cross(ab, bc), normal)).max(0.) / (scale * scale)
            })
            .fold(0., f64::max)
    };
    let mut converged = spokes > 10;
    for _ in 0..if spokes <= 10 { params.iterations } else { 0 } {
        for q in &local_quads {
            for i in 0..4 {
                let abc = [q[(i + 3) % 4], q[i], q[(i + 1) % 4]];
                let [a, b, c] = abc.map(|j| points[j]);
                let ab = std::array::from_fn(|k| b[k] - a[k]);
                let bc = std::array::from_fn(|k| c[k] - b[k]);
                let area = dot(cross(ab, bc), normal);
                if area >= margin {
                    continue;
                }
                let gradients = [
                    cross(std::array::from_fn(|k| b[k] - c[k]), normal),
                    cross(std::array::from_fn(|k| c[k] - a[k]), normal),
                    cross(std::array::from_fn(|k| a[k] - b[k]), normal),
                ];
                let denom = abc
                    .iter()
                    .zip(&gradients)
                    .filter(|(j, _)| **j >= n)
                    .map(|(_, g)| dot(*g, *g))
                    .sum::<f64>();
                if !denom.is_finite() || denom <= 0. {
                    continue;
                }
                for (&j, g) in abc.iter().zip(gradients) {
                    if j >= n {
                        for (k, value) in g.iter().enumerate() {
                            points[j][k] += 0.8 * (margin - area) / denom * value;
                        }
                    }
                }
            }
        }
        if deficit(&points) <= params.tolerance * 0.25 {
            converged = true;
            break;
        }
    }
    if !converged {
        return Err(unsupported(
            "profile junction convex corner solve did not converge",
        ));
    }
    for (i, point) in points[n..].iter().enumerate() {
        let old = original_source.vertices[&core_interior[i]].map(f64::from);
        let d = std::array::from_fn(|k| point[k] - old[k]);
        if !dot(d, d).is_finite() || dot(d, d).sqrt() > params.max_motion {
            return Err(unsupported(
                "profile junction ideal core exceeds max_motion",
            ));
        }
    }
    let precise = points[n..].to_vec();
    let guides = precise
        .iter()
        .map(|&p| boundary_extrude::represented(p, scale))
        .collect::<Result<Vec<_>, _>>()?;
    for (i, p) in guides.iter().enumerate() {
        points[n + i] = p.map(f64::from);
        let old = original_source.vertices[&core_interior[i]].map(f64::from);
        let d = std::array::from_fn(|k| points[n + i][k] - old[k]);
        if dot(d, d).sqrt() > params.max_motion {
            return Err(unsupported("profile junction core exceeds max_motion"));
        }
    }
    if spokes <= 10 && deficit(&points) > params.tolerance {
        return Err(unsupported(
            "profile junction represented core fails residual tolerance",
        ));
    }
    let mut plan = core::replace(
        source,
        params,
        core::Recipe {
            faces: core_faces.clone(),
            boundary: core_boundary.clone(),
            spokes,
            scale,
            guides,
            precise,
            topology,
        },
    )
    .map_err(|e| context(e, "core generation"))?;
    let core = plan.output_roles["patch"].clone();
    let core_set = core_faces.iter().copied().collect::<BTreeSet<_>>();
    let mut full = selected
        .iter()
        .filter(|id| !core_set.contains(id))
        .copied()
        .collect::<Vec<_>>();
    full.extend(&core);
    plan.output_roles.insert("core".into(), core);
    plan.output_roles.insert("faces".into(), full.clone());
    plan.output_roles.insert("patch".into(), full);
    if let Some(edges) = plan.edge_roles.remove("boundary") {
        plan.edge_roles.insert("core_boundary".into(), edges);
    }
    let pairs = (0..boundary.len())
        .map(|i| key([boundary[i], boundary[(i + 1) % boundary.len()]]))
        .collect::<BTreeSet<_>>();
    boundary_extrude::install_edge_role(&mut plan, "boundary", &pairs);
    plan.vertex_roles.insert(
        "core_boundary".into(),
        plan.vertex_roles["boundary"].clone(),
    );
    plan.vertex_roles.insert("boundary".into(), boundary);
    for (i, section) in sections.into_iter().enumerate() {
        plan.vertex_roles
            .insert(format!("incoming_section_{i}"), section);
    }
    let new_center = *plan.vertex_roles["interior"]
        .iter()
        .min_by(|a, b| {
            let distance = |v: &&VertexId| {
                let p = plan.topology.vertices[*v].map(f64::from);
                let d = std::array::from_fn(|k| p[k] - params.center_anchor[k]);
                dot(d, d)
            };
            distance(a).total_cmp(&distance(b)).then(a.cmp(b))
        })
        .ok_or_else(|| unsupported("dimensional junction generated core has no interior"))?;
    plan.vertex_roles
        .insert("junction_center".into(), vec![new_center]);
    Ok(plan)
}

fn context(error: ModelError, stage: &str) -> ModelError {
    match error {
        ModelError::Unsupported(message) => {
            ModelError::Unsupported(format!("dimensional junction {stage}: {message}"))
        }
        ModelError::Invalid(message) => {
            ModelError::Invalid(format!("dimensional junction {stage}: {message}"))
        }
        other => other,
    }
}

fn floor(x: f64) -> Result<f32, ModelError> {
    let y = x as f32;
    let y = if f64::from(y) > x { y.next_down() } else { y };
    if !y.is_finite() || y <= 0. {
        Err(unsupported(
            "profile junction bound is unresolved in represented precision",
        ))
    } else {
        Ok(y)
    }
}

mod core;
mod normal_chart;
mod normal_sections;
mod sections;
mod shape;
use sections::dimension_guides;

#[cfg(test)]
mod tests;

type PreciseGuides = (BTreeMap<VertexId, [f64; 3]>, VertexId, VertexId);
/// Immutable original-source guide generation shared by the explicit precise path.
pub(crate) fn precise_guides(
    source: &PolyMesh,
    faces: &[FaceId],
    params: &Params,
) -> Result<PreciseGuides, ModelError> {
    validate_controls(faces, params)?;
    if params.background_mapping != BackgroundMapping::NormalOffset
        || params.background.is_none()
        || params.background_normal != BackgroundNormalPolicy::AreaWeightedGeometric
        || params.incoming.iter().any(|s| s.bands.is_none())
    {
        return Err(unsupported(
            "precise dimensional v1 requires explicit normal_offset physical bands and geometric background",
        ));
    }
    let guides = shape::ideal_guides(source, faces, params)?;
    Ok((guides.targets, guides.center, guides.radial))
}
