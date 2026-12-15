//! Owned, bounded QEM derivation. Source quadrics and source samples never move.
use super::*;
mod export;
mod fidelity;
mod pipeline;
mod quadrics;
mod repair;
mod surface_guard;
mod triangle_repair;
pub use export::{
    QualityLodExportFailure, QualityLodExportOptions, QualityLodExportResult,
    QualityLodExportVerification, export_quality_lod, export_quality_lod_with_textures,
    verify_quality_lod_export,
};
pub use pipeline::{
    QualityLodPipelineOptions, QualityLodPipelineResult, QualityLodPipelineStatus,
    TriangleQualityRepairBudget, derive_quality_lod,
};
pub use repair::{
    QualityRepairOptions, QualityRepairResult, QualityRepairViolation, repair_mesh_quality,
};
pub use surface_guard::{LodQualityGuardReport, LodQualityLimits};
pub use triangle_repair::*;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum LodMethod {
    #[default]
    Midpoint,
    Qem,
    QuadAware,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct LodOptions {
    pub method: LodMethod,
    /// Sum of squared UV0/UV1/RGBA source-sample differences, in authored units.
    pub attribute_weight: f64,
    /// Multiplier for immutable, dihedral-weighted edge planes in quad-aware mode.
    pub feature_weight: f64,
    /// Anchored cost groups use this fraction of max(abs(anchor), 1e-12).
    pub near_equal_relative: f64,
    /// Weights the worst squared normal angle divided by 180 degrees.
    #[serde(skip_serializing_if = "is_zero_weight")]
    pub normal_weight: f64,
    /// Weights the worst squared natural log of symmetric principal UV stretch.
    #[serde(skip_serializing_if = "is_zero_weight")]
    pub uv_weight: f64,
    /// Maximum normal angle to a surviving triangle's frozen source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_normal_deviation_degrees: Option<f64>,
    /// Maximum symmetric principal stretch on an evaluable frozen source chart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_uv_stretch: Option<f64>,
    /// Include correspondence measurements without activating scoring or limits.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub report_fidelity: bool,
    /// Opt-in whole-surface limits measured against the immutable authored source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality_limits: Option<LodQualityLimits>,
}
fn is_zero_weight(weight: &f64) -> bool {
    *weight == 0.
}

impl LodOptions {
    fn scores_fidelity(&self) -> bool {
        self.normal_weight > 0. || self.uv_weight > 0.
    }

    fn limits_fidelity(&self) -> bool {
        self.uv_weight > 0.
            || self.max_normal_deviation_degrees.is_some()
            || self.max_uv_stretch.is_some()
    }

    fn uses_fidelity(&self) -> bool {
        self.report_fidelity || self.scores_fidelity() || self.limits_fidelity()
    }
}

impl Default for LodOptions {
    fn default() -> Self {
        Self {
            method: LodMethod::Midpoint,
            attribute_weight: 1.,
            feature_weight: 1.,
            near_equal_relative: 1e-6,
            normal_weight: 0.,
            uv_weight: 0.,
            max_normal_deviation_degrees: None,
            max_uv_stretch: None,
            report_fidelity: false,
            quality_limits: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct QualityLod {
    #[serde(flatten)]
    pub lod: Lod,
    pub method: LodMethod,
    /// Final sum of accumulated plane energies plus weighted attribute variance.
    /// Midpoint has no QEM objective and reports None.
    pub reduction_cost: Option<f64>,
    /// Maximum original cluster vertex displacement, in source coordinate units.
    pub max_cluster_error: f64,
    pub logical_quads: usize,
    pub candidate_attempts: usize,
    /// First rejection per attempted placement, available for QEM/quad-aware.
    /// Legacy midpoint results and older serialized results have no diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<LodDiagnostics>,
    /// Final measurements over surviving physical source-triangle correspondences.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fidelity: Option<LodFidelity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quality_guard: Option<LodQualityGuardReport>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LodFidelity {
    pub surviving_triangles: usize,
    pub max_normal_deviation_degrees: f64,
    pub rms_normal_deviation_degrees: f64,
    /// Count of surviving UV0 and present UV1 charts with finite stretch.
    pub finite_uv_charts: usize,
    /// Count of surviving UV0 or UV1 charts without an invertible source chart.
    pub rank_deficient_source_uv_charts: usize,
    /// Count of evaluable charts with reversed or collapsed UVs or unbounded stretch.
    pub unbounded_uv_charts: usize,
    /// Maximum over the finite charts, absent if none.
    pub max_uv_stretch: Option<f64>,
    /// RMS natural log over the finite charts, absent if none.
    pub rms_log_uv_stretch: Option<f64>,
}

/// Mutually exclusive first-failure counts for attempted collapse placements.
/// Generation-stage skips are reported separately by `LodDiagnostics`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RejectionCounts {
    pub displacement: usize,
    pub topology_link: usize,
    pub orientation: usize,
    /// Typed represented-surface intersection/contact failures only.
    pub contact_intersection: usize,
    /// Other validation failures, including structural, precision and resources.
    pub validation: usize,
    pub target_undershoot: usize,
    pub no_progress: usize,
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub normal_limit: usize,
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub uv_limit: usize,
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub triangle_shape_limit: usize,
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub triangle_angle_limit: usize,
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub triangle_edge_ratio_limit: usize,
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub sampled_distance_limit: usize,
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub sampled_normal_limit: usize,
}
fn is_zero_count(count: &usize) -> bool {
    *count == 0
}

impl RejectionCounts {
    pub fn total(&self) -> usize {
        self.displacement
            + self.topology_link
            + self.orientation
            + self.contact_intersection
            + self.validation
            + self.target_undershoot
            + self.no_progress
            + self.normal_limit
            + self.uv_limit
            + self.triangle_shape_limit
            + self.triangle_angle_limit
            + self.triangle_edge_ratio_limit
            + self.sampled_distance_limit
            + self.sampled_normal_limit
    }

    fn record(&mut self, rejection: Rejection) {
        *match rejection {
            Rejection::Displacement => &mut self.displacement,
            Rejection::TopologyLink => &mut self.topology_link,
            Rejection::Orientation => &mut self.orientation,
            Rejection::ContactIntersection => &mut self.contact_intersection,
            Rejection::Validation => &mut self.validation,
            Rejection::TargetUndershoot => &mut self.target_undershoot,
            Rejection::NoProgress => &mut self.no_progress,
            Rejection::NormalLimit => &mut self.normal_limit,
            Rejection::UvLimit => &mut self.uv_limit,
            Rejection::TriangleShapeLimit => &mut self.triangle_shape_limit,
            Rejection::TriangleAngleLimit => &mut self.triangle_angle_limit,
            Rejection::TriangleEdgeRatioLimit => &mut self.triangle_edge_ratio_limit,
            Rejection::SampledDistanceLimit => &mut self.sampled_distance_limit,
            Rejection::SampledNormalLimit => &mut self.sampled_normal_limit,
        } += 1;
    }
}

/// Cumulative and final generation-pass work, without changing reduction guards.
/// A pass ends after one accepted collapse (or an atomic repair batch), or exhausting work.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct LodDiagnostics {
    pub rejections: RejectionCounts,
    pub last_pass_rejections: RejectionCounts,
    pub passes: usize,
    pub last_pass_attempts: usize,
    pub last_pass_collapsed_edges: usize,
    /// Repeated edge visits across passes, not unique edges or placements.
    /// Includes pinned endpoints and incompatible optional attribute channels.
    pub protected_edge_skips: usize,
    pub last_pass_protected_edge_skips: usize,
    /// True only when an unmet target stops at the existing placement budget.
    pub budget_exhausted: bool,
    /// Candidate surface reports only; source preflight reports are excluded.
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub quality_evaluations: usize,
    /// Committed atomic opposite-quad-edge batches, only in explicit repair.
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub repair_batches: usize,
    /// Largest successfully committed repair batch (zero when absent).
    #[serde(default, skip_serializing_if = "is_zero_count")]
    pub largest_repair_batch: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quality_budget_exhausted: bool,
}
impl LodDiagnostics {
    fn reject(&mut self, rejection: Rejection) {
        self.rejections.record(rejection);
        self.last_pass_rejections.record(rejection);
    }
}

#[derive(Clone, Copy)]
enum Rejection {
    Displacement,
    TopologyLink,
    Orientation,
    ContactIntersection,
    Validation,
    TargetUndershoot,
    NoProgress,
    NormalLimit,
    UvLimit,
    TriangleShapeLimit,
    TriangleAngleLimit,
    TriangleEdgeRatioLimit,
    SampledDistanceLimit,
    SampledNormalLimit,
}
impl From<ModelError> for Rejection {
    fn from(_: ModelError) -> Self {
        Self::Validation
    }
}

type Corner = (
    [f32; 2],
    Option<[f32; 2]>,
    Option<[f32; 4]>,
    u32,
    FaceShading,
);
fn channels(c: Corner) -> Vec<f64> {
    c.0.into_iter()
        .chain(c.1.into_iter().flatten())
        .chain(c.2.into_iter().flatten())
        .map(f64::from)
        .collect()
}
fn attributes(m: &PolyMesh) -> (BTreeMap<VertexId, Corner>, BTreeSet<VertexId>) {
    let mut attrs = BTreeMap::new();
    let mut pins = BTreeSet::new();
    for (&id, f) in &m.faces {
        for (i, &v) in f.vertices.iter().enumerate() {
            let value = (
                f.corner_uvs[i],
                m.game_attributes.uv1.get(&id).map(|u| u[i]),
                m.game_attributes.colors.get(&id).map(|c| c[i]),
                f.material,
                f.shading,
            );
            if attrs.insert(v, value).is_some_and(|old| old != value) {
                pins.insert(v);
            }
        }
    }
    (attrs, pins)
}
fn pinned(m: &PolyMesh) -> Result<(BTreeMap<VertexId, Corner>, BTreeSet<VertexId>), ModelError> {
    let (attrs, mut pins) = attributes(m);
    let count = counts(m)?;
    for e in m.edges.values() {
        if e.seam || e.crease > 0. || count[&key(e.vertices)] != 2 {
            pins.extend(e.vertices);
        }
    }
    Ok((attrs, pins))
}
pub(super) fn protected_vertices(m: &PolyMesh) -> Result<BTreeSet<VertexId>, ModelError> {
    pinned(m).map(|(_, pins)| pins)
}
#[derive(Clone)]
struct Sample {
    p: [f32; 3],
    attrs: Vec<f64>,
}
#[derive(Clone)]
struct Candidate {
    edge: EdgeId,
    ends: [VertexId; 2],
    position: [f32; 3],
    t: f64,
    cost: f64,
}
fn blended(a: Corner, b: Corner, t: f64) -> Corner {
    let lerp = |x: f32, y: f32| (f64::from(x) * (1. - t) + f64::from(y) * t) as f32;
    (
        std::array::from_fn(|k| lerp(a.0[k], b.0[k])),
        a.1.zip(b.1)
            .map(|(x, y)| std::array::from_fn(|k| lerp(x[k], y[k]))),
        a.2.zip(b.2)
            .map(|(x, y)| std::array::from_fn(|k| lerp(x[k], y[k]))),
        a.3,
        a.4,
    )
}
fn attribute_cost(samples: impl Iterator<Item = Vec<f64>>, value: &[f64]) -> f64 {
    samples
        .map(|s| {
            s.iter()
                .zip(value)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
        })
        .sum()
}

fn check_lod_options(options: &LodOptions) -> Result<(), ModelError> {
    if [
        options.attribute_weight,
        options.feature_weight,
        options.near_equal_relative,
        options.normal_weight,
        options.uv_weight,
    ]
    .iter()
    .any(|x| !x.is_finite() || *x < 0.)
        || options.attribute_weight > 1e12
        || options.feature_weight > 1e12
        || options.near_equal_relative > 1.
        || options.normal_weight > 1e12
        || options.uv_weight > 1e12
    {
        return Err(invalid(
            "LOD weights must be finite in 0..1e12; near_equal_relative in 0..1",
        ));
    }
    if options
        .max_normal_deviation_degrees
        .is_some_and(|limit| !(0.0..=180.0).contains(&limit))
        || options
            .max_uv_stretch
            .is_some_and(|limit| !(1.0..=1e12).contains(&limit))
    {
        return Err(invalid(
            "LOD fidelity limits require normal deviation in 0..=180 degrees and UV stretch in 1..=1e12",
        ));
    }
    if let Some(limits) = &options.quality_limits {
        limits.validate()?;
        if options.method == LodMethod::Midpoint {
            return Err(invalid("LOD quality_limits require qem or quad_aware"));
        }
    }
    if options.method == LodMethod::Midpoint && options.uses_fidelity() {
        return Err(invalid("LOD fidelity options require qem or quad_aware"));
    }
    Ok(())
}

pub fn simplify_with_options(
    source: &PolyMesh,
    target: usize,
    max_error: f32,
    options: &LodOptions,
) -> Result<QualityLod, ModelError> {
    check_lod_options(options)?;
    if options.method == LodMethod::Midpoint {
        let (lod, max_cluster_error, candidate_attempts) =
            simplify_legacy(source, target, max_error)?;
        let logical_quads = lod
            .mesh
            .faces
            .values()
            .filter(|f| f.vertices.len() == 4)
            .count();
        return Ok(QualityLod {
            lod,
            method: options.method,
            reduction_cost: None,
            max_cluster_error,
            logical_quads,
            candidate_attempts,
            diagnostics: None,
            fidelity: None,
            quality_guard: None,
        });
    }
    reduce_prepared(
        prepare_reduction(source, target, max_error, options)?,
        target,
        max_error,
        options,
    )
}

/// Immutable baseline for independent levels; each reducer owns its mutable state.
#[derive(Clone)]
struct PreparedReduction {
    mesh: PolyMesh,
    contacts: crate::spatial::ValidatedContactSurface,
    quadrics: BTreeMap<VertexId, quadrics::Quadric>,
    clusters: BTreeMap<VertexId, Vec<Sample>>,
    triangles: usize,
    fidelity: Option<fidelity::Reference>,
    surface_guard: Option<surface_guard::Reference>,
}

fn prepare_reduction(
    source: &PolyMesh,
    first_target: usize,
    max_error: f32,
    options: &LodOptions,
) -> Result<PreparedReduction, ModelError> {
    // Validate source contacts once and carry their exact proof through the
    // legacy triangulated copy. Retain that copy's guards and allocation order
    // even for quad-aware reduction, which keeps the authored polygons instead.
    let source_contacts =
        crate::spatial::ValidatedContactSurface::default().validate_candidate(source)?;
    check_simplify_parameters(source, usize::MAX, max_error)?;
    let triangulated = triangulated_copy(source)?;
    let triangulated_contacts = source_contacts.validate_triangulated_copy(&triangulated)?;
    if first_target == 0 {
        return Err(invalid("simplify needs target >0"));
    }
    let triangles = triangulated.faces.len();
    let (mesh, contacts) = if options.method == LodMethod::QuadAware {
        if source
            .faces
            .values()
            .any(|f| !f.hole_starts.is_empty() || !(3..=4).contains(&f.vertices.len()))
        {
            return Err(unsupported(
                "quad-aware LOD accepts unholed triangles and logical quads only",
            ));
        }
        (source.clone(), source_contacts)
    } else {
        (triangulated, triangulated_contacts)
    };
    let surface_guard = options
        .quality_limits
        .as_ref()
        .map(|limits| surface_guard::Reference::new(source, &mesh, limits))
        .transpose()?;
    let quadrics = quadrics::source_quadrics(&mesh, options)?;
    let (source_attrs, _) = attributes(&mesh);
    let clusters = mesh
        .vertices
        .iter()
        .map(|(&v, &p)| {
            (
                v,
                vec![Sample {
                    p,
                    attrs: source_attrs
                        .get(&v)
                        .copied()
                        .map(channels)
                        .unwrap_or_default(),
                }],
            )
        })
        .collect::<BTreeMap<_, _>>();
    let fidelity = options
        .uses_fidelity()
        .then(|| fidelity::Reference::new(&mesh))
        .transpose()?;
    Ok(PreparedReduction {
        mesh,
        contacts,
        quadrics,
        clusters,
        triangles,
        fidelity,
        surface_guard,
    })
}

fn reduce_prepared(
    prepared: PreparedReduction,
    target: usize,
    max_error: f32,
    options: &LodOptions,
) -> Result<QualityLod, ModelError> {
    reduce_prepared_core(prepared, target, max_error, options, None).map(|(lod, _)| lod)
}

fn reduce_prepared_core(
    prepared: PreparedReduction,
    target: usize,
    max_error: f32,
    options: &LodOptions,
    mut repair: Option<repair::Reference>,
) -> Result<(QualityLod, Option<repair::Reference>), ModelError> {
    // A later zero target must not mask an earlier level's rejection.
    if target == 0 {
        return Err(invalid("simplify needs target >0"));
    }
    let PreparedReduction {
        mesh: mut m,
        mut contacts,
        mut quadrics,
        mut clusters,
        triangles: mut tris,
        mut fidelity,
        mut surface_guard,
    } = prepared;
    let mut recency = BTreeMap::<[VertexId; 2], usize>::new();
    let mut attempts = 0;
    let mut collapsed = 0;
    let mut diagnostics = LodDiagnostics::default();
    while tris > target && attempts < 4096 && !repair.as_ref().is_some_and(|r| r.success()) {
        if repair
            .as_ref()
            .is_some_and(|r| diagnostics.quality_evaluations >= r.limits.max_evaluations)
            || surface_guard.as_ref().is_some_and(|guard| {
                diagnostics.quality_evaluations >= guard.limits.max_evaluations
            })
        {
            diagnostics.quality_budget_exhausted = true;
            break;
        }
        diagnostics.passes += 1;
        diagnostics.last_pass_rejections = RejectionCounts::default();
        diagnostics.last_pass_attempts = 0;
        diagnostics.last_pass_collapsed_edges = 0;
        diagnostics.last_pass_protected_edge_skips = 0;
        let (attrs, pins) = pinned(&m)?;
        let incident = fidelity.as_ref().map(|_| fidelity::incident_faces(&m));
        let mut candidates = vec![];
        for (&edge, e) in &m.edges {
            let [a, b] = e.vertices;
            if pins.contains(&a)
                || pins.contains(&b)
                || attrs[&a].1.is_some() != attrs[&b].1.is_some()
                || attrs[&a].2.is_some() != attrs[&b].2.is_some()
            {
                diagnostics.protected_edge_skips += 1;
                diagnostics.last_pass_protected_edge_skips += 1;
                continue;
            }
            let q = quadrics[&a].plus(quadrics[&b]);
            let pa = m.vertices[&a];
            let pb = m.vertices[&b];
            let direction = sub(pb, pa);
            let length2 = dot(direction, direction);
            for position in q.placements(pa, pb) {
                let t = (dot(sub(position, pa), direction) / length2).clamp(0., 1.);
                let blended_value = blended(attrs[&a], attrs[&b], t);
                let value = channels(blended_value);
                let cost = q.energy(position)
                    + options.attribute_weight
                        * attribute_cost(
                            clusters[&a]
                                .iter()
                                .chain(&clusters[&b])
                                .map(|s| s.attrs.clone()),
                            &value,
                        );
                if cost.is_finite() {
                    let mut candidate = Candidate {
                        edge,
                        ends: [a, b],
                        position,
                        t,
                        cost,
                    };
                    if options.scores_fidelity() {
                        candidate.cost += fidelity
                            .as_ref()
                            .unwrap()
                            .measure(&m, incident.as_ref().unwrap(), &candidate, blended_value)
                            .cost(options);
                    }
                    candidates.push(candidate);
                }
            }
        }
        // Repair orders candidates by involvement in current violating hotspots.
        // Ordinary LOD has an empty priority set and retains its exact ordering.
        let priority_vertices = repair
            .as_ref()
            .map(|r| r.priority_vertices())
            .unwrap_or_default();
        let priority = |candidate: &Candidate| {
            candidate
                .ends
                .iter()
                .filter(|v| priority_vertices.contains(*v))
                .count()
        };
        candidates.sort_by(|a, b| {
            priority(b)
                .cmp(&priority(a))
                .then(a.cost.total_cmp(&b.cost))
                .then(a.edge.cmp(&b.edge))
                .then(a.t.total_cmp(&b.t))
        });
        if options.method == LodMethod::QuadAware {
            // Anchor each finite group instead of using a non-transitive epsilon comparator.
            let mut start = 0;
            while start < candidates.len() {
                let anchor = candidates[start].cost;
                let limit = anchor + options.near_equal_relative * anchor.abs().max(1e-12);
                let mut end = start + 1;
                while end < candidates.len()
                    && priority(&candidates[end]) == priority(&candidates[start])
                    && candidates[end].cost <= limit
                {
                    end += 1;
                }
                candidates[start..end].sort_by(|a, b| {
                    recency
                        .get(&key(b.ends))
                        .unwrap_or(&0)
                        .cmp(recency.get(&key(a.ends)).unwrap_or(&0))
                        .then(a.cost.total_cmp(&b.cost))
                        .then(a.edge.cmp(&b.edge))
                        .then(a.t.total_cmp(&b.t))
                });
                start = end;
            }
        }
        let mut accepted = false;
        for c in candidates {
            if attempts >= 4096 {
                break;
            }
            if repair
                .as_ref()
                .is_some_and(|r| diagnostics.quality_evaluations >= r.limits.max_evaluations)
                || surface_guard.as_ref().is_some_and(|guard| {
                    diagnostics.quality_evaluations >= guard.limits.max_evaluations
                })
            {
                diagnostics.quality_budget_exhausted = true;
                break;
            }
            attempts += 1;
            diagnostics.last_pass_attempts += 1;
            let [a, b] = c.ends;
            if clusters[&a].iter().chain(&clusters[&b]).any(|s| {
                let d = sub(s.p, c.position);
                dot(d, d) > f64::from(max_error).powi(2)
            }) {
                diagnostics.reject(Rejection::Displacement);
                continue;
            }
            let value = blended(attrs[&a], attrs[&b], c.t);
            let (next, next_contacts) = match collapse(&m, &c, value, &contacts) {
                Ok(result) => result,
                Err(rejection) => {
                    diagnostics.reject(rejection);
                    continue;
                }
            };
            // Collapse already certified this immutable candidate's complete
            // physical triangulation; counting it does not need another copy.
            let n = next_contacts.triangle_count();
            if n >= tris || n < target {
                diagnostics.reject(if n >= tris {
                    Rejection::NoProgress
                } else {
                    Rejection::TargetUndershoot
                });
                continue;
            }
            if options.limits_fidelity() {
                let metrics =
                    fidelity
                        .as_ref()
                        .unwrap()
                        .measure(&m, incident.as_ref().unwrap(), &c, value);
                if let Err(rejection) = metrics.limit(options) {
                    diagnostics.reject(rejection);
                    continue;
                }
            }
            if let Some(guard) = &mut surface_guard {
                diagnostics.quality_evaluations += 1;
                let report = guard.inspect(&next)?;
                if let Err(rejection) = guard.limits.check(&report) {
                    diagnostics.reject(rejection);
                    continue;
                }
                guard.accept(report);
            }
            let mut paired = None;
            if let Some(reference) = &mut repair {
                diagnostics.quality_evaluations += 1;
                let report = reference.inspect(&next)?;
                if let Err(rejection) = reference.check_candidate(&report) {
                    if reference.check_hard(&report).is_ok() {
                        paired = repair::try_batch(
                            reference,
                            &m,
                            &c,
                            &next,
                            &next_contacts,
                            n,
                            target,
                            max_error,
                            options,
                            &quadrics,
                            &clusters,
                            fidelity.as_ref(),
                            &mut attempts,
                            &mut diagnostics,
                        )?;
                    }
                    if let Some(pair) = &paired {
                        reference.accept(pair.report.clone());
                    } else {
                        diagnostics.reject(rejection);
                        continue;
                    }
                } else {
                    reference.accept(report);
                }
            }
            let mut steps = vec![(c, next, next_contacts, n)];
            if let Some(pair) = paired {
                diagnostics.repair_batches += 1;
                diagnostics.largest_repair_batch =
                    diagnostics.largest_repair_batch.max(1 + pair.steps.len());
                steps.extend(
                    pair.steps
                        .into_iter()
                        .map(|step| (step.candidate, step.mesh, step.contacts, step.triangles)),
                );
            }
            for (c, next, next_contacts, n) in steps {
                let [a, b] = c.ends;
                if let Some(reference) = &mut fidelity {
                    reference.accept(&fidelity::incident_faces(&m), c.ends);
                }
                if options.method == LodMethod::QuadAware {
                    let next_recency = recency.get(&key(c.ends)).copied().unwrap_or(0) + 1;
                    for f in m.faces.values().filter(|f| f.vertices.len() == 4) {
                        for i in 0..4 {
                            if key([f.vertices[i], f.vertices[(i + 1) % 4]]) == key(c.ends) {
                                recency.insert(
                                    key([f.vertices[(i + 2) % 4], f.vertices[(i + 3) % 4]]),
                                    next_recency,
                                );
                            }
                        }
                    }
                }
                let q = quadrics
                    .remove(&a)
                    .unwrap()
                    .plus(quadrics.remove(&b).unwrap());
                quadrics.insert(a, q);
                let mut samples = clusters.remove(&a).unwrap();
                samples.extend(clusters.remove(&b).unwrap());
                clusters.insert(a, samples);
                m = next;
                contacts = next_contacts;
                tris = n;
                collapsed += 1;
                diagnostics.last_pass_collapsed_edges += 1;
            }
            accepted = true;
            break;
        }
        if !accepted {
            break;
        }
    }
    let (attrs, _) = attributes(&m);
    let reduction_cost = m
        .vertices
        .iter()
        .map(|(v, &p)| {
            quadrics[v].energy(p)
                + options.attribute_weight
                    * attribute_cost(
                        clusters[v].iter().map(|s| s.attrs.clone()),
                        &attrs.get(v).copied().map(channels).unwrap_or_default(),
                    )
        })
        .sum::<f64>();
    let max_cluster_error = clusters
        .iter()
        .flat_map(|(v, samples)| {
            samples.iter().map(|s| {
                let d = sub(s.p, m.vertices[v]);
                dot(d, d).sqrt()
            })
        })
        .fold(0.0_f64, f64::max);
    let logical_quads = m.faces.values().filter(|f| f.vertices.len() == 4).count();
    diagnostics.budget_exhausted =
        tris > target && attempts >= 4096 && !repair.as_ref().is_some_and(|r| r.success());
    let fidelity = fidelity.as_ref().map(|reference| reference.report(&m));
    Ok((
        QualityLod {
            lod: Lod {
                mesh: m,
                requested_triangles: target,
                actual_triangles: tris,
                target_reached: tris <= target,
                collapsed_edges: collapsed,
                termination: if repair.as_ref().is_some_and(|r| r.success()) {
                    "quality_repaired"
                } else if repair.is_some() && tris <= target {
                    "minimum_triangles"
                } else if tris <= target {
                    "target_reached"
                } else if diagnostics.quality_budget_exhausted {
                    "quality_work_budget"
                } else if attempts >= 4096 {
                    "work_budget"
                } else if diagnostics.last_pass_rejections.normal_limit
                    + diagnostics.last_pass_rejections.uv_limit
                    + diagnostics.last_pass_rejections.triangle_shape_limit
                    + diagnostics.last_pass_rejections.triangle_angle_limit
                    + diagnostics.last_pass_rejections.triangle_edge_ratio_limit
                    + diagnostics.last_pass_rejections.sampled_distance_limit
                    + diagnostics.last_pass_rejections.sampled_normal_limit
                    > 0
                {
                    "quality_constraints"
                } else {
                    "protected_or_error_limit"
                }
                .into(),
            },
            method: options.method,
            reduction_cost: Some(reduction_cost),
            max_cluster_error,
            logical_quads,
            candidate_attempts: attempts,
            diagnostics: Some(diagnostics),
            fidelity,
            quality_guard: surface_guard.map(|guard| guard.finish()),
        },
        repair,
    ))
}

pub fn lod_chain_with_options(
    source: &PolyMesh,
    targets: &[usize],
    max_error: f32,
    options: &LodOptions,
) -> Result<Vec<QualityLod>, ModelError> {
    if targets.is_empty() || targets.len() > 8 || targets.windows(2).any(|w| w[1] >= w[0]) {
        return Err(invalid(
            "LOD targets must be 1..8 strictly decreasing counts",
        ));
    }
    if options.method == LodMethod::Midpoint {
        return targets
            .iter()
            .map(|&target| simplify_with_options(source, target, max_error, options))
            .collect();
    }
    check_lod_options(options)?;
    let prepared = prepare_reduction(source, targets[0], max_error, options)?;
    let (&last, preceding) = targets.split_last().unwrap();
    let mut levels = Vec::with_capacity(targets.len());
    for &target in preceding {
        // Levels start from the immutable source, never the previous result.
        levels.push(reduce_prepared(
            prepared.clone(),
            target,
            max_error,
            options,
        )?);
    }
    levels.push(reduce_prepared(prepared, last, max_error, options)?);
    Ok(levels)
}

/// Polygon contraction keeps authored surviving quads; no post-hoc triangle pairing.
fn collapse(
    m: &PolyMesh,
    c: &Candidate,
    value: Corner,
    contacts: &crate::spatial::ValidatedContactSurface,
) -> Result<(PolyMesh, crate::spatial::ValidatedContactSurface), Rejection> {
    let [a, b] = c.ends;
    check_link(m, a, b)?;
    let mut next = m.clone();
    next.vertices.insert(a, c.position);
    next.vertices.remove(&b);
    for (&id, old) in &m.faces {
        if !old.vertices.contains(&a) && !old.vertices.contains(&b) {
            continue;
        }
        let mapped = old
            .vertices
            .iter()
            .map(|&v| if v == b { a } else { v })
            .collect::<Vec<_>>();
        let mut indices = vec![];
        for i in 0..mapped.len() {
            if mapped[i] != mapped[(i + mapped.len() - 1) % mapped.len()] {
                indices.push(i);
            }
        }
        if indices.len() < 3 {
            next.faces.remove(&id);
            next.game_attributes.uv1.remove(&id);
            next.game_attributes.colors.remove(&id);
            continue;
        }
        if indices
            .iter()
            .map(|&i| mapped[i])
            .collect::<BTreeSet<_>>()
            .len()
            != indices.len()
        {
            return Err(Rejection::TopologyLink);
        }
        let f = next.faces.get_mut(&id).unwrap();
        f.vertices = indices.iter().map(|&i| mapped[i]).collect();
        f.corner_uvs = indices
            .iter()
            .map(|&i| {
                if mapped[i] == a {
                    value.0
                } else {
                    old.corner_uvs[i]
                }
            })
            .collect();
        if f.vertices.len() == 3 {
            f.quad_diagonal = None;
        } else if f.quad_diagonal.is_none() {
            let triangles = face_triangles(m, old)?;
            f.quad_diagonal = Some(
                if triangles.iter().all(|t| t.contains(&0) && t.contains(&2)) {
                    QuadDiagonal::ZeroTwo
                } else {
                    QuadDiagonal::OneThree
                },
            );
        }
        if let Some(values) = m.game_attributes.uv1.get(&id) {
            next.game_attributes.uv1.insert(
                id,
                indices
                    .iter()
                    .map(|&i| {
                        if mapped[i] == a {
                            value.1.unwrap()
                        } else {
                            values[i]
                        }
                    })
                    .collect(),
            );
        }
        if let Some(values) = m.game_attributes.colors.get(&id) {
            next.game_attributes.colors.insert(
                id,
                indices
                    .iter()
                    .map(|&i| {
                        if mapped[i] == a {
                            value.2.unwrap()
                        } else {
                            values[i]
                        }
                    })
                    .collect(),
            );
        }
    }
    prune(&mut next);
    if next.vertices.len() + 1 != m.vertices.len()
        || m.vertices
            .keys()
            .any(|v| *v != b && !next.vertices.contains_key(v))
    {
        return Err(Rejection::TopologyLink);
    }
    rebuild_edges(&mut next)?;
    // Preserve the represented Euler characteristic and boundary edge count.
    let euler = |mesh: &PolyMesh| {
        mesh.vertices.len() as i64 - mesh.edges.len() as i64 + mesh.faces.len() as i64
    };
    if euler(m) != euler(&next)
        || counts(m)?.values().filter(|&&n| n == 1).count()
            != counts(&next)?.values().filter(|&&n| n == 1).count()
    {
        return Err(Rejection::TopologyLink);
    }
    let next_contacts = contacts
        .validate_candidate(&next)
        .map_err(|error| match error {
            ModelError::Intersection { .. } => Rejection::ContactIntersection,
            _ => Rejection::Validation,
        })?;
    for (&id, old) in &m.faces {
        if !old.vertices.contains(&a) && !old.vertices.contains(&b) {
            continue;
        }
        let Some(new) = next.faces.get(&id) else {
            continue;
        };
        let normals = |mesh: &PolyMesh, f: &PolyFace| -> Result<Vec<[f64; 3]>, ModelError> {
            face_triangles(mesh, f)?
                .iter()
                .map(|t| {
                    let p = t.map(|i| mesh.vertices[&f.vertices[i]]);
                    Ok(cross(sub(p[1], p[0]), sub(p[2], p[0])))
                })
                .collect()
        };
        for n in normals(&next, new)? {
            if normals(m, old)?.iter().any(|&o| dot(o, n) <= 0.) {
                return Err(Rejection::Orientation);
            }
        }
    }
    Ok((next, next_contacts))
}

/// Full simplicial link condition on the declared physical triangles, including
/// link edges (the tetrahedron case is missed by neighbor counts alone).
fn check_link(m: &PolyMesh, a: VertexId, b: VertexId) -> Result<(), Rejection> {
    let mut av = BTreeSet::new();
    let mut bv = BTreeSet::new();
    let mut ae = BTreeSet::new();
    let mut be = BTreeSet::new();
    let mut opposite = BTreeSet::new();
    for f in m.faces.values() {
        for t in face_triangles(m, f)? {
            let vertices = t.map(|i| f.vertices[i]);
            for (v, neighbors, edges) in [(a, &mut av, &mut ae), (b, &mut bv, &mut be)] {
                if vertices.contains(&v) {
                    let other = vertices
                        .iter()
                        .copied()
                        .filter(|&x| x != v)
                        .collect::<Vec<_>>();
                    neighbors.extend(other.iter().copied());
                    edges.insert(key([other[0], other[1]]));
                }
            }
            if vertices.contains(&a) && vertices.contains(&b) {
                opposite.extend(vertices.into_iter().filter(|&v| v != a && v != b));
            }
        }
    }
    if av.intersection(&bv).copied().collect::<BTreeSet<_>>() != opposite
        || ae.intersection(&be).next().is_some()
    {
        return Err(Rejection::TopologyLink);
    }
    Ok(())
}
