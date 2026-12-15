//! Bounded exact audit using persistent source vertex IDs as correspondence.
//! Distinct corner classes and edge-side classes are compared, not incident
//! multiplicities. This does not certify interpolated appearance, deformation,
//! analytic continuity, or topological equivalence.
use crate::{EdgeId, FaceId, FaceShading, ModelError, PolyMesh, VertexId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_HOTSPOTS: usize = 64;
pub const SCOPE: &str = "Exact protected source vertex positions, distinct incident UV0/UV1/RGBA/material/shading classes, protected edge segments, seam/crease metadata and distinct edge-side classes using persistent vertex IDs. Incident multiplicities and numeric edge/face IDs may change. No appearance, interpolation, deformation, analytic continuity or topological equivalence certification.";
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    #[schemars(range(min = 1, max = 64))]
    pub hotspot_limit: usize,
}
impl Default for Options {
    fn default() -> Self {
        Self { hotspot_limit: 16 }
    }
}
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
pub struct CornerClass {
    pub uv0_bits: [u32; 2],
    pub uv1_bits: Option<[u32; 2]>,
    pub color_bits: Option<[u32; 4]>,
    pub material: u32,
    pub smooth_shading: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FailureReason {
    MissingVertex,
    PositionChanged,
    CornerClassesChanged,
    MissingEdge,
    EndpointPositionsChanged,
    SeamChanged,
    CreaseChanged,
    EdgeSideClassesChanged,
    ChannelAvailabilityChanged,
    MaterialShadingLabelsChanged,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct VertexWitness {
    pub source_vertex: VertexId,
    pub reasons: Vec<FailureReason>,
    pub source_position_bits: [u32; 3],
    pub candidate_position_bits: Option<[u32; 3]>,
    pub source_class_count: usize,
    pub candidate_class_count: usize,
    /// First missing and extra distinct classes, not the complete unbounded set.
    pub missing_class: Option<CornerClass>,
    pub extra_class: Option<CornerClass>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ProtectionReasons {
    pub boundary: bool,
    pub seam: bool,
    pub crease: bool,
    pub corner_or_material_or_shading_discontinuity: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EdgeWitness {
    pub source_edge: EdgeId,
    pub candidate_edge: Option<EdgeId>,
    pub source_vertices: [VertexId; 2],
    pub protection: ProtectionReasons,
    pub reasons: Vec<FailureReason>,
    pub source_seam: bool,
    pub candidate_seam: Option<bool>,
    pub source_crease_bits: u32,
    pub candidate_crease_bits: Option<u32>,
    pub source_side_count: usize,
    pub candidate_side_count: usize,
    pub missing_side: Option<[CornerClass; 2]>,
    pub extra_side: Option<[CornerClass; 2]>,
}
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
pub struct ChannelAvailability {
    pub uv1: bool,
    pub color: bool,
}
#[derive(
    Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
pub struct MaterialShadingLabel {
    pub material: u32,
    pub smooth_shading: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Report {
    pub passed: bool,
    pub scope: String,
    pub options: Options,
    pub protected_vertices: usize,
    pub protected_edges: usize,
    pub failed_vertices: usize,
    pub failed_edges: usize,
    /// Failed vertices + failed edges + global failures; not individual reasons.
    pub total_failures: usize,
    /// Exact set of per-face optional channel availability combinations. UV0 is mandatory.
    pub channel_availability_exact: bool,
    pub material_shading_labels_exact: bool,
    pub global_failures: Vec<FailureReason>,
    pub missing_channel_availability: Option<ChannelAvailability>,
    pub extra_channel_availability: Option<ChannelAvailability>,
    pub missing_material_shading_label: Option<MaterialShadingLabel>,
    pub extra_material_shading_label: Option<MaterialShadingLabel>,
    /// Deterministic failures only, each limited by options.hotspot_limit.
    pub vertex_hotspots: Vec<VertexWitness>,
    pub edge_hotspots: Vec<EdgeWitness>,
}
type Pair = [VertexId; 2];
type Classes = BTreeMap<VertexId, BTreeSet<CornerClass>>;
type Sides = BTreeMap<Pair, BTreeSet<[CornerClass; 2]>>;
type Incidence = BTreeMap<Pair, usize>;
fn pair(mut ends: Pair) -> Pair {
    ends.sort();
    ends
}
fn class(mesh: &PolyMesh, face: FaceId, i: usize) -> CornerClass {
    let f = &mesh.faces[&face];
    CornerClass {
        uv0_bits: f.corner_uvs[i].map(f32::to_bits),
        uv1_bits: mesh
            .game_attributes
            .uv1
            .get(&face)
            .map(|u| u[i].map(f32::to_bits)),
        color_bits: mesh
            .game_attributes
            .colors
            .get(&face)
            .map(|u| u[i].map(f32::to_bits)),
        material: f.material,
        smooth_shading: f.shading == FaceShading::Smooth,
    }
}
fn classes(mesh: &PolyMesh) -> Result<(Classes, Sides, Incidence), ModelError> {
    let mut vertices = Classes::new();
    let mut sides = Sides::new();
    let mut incidence = BTreeMap::new();
    for (&id, f) in &mesh.faces {
        for (i, &v) in f.vertices.iter().enumerate() {
            vertices.entry(v).or_default().insert(class(mesh, id, i));
        }
        for (i, j) in f.boundary_corner_pairs()? {
            let (i, j) = if f.vertices[i] < f.vertices[j] {
                (i, j)
            } else {
                (j, i)
            };
            let ends = [f.vertices[i], f.vertices[j]];
            sides
                .entry(ends)
                .or_default()
                .insert([class(mesh, id, i), class(mesh, id, j)]);
            *incidence.entry(ends).or_default() += 1;
        }
    }
    Ok((vertices, sides, incidence))
}
fn availability(mesh: &PolyMesh) -> BTreeSet<ChannelAvailability> {
    mesh.faces
        .keys()
        .map(|id| ChannelAvailability {
            uv1: mesh.game_attributes.uv1.contains_key(id),
            color: mesh.game_attributes.colors.contains_key(id),
        })
        .collect()
}
fn labels(mesh: &PolyMesh) -> BTreeSet<MaterialShadingLabel> {
    mesh.faces
        .values()
        .map(|f| MaterialShadingLabel {
            material: f.material,
            smooth_shading: f.shading == FaceShading::Smooth,
        })
        .collect()
}
fn difference<T: Ord + Clone>(a: &BTreeSet<T>, b: &BTreeSet<T>) -> Option<T> {
    a.difference(b).next().cloned()
}
/// Invalid/budget-exceeding inputs reject before correspondence-map construction.
/// Valid changes to a protected feature return a report with `passed == false`.
pub fn inspect(
    source: &PolyMesh,
    candidate: &PolyMesh,
    options: &Options,
) -> Result<Report, ModelError> {
    if !(1..=MAX_HOTSPOTS).contains(&options.hotspot_limit) {
        return Err(ModelError::Invalid(
            "attribute preservation hotspot_limit must be 1..64".into(),
        ));
    }
    if source.faces.is_empty() {
        return Err(ModelError::Invalid(
            "attribute preservation requires a nonempty source surface".into(),
        ));
    }
    // Same preflight limits and represented topology/attribute validation as quality.
    crate::quality::bounded_triangulation(source)?;
    crate::quality::bounded_triangulation(candidate)?;
    let (sc, ss, incidence) = classes(source)?;
    let (cc, cs, _) = classes(candidate)?;
    let sa = availability(source);
    let ca = availability(candidate);
    let sl = labels(source);
    let cl = labels(candidate);
    let mut report = Report {
        passed: false,
        scope: SCOPE.into(),
        options: options.clone(),
        protected_vertices: 0,
        protected_edges: 0,
        failed_vertices: 0,
        failed_edges: 0,
        total_failures: 0,
        channel_availability_exact: sa == ca,
        material_shading_labels_exact: sl == cl,
        global_failures: vec![],
        missing_channel_availability: difference(&sa, &ca),
        extra_channel_availability: difference(&ca, &sa),
        missing_material_shading_label: difference(&sl, &cl),
        extra_material_shading_label: difference(&cl, &sl),
        vertex_hotspots: vec![],
        edge_hotspots: vec![],
    };
    if sa != ca {
        report
            .global_failures
            .push(FailureReason::ChannelAvailabilityChanged);
    }
    if sl != cl {
        report
            .global_failures
            .push(FailureReason::MaterialShadingLabelsChanged);
    }
    let ce = candidate
        .edges
        .iter()
        .map(|(&id, e)| (pair(e.vertices), (id, e)))
        .collect::<BTreeMap<_, _>>();
    let mut protected = sc
        .iter()
        .filter(|(_, c)| c.len() > 1)
        .map(|(&v, _)| v)
        .collect::<BTreeSet<_>>();
    let exact_position = |v: &VertexId| {
        candidate.vertices.get(v).map(|p| p.map(f32::to_bits))
            == Some(source.vertices[v].map(f32::to_bits))
    };
    for (&id, edge) in &source.edges {
        let ends = pair(edge.vertices);
        let protection = ProtectionReasons {
            boundary: incidence[&ends] != 2,
            seam: edge.seam,
            crease: edge.crease > 0.,
            corner_or_material_or_shading_discontinuity: ss[&ends].len() > 1,
        };
        if !(protection.boundary
            || protection.seam
            || protection.crease
            || protection.corner_or_material_or_shading_discontinuity)
        {
            continue;
        }
        report.protected_edges += 1;
        protected.extend(ends);
        let current = ce.get(&ends);
        let mut reasons = vec![];
        if current.is_none() {
            reasons.push(FailureReason::MissingEdge);
        }
        if !ends.iter().all(exact_position) {
            reasons.push(FailureReason::EndpointPositionsChanged);
        }
        if let Some((_, e)) = current {
            if e.seam != edge.seam {
                reasons.push(FailureReason::SeamChanged);
            }
            if e.crease.to_bits() != edge.crease.to_bits() {
                reasons.push(FailureReason::CreaseChanged);
            }
        }
        let empty = BTreeSet::new();
        let candidate_sides = cs.get(&ends).unwrap_or(&empty);
        if ss[&ends] != *candidate_sides {
            reasons.push(FailureReason::EdgeSideClassesChanged);
        }
        if !reasons.is_empty() {
            report.failed_edges += 1;
            if report.edge_hotspots.len() < options.hotspot_limit {
                report.edge_hotspots.push(EdgeWitness {
                    source_edge: id,
                    candidate_edge: current.map(|(id, _)| *id),
                    source_vertices: ends,
                    protection,
                    reasons,
                    source_seam: edge.seam,
                    candidate_seam: current.map(|(_, e)| e.seam),
                    source_crease_bits: edge.crease.to_bits(),
                    candidate_crease_bits: current.map(|(_, e)| e.crease.to_bits()),
                    source_side_count: ss[&ends].len(),
                    candidate_side_count: candidate_sides.len(),
                    missing_side: difference(&ss[&ends], candidate_sides),
                    extra_side: difference(candidate_sides, &ss[&ends]),
                });
            }
        }
    }
    report.protected_vertices = protected.len();
    for v in protected {
        let mut reasons = vec![];
        if !candidate.vertices.contains_key(&v) {
            reasons.push(FailureReason::MissingVertex);
        } else if !exact_position(&v) {
            reasons.push(FailureReason::PositionChanged);
        }
        let empty = BTreeSet::new();
        let source_classes = sc.get(&v).unwrap_or(&empty);
        let candidate_classes = cc.get(&v).unwrap_or(&empty);
        if source_classes != candidate_classes {
            reasons.push(FailureReason::CornerClassesChanged);
        }
        if !reasons.is_empty() {
            report.failed_vertices += 1;
            if report.vertex_hotspots.len() < options.hotspot_limit {
                report.vertex_hotspots.push(VertexWitness {
                    source_vertex: v,
                    reasons,
                    source_position_bits: source.vertices[&v].map(f32::to_bits),
                    candidate_position_bits: candidate
                        .vertices
                        .get(&v)
                        .map(|p| p.map(f32::to_bits)),
                    source_class_count: source_classes.len(),
                    candidate_class_count: candidate_classes.len(),
                    missing_class: difference(source_classes, candidate_classes),
                    extra_class: difference(candidate_classes, source_classes),
                });
            }
        }
    }
    report.total_failures =
        report.failed_vertices + report.failed_edges + report.global_failures.len();
    report.passed = report.total_failures == 0;
    Ok(report)
}
