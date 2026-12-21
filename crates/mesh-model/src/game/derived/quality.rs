//! Owned, bounded QEM derivation. Source quadrics and source samples never move.
use super::*;
use std::collections::BinaryHeap;
mod export;
mod fidelity;
mod local_contact;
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
#[derive(Clone, Copy, Default)]
struct AttrChannels {
    values: [f64; 8],
    len: usize,
}
impl AttrChannels {
    fn from_corner(c: Corner) -> Self {
        let mut values = [0.0; 8];
        values[0] = f64::from(c.0[0]);
        values[1] = f64::from(c.0[1]);
        let mut len = 2;
        if let Some(uv1) = c.1 {
            values[len] = f64::from(uv1[0]);
            values[len + 1] = f64::from(uv1[1]);
            len += 2;
        }
        if let Some(rgba) = c.2 {
            values[len] = f64::from(rgba[0]);
            values[len + 1] = f64::from(rgba[1]);
            values[len + 2] = f64::from(rgba[2]);
            values[len + 3] = f64::from(rgba[3]);
            len += 4;
        }
        Self { values, len }
    }
    #[inline]
    fn as_slice(&self) -> &[f64] {
        &self.values[..self.len]
    }
}
#[derive(Clone, Copy)]
struct Sample {
    p: [f32; 3],
    attrs: AttrChannels,
}
#[derive(Clone, Copy)]
struct Candidate {
    edge: EdgeId,
    ends: [VertexId; 2],
    position: [f32; 3],
    t: f64,
    cost: f64,
}
impl Candidate {
    const ZERO: Self = Self {
        edge: EdgeId(0),
        ends: [VertexId(0), VertexId(0)],
        position: [0.0; 3],
        t: 0.0,
        cost: 0.0,
    };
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
#[inline]
fn attribute_cost_slice(samples: &[Sample], value: &[f64]) -> f64 {
    samples
        .iter()
        .map(|s| {
            s.attrs
                .as_slice()
                .iter()
                .zip(value)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
        })
        .sum()
}
#[inline]
fn attribute_cost_pair(samples_a: &[Sample], samples_b: &[Sample], value: &[f64]) -> f64 {
    samples_a
        .iter()
        .chain(samples_b)
        .map(|s| {
            s.attrs
                .as_slice()
                .iter()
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
    local_surface: local_contact::LocalSurface,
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
    let local_surface = local_contact::LocalSurface::from_mesh(&mesh)?;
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
                        .map(AttrChannels::from_corner)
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
        local_surface,
        quadrics,
        clusters,
        triangles,
        fidelity,
        surface_guard,
    })
}

#[derive(Clone, Copy)]
#[allow(clippy::large_enum_variant)]
enum CachedEdge {
    Protected,
    Eligible { candidates: [Candidate; 5], len: u8 },
}

#[derive(Clone, Copy)]
struct HeapEntry {
    candidate: Candidate,
    placement_idx: u8,
    version: u32,
}

impl HeapEntry {
    #[inline]
    fn key_cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.candidate
            .cost
            .total_cmp(&other.candidate.cost)
            .then_with(|| self.candidate.edge.cmp(&other.candidate.edge))
            .then_with(|| self.candidate.t.total_cmp(&other.candidate.t))
            .then_with(|| self.placement_idx.cmp(&other.placement_idx))
            .then_with(|| self.version.cmp(&other.version))
    }
}

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.key_cmp(other).is_eq()
    }
}

impl Eq for HeapEntry {}

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.key_cmp(self)
    }
}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

enum AttemptOutcome {
    Accepted,
    Rejected,
    BudgetExhausted,
}

struct ReducerState {
    m: PolyMesh,
    contacts: crate::spatial::ValidatedContactSurface,
    local_surface: local_contact::LocalSurface,
    quadrics: BTreeMap<VertexId, quadrics::Quadric>,
    clusters: BTreeMap<VertexId, Vec<Sample>>,
    tris: usize,
    fidelity: Option<fidelity::Reference>,
    surface_guard: Option<surface_guard::Reference>,
    recency: BTreeMap<[VertexId; 2], usize>,
    attempts: usize,
    collapsed: usize,
    diagnostics: LodDiagnostics,
    incident: fidelity::IncidentFaces,
    edge_counts: local_contact::FastHashMap<[VertexId; 2], usize>,
    edge_key_to_id: local_contact::FastHashMap<[VertexId; 2], EdgeId>,
    attrs: local_contact::FastHashMap<VertexId, Corner>,
    pins: local_contact::FastHashSet<VertexId>,
    edge_cache: BTreeMap<EdgeId, CachedEdge>,
    protected_count: usize,
    edge_version: local_contact::FastHashMap<EdgeId, u32>,
    heap: BinaryHeap<HeapEntry>,
    scored: bool,
    link_cache: local_contact::FastHashMap<EdgeId, bool>,
    plan_scratch: local_contact::CollapsePlan,
    removed_edge_scratch: Vec<EdgeId>,
    created_edge_scratch: Vec<EdgeId>,
    one_ring_scratch: Vec<VertexId>,
    changed_verts_scratch: Vec<VertexId>,
    dirty_edges_scratch: Vec<EdgeId>,
}

impl ReducerState {
    fn new(prepared: PreparedReduction) -> Result<Self, ModelError> {
        let PreparedReduction {
            mesh: m,
            contacts,
            local_surface,
            quadrics,
            clusters,
            triangles: tris,
            fidelity,
            surface_guard,
        } = prepared;
        let incident = fidelity::incident_faces(&m);
        let edge_cap = m.edges.len();
        let vert_cap = m.vertices.len();
        let mut edge_counts = local_contact::FastHashMap::with_capacity_and_hasher(
            edge_cap,
            local_contact::FastBuildHasher::default(),
        );
        edge_counts.extend(counts(&m)?);
        let mut edge_key_to_id = local_contact::FastHashMap::with_capacity_and_hasher(
            edge_cap,
            local_contact::FastBuildHasher::default(),
        );
        for (&id, e) in &m.edges {
            edge_key_to_id.insert(key(e.vertices), id);
        }
        let (attrs_bt, pins_bt) = attributes(&m);
        let mut attrs = local_contact::FastHashMap::with_capacity_and_hasher(
            vert_cap,
            local_contact::FastBuildHasher::default(),
        );
        attrs.extend(attrs_bt);
        let mut pins = local_contact::FastHashSet::with_capacity_and_hasher(
            pins_bt.len().max(16),
            local_contact::FastBuildHasher::default(),
        );
        pins.extend(pins_bt);
        for e in m.edges.values() {
            if e.seam || e.crease > 0. || edge_counts[&key(e.vertices)] != 2 {
                pins.extend(e.vertices);
            }
        }
        Ok(Self {
            m,
            contacts,
            local_surface,
            quadrics,
            clusters,
            tris,
            fidelity,
            surface_guard,
            recency: BTreeMap::new(),
            attempts: 0,
            collapsed: 0,
            diagnostics: LodDiagnostics::default(),
            incident,
            edge_counts,
            edge_key_to_id,
            attrs,
            pins,
            edge_cache: BTreeMap::new(),
            protected_count: 0,
            edge_version: local_contact::FastHashMap::with_capacity_and_hasher(
                edge_cap,
                local_contact::FastBuildHasher::default(),
            ),
            heap: BinaryHeap::new(),
            scored: false,
            link_cache: local_contact::FastHashMap::with_capacity_and_hasher(
                64,
                local_contact::FastBuildHasher::default(),
            ),
            plan_scratch: local_contact::CollapsePlan::empty(),
            removed_edge_scratch: Vec::new(),
            created_edge_scratch: Vec::new(),
            one_ring_scratch: Vec::with_capacity(32),
            changed_verts_scratch: Vec::with_capacity(16),
            dirty_edges_scratch: Vec::with_capacity(64),
        })
    }

    fn ensure_scored(&mut self, options: &LodOptions, use_heap: bool) {
        if self.scored {
            return;
        }
        self.edge_cache.clear();
        self.edge_version.clear();
        self.heap.clear();
        self.protected_count = 0;
        let edge_ids: Vec<EdgeId> = self.m.edges.keys().copied().collect();
        for eid in edge_ids {
            self.refresh_edge(eid, options, use_heap);
        }
        self.scored = true;
    }

    fn score_edge(&self, edge: EdgeId, options: &LodOptions) -> CachedEdge {
        let [a, b] = self.m.edges[&edge].vertices;
        if self.pins.contains(&a)
            || self.pins.contains(&b)
            || self.attrs[&a].1.is_some() != self.attrs[&b].1.is_some()
            || self.attrs[&a].2.is_some() != self.attrs[&b].2.is_some()
        {
            return CachedEdge::Protected;
        }
        let q = self.quadrics[&a].plus(self.quadrics[&b]);
        let pa = self.m.vertices[&a];
        let pb = self.m.vertices[&b];
        let direction = sub(pb, pa);
        let length2 = dot(direction, direction);
        let mut out = [Candidate::ZERO; 5];
        let mut len = 0u8;
        let placements = q.placements_inline(pa, pb);
        for &position in placements.as_slice() {
            let t = (dot(sub(position, pa), direction) / length2).clamp(0., 1.);
            let blended_value = blended(self.attrs[&a], self.attrs[&b], t);
            let attr_term = if options.attribute_weight == 0. {
                0.
            } else {
                let value_channels = AttrChannels::from_corner(blended_value);
                options.attribute_weight
                    * attribute_cost_pair(
                        &self.clusters[&a],
                        &self.clusters[&b],
                        value_channels.as_slice(),
                    )
            };
            let cost = q.energy(position) + attr_term;
            if cost.is_finite() {
                let mut candidate = Candidate {
                    edge,
                    ends: [a, b],
                    position,
                    t,
                    cost,
                };
                if options.scores_fidelity() {
                    candidate.cost += self
                        .fidelity
                        .as_ref()
                        .unwrap()
                        .measure(&self.m, &self.incident, &candidate, blended_value)
                        .cost(options);
                }
                out[len as usize] = candidate;
                len += 1;
            }
        }
        CachedEdge::Eligible {
            candidates: out,
            len,
        }
    }

    fn refresh_edge(&mut self, eid: EdgeId, options: &LodOptions, push_heap: bool) {
        let new_cached = self.score_edge(eid, options);
        let new_prot = matches!(new_cached, CachedEdge::Protected);
        let old_prot = self
            .edge_cache
            .insert(eid, new_cached)
            .is_some_and(|old| matches!(old, CachedEdge::Protected));
        if new_prot && !old_prot {
            self.protected_count += 1;
        } else if !new_prot && old_prot {
            self.protected_count -= 1;
        }
        let ver = self.edge_version.entry(eid).or_insert(0);
        *ver = ver.wrapping_add(1);
        let current_ver = *ver;
        if push_heap && let CachedEdge::Eligible { candidates, len } = new_cached {
            for (idx, &candidate) in candidates[..len as usize].iter().enumerate() {
                self.heap.push(HeapEntry {
                    candidate,
                    placement_idx: idx as u8,
                    version: current_ver,
                });
            }
        }
    }

    fn remove_edge_from_cache(&mut self, eid: EdgeId) {
        if let Some(CachedEdge::Protected) = self.edge_cache.remove(&eid) {
            self.protected_count -= 1;
        }
        self.edge_version.remove(&eid);
    }

    fn recompute_vertex_attr_and_pin(&mut self, v: VertexId) -> bool {
        let old_attr = self.attrs.get(&v).copied();
        let old_pin = self.pins.contains(&v);
        let mut corner: Option<Corner> = None;
        let mut is_pinned = false;
        if let Some(faces) = self.incident.get(&v) {
            for &fid in faces {
                let f = &self.m.faces[&fid];
                let i = f.vertices.iter().position(|&x| x == v).unwrap();
                let value = (
                    f.corner_uvs[i],
                    self.m.game_attributes.uv1.get(&fid).map(|u| u[i]),
                    self.m.game_attributes.colors.get(&fid).map(|c| c[i]),
                    f.material,
                    f.shading,
                );
                if corner.is_some_and(|old| old != value) {
                    is_pinned = true;
                }
                corner = Some(value);
                if !is_pinned {
                    let flen = f.vertices.len();
                    let prev_v = f.vertices[(i + flen - 1) % flen];
                    let next_v = f.vertices[(i + 1) % flen];
                    for nb in [prev_v, next_v] {
                        let ek = key([v, nb]);
                        if self.edge_counts.get(&ek).copied().unwrap_or(0) != 2 {
                            is_pinned = true;
                            break;
                        }
                        let eid = self.edge_key_to_id[&ek];
                        let e = &self.m.edges[&eid];
                        if e.seam || e.crease > 0. {
                            is_pinned = true;
                            break;
                        }
                    }
                }
            }
        }
        if let Some(c) = corner {
            self.attrs.insert(v, c);
        } else {
            self.attrs.remove(&v);
        }
        if is_pinned {
            self.pins.insert(v);
        } else {
            self.pins.remove(&v);
        }
        old_attr != corner || old_pin != is_pinned
    }

    fn pop_valid(&mut self) -> Option<HeapEntry> {
        while let Some(entry) = self.heap.pop() {
            if self.edge_version.get(&entry.candidate.edge) == Some(&entry.version) {
                return Some(entry);
            }
        }
        None
    }

    fn peek_valid(&mut self) -> Option<&HeapEntry> {
        loop {
            let entry = self.heap.peek()?;
            let valid = self.edge_version.get(&entry.candidate.edge) == Some(&entry.version);
            if valid {
                return self.heap.peek();
            }
            self.heap.pop();
        }
    }

    fn commit_in_place(&mut self, options: &LodOptions, push_heap: bool) -> Result<(), ModelError> {
        let plan = std::mem::replace(&mut self.plan_scratch, local_contact::CollapsePlan::zero());
        let res = self.commit_in_place_inner(&plan, options, push_heap);
        self.plan_scratch = plan;
        res
    }

    fn commit_in_place_inner(
        &mut self,
        plan: &local_contact::CollapsePlan,
        options: &LodOptions,
        push_heap: bool,
    ) -> Result<(), ModelError> {
        let [a, b] = plan.ends;
        let mut one_ring_verts = std::mem::take(&mut self.one_ring_scratch);
        one_ring_verts.clear();
        one_ring_verts.push(a);
        for &fid in &plan.affected_faces {
            for &v in &self.m.faces[&fid].vertices {
                if v != b {
                    one_ring_verts.push(v);
                }
            }
        }
        one_ring_verts.sort_unstable();
        one_ring_verts.dedup();

        if let Some(reference) = &mut self.fidelity {
            reference.accept(&self.incident, plan.ends);
        }
        if options.method == LodMethod::QuadAware {
            let next_recency = self.recency.get(&key(plan.ends)).copied().unwrap_or(0) + 1;
            for &fid in &plan.affected_faces {
                let f = &self.m.faces[&fid];
                if f.vertices.len() == 4 {
                    for i in 0..4 {
                        if key([f.vertices[i], f.vertices[(i + 1) % 4]]) == key(plan.ends) {
                            self.recency.insert(
                                key([f.vertices[(i + 2) % 4], f.vertices[(i + 3) % 4]]),
                                next_recency,
                            );
                        }
                    }
                }
            }
        }

        // Remove collapsed faces from incident lists before removing them from `self.m`.
        for &fid in &plan.removed_faces {
            for &v in &self.m.faces[&fid].vertices {
                if v != b
                    && let Some(list) = self.incident.get_mut(&v)
                    && let Ok(pos) = list.binary_search(&fid)
                {
                    list.remove(pos);
                }
            }
        }
        self.incident.remove(&b);
        if let Some(list_a) = self.incident.get_mut(&a) {
            for mf in &plan.modified_faces {
                if let Err(pos) = list_a.binary_search(&mf.face) {
                    list_a.insert(pos, mf.face);
                }
            }
        }

        let apply_res = local_contact::apply_plan_to_mesh(
            &mut self.m,
            plan,
            &mut self.edge_counts,
            &mut self.edge_key_to_id,
            &mut self.removed_edge_scratch,
            &mut self.created_edge_scratch,
        );
        if let Err(err) = apply_res {
            self.one_ring_scratch = one_ring_verts;
            return Err(err);
        }
        self.local_surface.apply_plan(plan);

        let q = self
            .quadrics
            .remove(&a)
            .unwrap()
            .plus(self.quadrics.remove(&b).unwrap());
        self.quadrics.insert(a, q);
        let mut samples = self.clusters.remove(&a).unwrap();
        samples.extend(self.clusters.remove(&b).unwrap());
        self.clusters.insert(a, samples);

        self.tris = plan.new_triangle_count;
        self.collapsed += 1;
        self.diagnostics.last_pass_collapsed_edges += 1;

        self.attrs.remove(&b);
        self.pins.remove(&b);
        let scores_fidelity = options.scores_fidelity();
        let mut changed_verts = std::mem::take(&mut self.changed_verts_scratch);
        changed_verts.clear();
        for &v in &one_ring_verts {
            let changed = self.recompute_vertex_attr_and_pin(v);
            if v == a || changed || scores_fidelity {
                changed_verts.push(v);
            }
        }
        self.one_ring_scratch = one_ring_verts;

        let removed_edges = std::mem::take(&mut self.removed_edge_scratch);
        for eid in &removed_edges {
            self.remove_edge_from_cache(*eid);
        }
        self.removed_edge_scratch = removed_edges;

        let mut dirty_edges = std::mem::take(&mut self.dirty_edges_scratch);
        dirty_edges.clear();
        dirty_edges.extend_from_slice(&self.created_edge_scratch);
        for &v in &changed_verts {
            if let Some(faces) = self.incident.get(&v) {
                for &fid in faces {
                    let f = &self.m.faces[&fid];
                    let flen = f.vertices.len();
                    let i = f.vertices.iter().position(|&x| x == v).unwrap();
                    for nb in [
                        f.vertices[(i + flen - 1) % flen],
                        f.vertices[(i + 1) % flen],
                    ] {
                        if let Some(&eid) = self.edge_key_to_id.get(&key([v, nb])) {
                            dirty_edges.push(eid);
                        }
                    }
                }
            }
        }
        self.changed_verts_scratch = changed_verts;
        dirty_edges.sort_unstable();
        dirty_edges.dedup();
        for &eid in &dirty_edges {
            self.refresh_edge(eid, options, push_heap);
        }
        self.dirty_edges_scratch = dirty_edges;
        self.link_cache.clear();
        Ok(())
    }

    fn rebuild_indices_after_batch(&mut self, options: &LodOptions) -> Result<(), ModelError> {
        self.incident = fidelity::incident_faces(&self.m);
        self.edge_counts.clear();
        self.edge_counts.extend(counts(&self.m)?);
        self.edge_key_to_id.clear();
        for (&id, e) in &self.m.edges {
            self.edge_key_to_id.insert(key(e.vertices), id);
        }
        self.local_surface = local_contact::LocalSurface::from_mesh(&self.m)?;
        let (attrs_bt, pins_bt) = attributes(&self.m);
        self.attrs.clear();
        self.attrs.extend(attrs_bt);
        self.pins.clear();
        self.pins.extend(pins_bt);
        for e in self.m.edges.values() {
            if e.seam || e.crease > 0. || self.edge_counts[&key(e.vertices)] != 2 {
                self.pins.extend(e.vertices);
            }
        }
        self.scored = false;
        self.link_cache.clear();
        self.ensure_scored(options, false);
        Ok(())
    }

    fn try_candidate(
        &mut self,
        c: Candidate,
        target: usize,
        max_error: f32,
        options: &LodOptions,
        repair: &mut Option<repair::Reference>,
        use_heap: bool,
    ) -> Result<AttemptOutcome, ModelError> {
        if self.attempts >= 4096 {
            return Ok(AttemptOutcome::BudgetExhausted);
        }
        if repair
            .as_ref()
            .is_some_and(|r| self.diagnostics.quality_evaluations >= r.limits.max_evaluations)
            || self.surface_guard.as_ref().is_some_and(|guard| {
                self.diagnostics.quality_evaluations >= guard.limits.max_evaluations
            })
        {
            self.diagnostics.quality_budget_exhausted = true;
            return Ok(AttemptOutcome::BudgetExhausted);
        }
        self.attempts += 1;
        self.diagnostics.last_pass_attempts += 1;
        let [a, b] = c.ends;
        if self.clusters[&a].iter().chain(&self.clusters[&b]).any(|s| {
            let d = sub(s.p, c.position);
            dot(d, d) > f64::from(max_error).powi(2)
        }) {
            self.diagnostics.reject(Rejection::Displacement);
            return Ok(AttemptOutcome::Rejected);
        }
        let value = blended(self.attrs[&a], self.attrs[&b], c.t);
        if let Err(rejection) = local_contact::evaluate_collapse(
            &self.m,
            &c,
            value,
            &self.incident,
            &self.edge_counts,
            &mut self.local_surface,
            &mut self.link_cache,
            &mut self.plan_scratch,
        ) {
            self.diagnostics.reject(rejection);
            return Ok(AttemptOutcome::Rejected);
        }
        let n = self.plan_scratch.new_triangle_count;
        if n >= self.tris || n < target {
            self.diagnostics.reject(if n >= self.tris {
                Rejection::NoProgress
            } else {
                Rejection::TargetUndershoot
            });
            return Ok(AttemptOutcome::Rejected);
        }
        if options.limits_fidelity() {
            let metrics =
                self.fidelity
                    .as_ref()
                    .unwrap()
                    .measure(&self.m, &self.incident, &c, value);
            if let Err(rejection) = metrics.limit(options) {
                self.diagnostics.reject(rejection);
                return Ok(AttemptOutcome::Rejected);
            }
        }
        if self.surface_guard.is_none() && repair.is_none() {
            self.commit_in_place(options, use_heap)?;
            return Ok(AttemptOutcome::Accepted);
        }

        let next = local_contact::build_next_mesh(
            &self.m,
            &self.plan_scratch,
            &self.edge_counts,
            &self.edge_key_to_id,
        )?;
        if let Some(guard) = &mut self.surface_guard {
            self.diagnostics.quality_evaluations += 1;
            let report = guard.inspect(&next)?;
            if let Err(rejection) = guard.limits.check(&report) {
                self.diagnostics.reject(rejection);
                return Ok(AttemptOutcome::Rejected);
            }
            guard.accept(report);
        }
        let mut paired = None;
        let mut next_contacts_opt = None;
        if let Some(reference) = repair.as_mut() {
            self.diagnostics.quality_evaluations += 1;
            let report = reference.inspect(&next)?;
            if let Err(rejection) = reference.check_candidate(&report) {
                if reference.check_hard(&report).is_ok() {
                    let next_contacts = self.contacts.validate_candidate(&next)?;
                    paired = repair::try_batch(
                        reference,
                        &self.m,
                        &c,
                        &next,
                        &next_contacts,
                        n,
                        target,
                        max_error,
                        options,
                        &self.quadrics,
                        &self.clusters,
                        self.fidelity.as_ref(),
                        &mut self.attempts,
                        &mut self.diagnostics,
                    )?;
                    next_contacts_opt = Some(next_contacts);
                }
                if let Some(pair) = &paired {
                    reference.accept(pair.report.clone());
                } else {
                    self.diagnostics.reject(rejection);
                    return Ok(AttemptOutcome::Rejected);
                }
            } else {
                reference.accept(report);
            }
        }
        if let Some(pair) = paired {
            self.diagnostics.repair_batches += 1;
            self.diagnostics.largest_repair_batch = self
                .diagnostics
                .largest_repair_batch
                .max(1 + pair.steps.len());
            let mut steps = vec![(c, next, next_contacts_opt.unwrap(), n)];
            steps.extend(
                pair.steps
                    .into_iter()
                    .map(|step| (step.candidate, step.mesh, step.contacts, step.triangles)),
            );
            for (step_c, step_next, step_contacts, step_n) in steps {
                let [sa, sb] = step_c.ends;
                if let Some(reference) = &mut self.fidelity {
                    reference.accept(&fidelity::incident_faces(&self.m), step_c.ends);
                }
                if options.method == LodMethod::QuadAware {
                    let next_recency =
                        self.recency.get(&key(step_c.ends)).copied().unwrap_or(0) + 1;
                    for f in self.m.faces.values().filter(|f| f.vertices.len() == 4) {
                        for i in 0..4 {
                            if key([f.vertices[i], f.vertices[(i + 1) % 4]]) == key(step_c.ends) {
                                self.recency.insert(
                                    key([f.vertices[(i + 2) % 4], f.vertices[(i + 3) % 4]]),
                                    next_recency,
                                );
                            }
                        }
                    }
                }
                let q = self
                    .quadrics
                    .remove(&sa)
                    .unwrap()
                    .plus(self.quadrics.remove(&sb).unwrap());
                self.quadrics.insert(sa, q);
                let mut samples = self.clusters.remove(&sa).unwrap();
                samples.extend(self.clusters.remove(&sb).unwrap());
                self.clusters.insert(sa, samples);
                self.m = step_next;
                self.contacts = step_contacts;
                self.tris = step_n;
                self.collapsed += 1;
                self.diagnostics.last_pass_collapsed_edges += 1;
            }
            self.rebuild_indices_after_batch(options)?;
            return Ok(AttemptOutcome::Accepted);
        }
        if repair.is_some() {
            self.contacts = match next_contacts_opt {
                Some(nc) => nc,
                None => self.contacts.validate_candidate(&next)?,
            };
        }
        self.commit_in_place(options, use_heap)?;
        Ok(AttemptOutcome::Accepted)
    }

    fn run_until_target(
        &mut self,
        target: usize,
        max_error: f32,
        options: &LodOptions,
        repair: &mut Option<repair::Reference>,
    ) -> Result<(), ModelError> {
        let use_heap = repair.is_none();
        let mut rejected_this_pass = Vec::new();
        let mut group = Vec::new();
        while self.tris > target
            && self.attempts < 4096
            && !repair.as_ref().is_some_and(|r| r.success())
        {
            if repair
                .as_ref()
                .is_some_and(|r| self.diagnostics.quality_evaluations >= r.limits.max_evaluations)
                || self.surface_guard.as_ref().is_some_and(|guard| {
                    self.diagnostics.quality_evaluations >= guard.limits.max_evaluations
                })
            {
                self.diagnostics.quality_budget_exhausted = true;
                break;
            }
            self.ensure_scored(options, use_heap);
            self.diagnostics.passes += 1;
            self.diagnostics.last_pass_rejections = RejectionCounts::default();
            self.diagnostics.last_pass_attempts = 0;
            self.diagnostics.last_pass_collapsed_edges = 0;
            self.diagnostics.last_pass_protected_edge_skips = self.protected_count;
            self.diagnostics.protected_edge_skips += self.protected_count;

            let mut accepted = false;
            if use_heap {
                rejected_this_pass.clear();
                if options.method == LodMethod::QuadAware {
                    'groups: while let Some(first) = self.pop_valid() {
                        let anchor = first.candidate.cost;
                        let limit = anchor + options.near_equal_relative * anchor.abs().max(1e-12);
                        group.clear();
                        group.push(first);
                        while self.peek_valid().is_some_and(|e| e.candidate.cost <= limit) {
                            group.push(self.heap.pop().unwrap());
                        }
                        if group.len() > 1 {
                            let recency = &self.recency;
                            group.sort_by(|a, b| {
                                recency
                                    .get(&key(b.candidate.ends))
                                    .unwrap_or(&0)
                                    .cmp(recency.get(&key(a.candidate.ends)).unwrap_or(&0))
                                    .then(a.candidate.cost.total_cmp(&b.candidate.cost))
                                    .then(a.candidate.edge.cmp(&b.candidate.edge))
                                    .then(a.candidate.t.total_cmp(&b.candidate.t))
                            });
                        }
                        for idx in 0..group.len() {
                            let entry = group[idx];
                            match self.try_candidate(
                                entry.candidate,
                                target,
                                max_error,
                                options,
                                repair,
                                true,
                            )? {
                                AttemptOutcome::Accepted => {
                                    for &rem in &group[idx + 1..] {
                                        self.heap.push(rem);
                                    }
                                    accepted = true;
                                    break 'groups;
                                }
                                AttemptOutcome::Rejected => {
                                    rejected_this_pass.push(entry);
                                }
                                AttemptOutcome::BudgetExhausted => {
                                    for &rem in &group[idx..] {
                                        self.heap.push(rem);
                                    }
                                    break 'groups;
                                }
                            }
                        }
                    }
                } else {
                    while let Some(entry) = self.pop_valid() {
                        match self.try_candidate(
                            entry.candidate,
                            target,
                            max_error,
                            options,
                            repair,
                            true,
                        )? {
                            AttemptOutcome::Accepted => {
                                accepted = true;
                                break;
                            }
                            AttemptOutcome::Rejected => {
                                rejected_this_pass.push(entry);
                            }
                            AttemptOutcome::BudgetExhausted => {
                                self.heap.push(entry);
                                break;
                            }
                        }
                    }
                }
                for entry in rejected_this_pass.drain(..) {
                    if self.edge_version.get(&entry.candidate.edge) == Some(&entry.version) {
                        self.heap.push(entry);
                    }
                }
            } else {
                let mut candidates = Vec::new();
                for cached in self.edge_cache.values() {
                    if let CachedEdge::Eligible {
                        candidates: items,
                        len,
                    } = cached
                    {
                        candidates.extend_from_slice(&items[..*len as usize]);
                    }
                }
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
                            self.recency
                                .get(&key(b.ends))
                                .unwrap_or(&0)
                                .cmp(self.recency.get(&key(a.ends)).unwrap_or(&0))
                                .then(a.cost.total_cmp(&b.cost))
                                .then(a.edge.cmp(&b.edge))
                                .then(a.t.total_cmp(&b.t))
                        });
                        start = end;
                    }
                }
                for c in candidates {
                    match self.try_candidate(c, target, max_error, options, repair, false)? {
                        AttemptOutcome::Accepted => {
                            accepted = true;
                            break;
                        }
                        AttemptOutcome::Rejected => {}
                        AttemptOutcome::BudgetExhausted => break,
                    }
                }
            }
            if !accepted {
                break;
            }
        }
        Ok(())
    }

    fn build_lod(
        &self,
        mesh: PolyMesh,
        surface_guard: Option<surface_guard::Reference>,
        target: usize,
        options: &LodOptions,
        repair: Option<&repair::Reference>,
    ) -> QualityLod {
        let reduction_cost = mesh
            .vertices
            .iter()
            .map(|(v, &p)| {
                let attr_term = if options.attribute_weight == 0. {
                    0.
                } else {
                    let ch = self
                        .attrs
                        .get(v)
                        .copied()
                        .map(AttrChannels::from_corner)
                        .unwrap_or_default();
                    options.attribute_weight
                        * attribute_cost_slice(&self.clusters[v], ch.as_slice())
                };
                self.quadrics[v].energy(p) + attr_term
            })
            .sum::<f64>();
        let max_cluster_error = self
            .clusters
            .iter()
            .flat_map(|(v, samples)| {
                samples.iter().map(|s| {
                    let d = sub(s.p, mesh.vertices[v]);
                    dot(d, d).sqrt()
                })
            })
            .fold(0.0_f64, f64::max);
        let logical_quads = mesh
            .faces
            .values()
            .filter(|f| f.vertices.len() == 4)
            .count();
        let mut diagnostics = self.diagnostics.clone();
        diagnostics.budget_exhausted =
            self.tris > target && self.attempts >= 4096 && !repair.is_some_and(|r| r.success());
        let fidelity = self
            .fidelity
            .as_ref()
            .map(|reference| reference.report(&mesh));
        let termination = if repair.is_some_and(|r| r.success()) {
            "quality_repaired"
        } else if repair.is_some() && self.tris <= target {
            "minimum_triangles"
        } else if self.tris <= target {
            "target_reached"
        } else if diagnostics.quality_budget_exhausted {
            "quality_work_budget"
        } else if self.attempts >= 4096 {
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
        .into();
        QualityLod {
            lod: Lod {
                mesh,
                requested_triangles: target,
                actual_triangles: self.tris,
                target_reached: self.tris <= target,
                collapsed_edges: self.collapsed,
                termination,
            },
            method: options.method,
            reduction_cost: Some(reduction_cost),
            max_cluster_error,
            logical_quads,
            candidate_attempts: self.attempts,
            diagnostics: Some(diagnostics),
            fidelity,
            quality_guard: surface_guard.map(|guard| guard.finish()),
        }
    }

    fn snapshot(
        &self,
        target: usize,
        options: &LodOptions,
        repair: Option<&repair::Reference>,
    ) -> QualityLod {
        self.build_lod(
            self.m.clone(),
            self.surface_guard.clone(),
            target,
            options,
            repair,
        )
    }

    fn finish(
        mut self,
        target: usize,
        options: &LodOptions,
        repair: Option<&repair::Reference>,
    ) -> QualityLod {
        let mesh = std::mem::take(&mut self.m);
        let guard = self.surface_guard.take();
        self.build_lod(mesh, guard, target, options, repair)
    }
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
    let mut state = ReducerState::new(prepared)?;
    state.run_until_target(target, max_error, options, &mut repair)?;
    let lod = state.finish(target, options, repair.as_ref());
    Ok((lod, repair))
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
    if targets.len() == 1 {
        return Ok(vec![reduce_prepared(
            prepared, targets[0], max_error, options,
        )?]);
    }
    let mut levels: Vec<QualityLod> = Vec::with_capacity(targets.len());
    let mut state: Option<ReducerState> = None;
    let mut stalled_without_undershoot = false;
    let mut prefix_diverged = false;
    for (idx, &target) in targets.iter().enumerate() {
        // A later zero target must not mask an earlier level's rejection.
        if target == 0 {
            return Err(invalid("simplify needs target >0"));
        }
        let is_last = idx + 1 == targets.len();
        if stalled_without_undershoot {
            let mut cloned = levels.last().unwrap().clone();
            cloned.lod.requested_triangles = target;
            levels.push(cloned);
            continue;
        }
        let mut cur_state = if !prefix_diverged && let Some(s) = state.take() {
            s
        } else {
            ReducerState::new(prepared.clone())?
        };
        cur_state.run_until_target(target, max_error, options, &mut None)?;
        let undershoot = cur_state.diagnostics.rejections.target_undershoot > 0;
        let lod = if is_last || undershoot {
            cur_state.finish(target, options, None)
        } else {
            let snap = cur_state.snapshot(target, options, None);
            if snap.lod.target_reached {
                state = Some(cur_state);
            }
            snap
        };
        if !lod.lod.target_reached && !undershoot {
            stalled_without_undershoot = true;
        }
        if undershoot {
            prefix_diverged = true;
        }
        levels.push(lod);
    }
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

fn skin_weight_diff_sq(
    wa: &[crate::character_skin::Influence],
    wb: &[crate::character_skin::Influence],
) -> f64 {
    let mut diff_map = BTreeMap::<u32, f64>::new();
    for inf in wa {
        *diff_map.entry(inf.bone).or_default() += f64::from(inf.weight);
    }
    for inf in wb {
        *diff_map.entry(inf.bone).or_default() -= f64::from(inf.weight);
    }
    diff_map.values().map(|d| d * d).sum()
}

fn blend_skin_influences(
    wa: &[crate::character_skin::Influence],
    wb: &[crate::character_skin::Influence],
    t: f64,
) -> Vec<crate::character_skin::Influence> {
    let omt = (1.0 - t).clamp(0.0, 1.0);
    let tt = t.clamp(0.0, 1.0);
    let mut merged = BTreeMap::<u32, f64>::new();
    for inf in wa {
        *merged.entry(inf.bone).or_default() += omt * f64::from(inf.weight);
    }
    for inf in wb {
        *merged.entry(inf.bone).or_default() += tt * f64::from(inf.weight);
    }
    let mut ranked: Vec<(u32, f64)> = merged
        .into_iter()
        .filter(|&(_, w)| w > 1e-7 && w.is_finite())
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.truncate(crate::character_skin::MAX_INFLUENCES);
    if ranked.is_empty() {
        let fallback_bone = wa.first().or_else(|| wb.first()).map_or(0, |inf| inf.bone);
        return vec![crate::character_skin::Influence {
            bone: fallback_bone,
            weight: 1.0,
        }];
    }
    let total: f64 = ranked.iter().map(|&(_, w)| w).sum();
    let mut out: Vec<crate::character_skin::Influence> = ranked
        .into_iter()
        .filter_map(|(bone, w)| {
            let nw = (w / total) as f32;
            (nw > 0.0).then_some(crate::character_skin::Influence { bone, weight: nw })
        })
        .collect();
    if out.is_empty() {
        out.push(crate::character_skin::Influence {
            bone: wa.first().map_or(0, |inf| inf.bone),
            weight: 1.0,
        });
    }
    out.sort_by_key(|inf| inf.bone);
    out
}

/// Simplifies a rigged character mesh down to `target_triangles` using Garland–Heckbert QEM edge
/// collapses while preserving normalized 4-bone skin weights across every collapse, penalizing
/// collapses across bone-weight boundaries, and optionally pinning UV seams.
///
/// Guarantees both `validate(&out_mesh)` and `character_skin::validate(&out_mesh, rev, &out_skin)`.
pub fn simplify_skinned_mesh(
    mesh: &PolyMesh,
    skin: &crate::character_skin::CharacterSkin,
    target_triangles: usize,
    preserve_uv_seams: bool,
) -> Result<(PolyMesh, crate::character_skin::CharacterSkin), ModelError> {
    if target_triangles == 0 {
        return Err(invalid(
            "simplify_skinned_mesh requires target_triangles > 0",
        ));
    }
    let revision = skin.binding.source_revision;
    crate::character_skin::validate(mesh, revision, skin)?;

    let mut m = triangulated_copy(mesh)?;
    validate(&m)?;
    if m.faces.len() <= target_triangles {
        let mut out_skin =
            crate::character_skin::bind(&m, revision, skin.bones.clone(), skin.weights.clone())?;
        if !skin.clips.is_empty() {
            out_skin.clips = skin.clips.clone();
        }
        crate::character_skin::validate(&m, revision, &out_skin)?;
        return Ok((m, out_skin));
    }

    // Map each ascending live `VertexId` to its normalized skin weight list.
    let mut vert_weights: BTreeMap<VertexId, Vec<crate::character_skin::Influence>> = m
        .vertices
        .keys()
        .copied()
        .zip(skin.weights.iter().cloned())
        .collect();

    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in m.vertices.values() {
        for k in 0..3 {
            lo[k] = lo[k].min(f64::from(p[k]));
            hi[k] = hi[k].max(f64::from(p[k]));
        }
    }
    let diag = dot(
        [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]],
        [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]],
    )
    .sqrt()
    .max(1e-6);
    let skin_penalty_scale = 0.08 * diag * diag;

    let options = LodOptions {
        method: LodMethod::Qem,
        attribute_weight: if preserve_uv_seams { 0.5 } else { 0.1 },
        ..LodOptions::default()
    };
    let mut quadrics_map = quadrics::source_quadrics(&m, &options)?;
    let mut incident = fidelity::incident_faces(&m);
    let mut local_surface = local_contact::LocalSurface::from_mesh(&m)?;
    let mut edge_counts = local_contact::FastHashMap::with_capacity_and_hasher(
        m.edges.len(),
        local_contact::FastBuildHasher::default(),
    );
    edge_counts.extend(counts(&m)?);
    let mut edge_key_to_id = local_contact::FastHashMap::with_capacity_and_hasher(
        m.edges.len(),
        local_contact::FastBuildHasher::default(),
    );
    for (&eid, e) in &m.edges {
        edge_key_to_id.insert(key(e.vertices), eid);
    }

    // Collect corner attributes & pinned vertices (honoring `preserve_uv_seams`).
    let mut attrs = local_contact::FastHashMap::with_capacity_and_hasher(
        m.vertices.len(),
        local_contact::FastBuildHasher::default(),
    );
    let mut pins = local_contact::FastHashSet::with_capacity_and_hasher(
        64,
        local_contact::FastBuildHasher::default(),
    );
    let recompute_vertex =
        |v: VertexId,
         m: &PolyMesh,
         incident: &fidelity::IncidentFaces,
         edge_counts: &local_contact::FastHashMap<[VertexId; 2], usize>,
         edge_key_to_id: &local_contact::FastHashMap<[VertexId; 2], EdgeId>,
         attrs: &mut local_contact::FastHashMap<VertexId, Corner>,
         pins: &mut local_contact::FastHashSet<VertexId>| {
            let mut corner: Option<Corner> = None;
            let mut is_pinned = false;
            if let Some(faces) = incident.get(&v) {
                for &fid in faces {
                    let f = &m.faces[&fid];
                    let i = f.vertices.iter().position(|&x| x == v).unwrap();
                    let value = (
                        f.corner_uvs[i],
                        m.game_attributes.uv1.get(&fid).map(|u| u[i]),
                        m.game_attributes.colors.get(&fid).map(|c| c[i]),
                        f.material,
                        f.shading,
                    );
                    if let Some(old) = corner {
                        let mat_or_shade_diff = old.3 != value.3 || old.4 != value.4;
                        let uv_or_attr_diff =
                            old.0 != value.0 || old.1 != value.1 || old.2 != value.2;
                        if mat_or_shade_diff || (preserve_uv_seams && uv_or_attr_diff) {
                            is_pinned = true;
                        }
                    }
                    corner = Some(value);
                    if !is_pinned {
                        let flen = f.vertices.len();
                        for nb in [
                            f.vertices[(i + flen - 1) % flen],
                            f.vertices[(i + 1) % flen],
                        ] {
                            let ek = key([v, nb]);
                            if edge_counts.get(&ek).copied().unwrap_or(0) != 2 {
                                is_pinned = true;
                                break;
                            }
                            if let Some(&eid) = edge_key_to_id.get(&ek) {
                                let e = &m.edges[&eid];
                                if e.crease > 0.0 || (preserve_uv_seams && e.seam) {
                                    is_pinned = true;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
            if let Some(c) = corner {
                attrs.insert(v, c);
            } else {
                attrs.remove(&v);
            }
            if is_pinned {
                pins.insert(v);
            } else {
                pins.remove(&v);
            }
        };

    let init_verts: Vec<VertexId> = m.vertices.keys().copied().collect();
    for v in init_verts {
        recompute_vertex(
            v,
            &m,
            &incident,
            &edge_counts,
            &edge_key_to_id,
            &mut attrs,
            &mut pins,
        );
    }

    let mut edge_version = local_contact::FastHashMap::with_capacity_and_hasher(
        m.edges.len(),
        local_contact::FastBuildHasher::default(),
    );
    let mut heap = BinaryHeap::<HeapEntry>::new();

    let push_edge = |eid: EdgeId,
                     m: &PolyMesh,
                     pins: &local_contact::FastHashSet<VertexId>,
                     attrs: &local_contact::FastHashMap<VertexId, Corner>,
                     quadrics_map: &BTreeMap<VertexId, quadrics::Quadric>,
                     vert_weights: &BTreeMap<VertexId, Vec<crate::character_skin::Influence>>,
                     edge_version: &mut local_contact::FastHashMap<EdgeId, u32>,
                     heap: &mut BinaryHeap<HeapEntry>| {
        let Some(edge) = m.edges.get(&eid) else {
            return;
        };
        let [a, b] = edge.vertices;
        if pins.contains(&a)
            || pins.contains(&b)
            || attrs[&a].1.is_some() != attrs[&b].1.is_some()
            || attrs[&a].2.is_some() != attrs[&b].2.is_some()
            || attrs[&a].3 != attrs[&b].3
            || attrs[&a].4 != attrs[&b].4
        {
            return;
        }
        let ver = edge_version.entry(eid).or_insert(0);
        *ver = ver.wrapping_add(1);
        let current_ver = *ver;

        let q = quadrics_map[&a].plus(quadrics_map[&b]);
        let pa = m.vertices[&a];
        let pb = m.vertices[&b];
        let direction = sub(pb, pa);
        let length2 = dot(direction, direction).max(1e-18);
        let w_diff = skin_weight_diff_sq(&vert_weights[&a], &vert_weights[&b]);
        let skin_cost = skin_penalty_scale * w_diff;

        let placements = q.placements_inline(pa, pb);
        for (idx, &position) in placements.as_slice().iter().enumerate() {
            let t = (dot(sub(position, pa), direction) / length2).clamp(0.0, 1.0);
            let cost = q.energy(position) + skin_cost;
            if cost.is_finite() {
                heap.push(HeapEntry {
                    candidate: Candidate {
                        edge: eid,
                        ends: [a, b],
                        position,
                        t,
                        cost,
                    },
                    placement_idx: idx as u8,
                    version: current_ver,
                });
            }
        }
    };

    let all_eids: Vec<EdgeId> = m.edges.keys().copied().collect();
    for eid in all_eids {
        push_edge(
            eid,
            &m,
            &pins,
            &attrs,
            &quadrics_map,
            &vert_weights,
            &mut edge_version,
            &mut heap,
        );
    }

    let mut link_cache = local_contact::FastHashMap::with_capacity_and_hasher(
        64,
        local_contact::FastBuildHasher::default(),
    );
    let mut plan_scratch = local_contact::CollapsePlan::empty();
    let mut removed_edge_scratch = Vec::new();
    let mut created_edge_scratch = Vec::new();
    let mut tris = m.faces.len();
    let max_attempts = (m.faces.len() * 12).max(4096);
    let mut attempts = 0usize;

    while tris > target_triangles && attempts < max_attempts {
        let Some(entry) = heap.pop() else {
            break;
        };
        if edge_version.get(&entry.candidate.edge) != Some(&entry.version) {
            continue;
        }
        attempts += 1;
        let c = entry.candidate;
        let [a, b] = c.ends;
        if !m.vertices.contains_key(&a) || !m.vertices.contains_key(&b) {
            continue;
        }
        if pins.contains(&a) || pins.contains(&b) {
            continue;
        }
        let value = blended(attrs[&a], attrs[&b], c.t);
        if local_contact::evaluate_collapse(
            &m,
            &c,
            value,
            &incident,
            &edge_counts,
            &mut local_surface,
            &mut link_cache,
            &mut plan_scratch,
        )
        .is_err()
        {
            continue;
        }
        if plan_scratch.new_triangle_count >= tris || plan_scratch.new_triangle_count < 4 {
            continue;
        }

        let mut one_ring = Vec::new();
        one_ring.push(a);
        for &fid in &plan_scratch.affected_faces {
            for &v in &m.faces[&fid].vertices {
                if v != b {
                    one_ring.push(v);
                }
            }
        }
        one_ring.sort_unstable();
        one_ring.dedup();

        // Update incident lists before applying collapse to `m`.
        for &fid in &plan_scratch.removed_faces {
            for &v in &m.faces[&fid].vertices {
                if v != b
                    && let Some(list) = incident.get_mut(&v)
                    && let Ok(pos) = list.binary_search(&fid)
                {
                    list.remove(pos);
                }
            }
        }
        incident.remove(&b);
        if let Some(list_a) = incident.get_mut(&a) {
            for mf in &plan_scratch.modified_faces {
                if let Err(pos) = list_a.binary_search(&mf.face) {
                    list_a.insert(pos, mf.face);
                }
            }
        }

        if local_contact::apply_plan_to_mesh(
            &mut m,
            &plan_scratch,
            &mut edge_counts,
            &mut edge_key_to_id,
            &mut removed_edge_scratch,
            &mut created_edge_scratch,
        )
        .is_err()
        {
            break;
        }
        local_surface.apply_plan(&plan_scratch);

        // Merge QEM quadrics and blend normalized skin weights `(1 - t) * w_a + t * w_b`.
        let q = quadrics_map
            .remove(&a)
            .unwrap()
            .plus(quadrics_map.remove(&b).unwrap());
        quadrics_map.insert(a, q);
        let wa = vert_weights.remove(&a).unwrap();
        let wb = vert_weights.remove(&b).unwrap();
        let merged_w = blend_skin_influences(&wa, &wb, c.t);
        vert_weights.insert(a, merged_w);

        tris = plan_scratch.new_triangle_count;
        attrs.remove(&b);
        pins.remove(&b);
        for &eid in &removed_edge_scratch {
            edge_version.remove(&eid);
        }

        for &v in &one_ring {
            recompute_vertex(
                v,
                &m,
                &incident,
                &edge_counts,
                &edge_key_to_id,
                &mut attrs,
                &mut pins,
            );
        }
        let mut dirty_edges = created_edge_scratch.clone();
        for &v in &one_ring {
            if let Some(faces) = incident.get(&v) {
                for &fid in faces {
                    let f = &m.faces[&fid];
                    let flen = f.vertices.len();
                    if let Some(i) = f.vertices.iter().position(|&x| x == v) {
                        for nb in [
                            f.vertices[(i + flen - 1) % flen],
                            f.vertices[(i + 1) % flen],
                        ] {
                            if let Some(&eid) = edge_key_to_id.get(&key([v, nb])) {
                                dirty_edges.push(eid);
                            }
                        }
                    }
                }
            }
        }
        dirty_edges.sort_unstable();
        dirty_edges.dedup();
        for eid in dirty_edges {
            push_edge(
                eid,
                &m,
                &pins,
                &attrs,
                &quadrics_map,
                &vert_weights,
                &mut edge_version,
                &mut heap,
            );
        }
        link_cache.clear();
    }

    validate(&m)?;
    let final_weights: Vec<Vec<crate::character_skin::Influence>> = m
        .vertices
        .keys()
        .map(|vid| vert_weights[vid].clone())
        .collect();
    let mut out_skin =
        crate::character_skin::bind(&m, revision, skin.bones.clone(), final_weights)?;
    if !skin.clips.is_empty() {
        out_skin.clips = skin.clips.clone();
    }
    crate::character_skin::validate(&m, revision, &out_skin)?;
    Ok((m, out_skin))
}
