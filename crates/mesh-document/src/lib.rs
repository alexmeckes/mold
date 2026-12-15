#![forbid(unsafe_code)]
#![recursion_limit = "256"]
//! Validated polygon documents with private preparation and revision-guarded publication.
//! Execution is supplied by the caller; this crate never selects a fallback backend.
use mesh_model::{
    BooleanKind, EdgeId, FaceId, FaceShading, Operation, OperationPlan, PolyMesh, QuadDiagonal,
    VertexId,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::atomic::{AtomicU64, Ordering},
};
pub mod assembly;
pub mod components;
pub mod guards;
pub mod local_parts;
pub mod mesh_edit;
mod native;
mod parting_cut_ancestry;
mod plane_trim_ancestry;
pub mod precise;
pub mod precise_features;
pub mod program;
pub mod program_anatomy;
pub mod program_attached_chain_loft;
pub mod program_attached_curve;
pub mod program_attached_loft;
pub mod program_boundary;
pub mod program_boundary_row_control;
pub mod program_building;
pub mod program_cap_boundary_region;
pub mod program_character;
pub mod program_connected_bevel;
pub mod program_constrained_form;
pub mod program_controlled_bevel;
pub mod program_curved_modeling;
pub mod program_detail;
pub mod program_dimensional_junction;
pub mod program_directional_shell;
pub mod program_edge_path_sweep;
pub mod program_facial;
pub mod program_features;
pub mod program_form_control;
pub mod program_game;
pub mod program_mesh_edit;
pub mod program_mirror_weld;
pub mod program_organic;
pub mod program_parting_cut;
pub mod program_paths;
pub mod program_perforated_region_extrude;
pub mod program_perforated_surface_inset;
pub mod program_planar_offset;
pub mod program_plane_trim;
pub mod program_plants;
pub mod program_pockets;
pub mod program_profile_junction;
pub mod program_profile_solid;
pub mod program_quad_bevel_route;
pub mod program_quad_connections;
pub mod program_quad_detail_graph;
pub mod program_quad_profile_graph;
pub mod program_quad_profile_network;
pub mod program_quad_profile_network_blended;
pub mod program_quad_profile_network_curved;
pub mod program_quad_profile_network_extended;
pub mod program_quad_profile_network_refined;
pub mod program_resources;
pub mod program_sampled_surface;
pub mod program_section_extrude;
pub mod program_shell_holed_sheet;
pub mod program_shoulders;
pub mod program_site_modeling;
pub mod program_stitch_boundary_loops;
pub mod program_subdivision;
pub mod program_support_rows;
pub mod program_surface_control;
pub mod program_surface_profile_network;
pub mod program_surface_profile_paths;
pub mod program_surface_profile_paths_finished;
pub mod program_surface_resources;
pub mod program_surface_topology;
pub mod program_variable_shell;
pub mod program_vegetation;
pub mod schema;
pub mod targets;
use native::capabilities;
pub use native::{
    CurrentCheckpointReport, DIMENSION_TARGET_KINDS, MAX_DIMENSION_TARGET_BYTES,
    MAX_DIMENSION_TARGET_DEPTH, MAX_DIMENSION_TARGET_NODES,
};
const SCHEMA: u32 = 1;
const OPERATION_VERSION: u32 = 1;
const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
static NEXT_DOCUMENT: AtomicU64 = AtomicU64::new(1);
#[derive(Debug, thiserror::Error)]
pub enum DocumentError {
    #[error("candidate does not satisfy transaction goals")]
    Goals(Box<guards::GuardReport>),
    #[error("construction program {step:?}: {condition}")]
    Program {
        step: Option<String>,
        condition: String,
        candidates: Vec<EntityRef>,
        candidate_count: usize,
        #[source]
        source: Option<Box<DocumentError>>,
    },
    #[error("model: {0}")]
    Model(#[source] mesh_model::ModelError),
    #[error("operation {index}: {source}")]
    Operation {
        index: usize,
        operation: Box<Operation>,
        #[source]
        source: mesh_model::ModelError,
    },
    #[error("executor {backend}: {reason}")]
    Execution { backend: String, reason: String },
    #[error("stale transaction or transaction belongs to another document")]
    Stale,
    #[error("request ID was already used with different commands")]
    RequestConflict,
    #[error(
        "request ID was retired by a current-state checkpoint; historical replay is unavailable; inspect current state before submitting a new mutation"
    )]
    RequestRetired,
    #[error("invalid document: {0}")]
    Invalid(String),
    #[error("nothing to undo/redo")]
    NoHistory,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}
pub type Result<T> = std::result::Result<T, DocumentError>;
/// The production adapter must identify its actual backend. Reference executors
/// are appropriate for tests/oracles, never silently substituted by the document.
pub trait Executor {
    fn backend_name(&self) -> &str;
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String>;
    /// Production adapters retain structured geometric failures from actual
    /// output validation. Existing adapters can keep their string error API.
    fn execute_detailed(
        &mut self,
        plan: &OperationPlan,
    ) -> std::result::Result<PolyMesh, ExecutionFailure> {
        self.execute(plan).map_err(ExecutionFailure::Backend)
    }
}
#[derive(Debug, thiserror::Error)]
pub enum ExecutionFailure {
    #[error("{0}")]
    Backend(String),
    #[error(transparent)]
    Model(#[from] mesh_model::ModelError),
}
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(
    tag = "kind",
    content = "id",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum EntityRef {
    Vertex(VertexId),
    Edge(EdgeId),
    Face(FaceId),
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    pub entities: Vec<EntityRef>,
}
impl Selection {
    pub fn faces(ids: impl IntoIterator<Item = FaceId>) -> Self {
        Self {
            entities: ids.into_iter().map(EntityRef::Face).collect(),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    PreciseRevolve {
        source: mesh_model::precise::constructors::RevolveSource,
        params: mesh_model::precise::constructors::RevolveParams,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseProfileSweep {
        source: mesh_model::precise::profile_solid::ProfileSource,
        params: mesh_model::precise::constructors::SweepParams,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseLoft {
        source: mesh_model::precise::constructors::LoftSource,
        params: mesh_model::precise::constructors::LoftParams,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseOpenSweep {
        source: mesh_model::precise::constructors::OpenSweepSource,
        params: mesh_model::precise::constructors::OpenSweepParams,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseProfileSolid {
        profile: mesh_model::precise::profile_solid::ProfileSource,
        params: mesh_model::precise::profile_solid::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_prefix: Option<String>,
    },
    PreciseFeatureStack {
        action: precise_features::Action,
    },
    /// Compare the original transaction base to its final private candidate.
    CheckGoals {
        goals: Vec<guards::Goal>,
    },
    SelectTarget {
        name: String,
        target: program::Target,
    },
    ApplyToTarget {
        target: program::Target,
        operation: SelectionOperation,
        #[serde(default)]
        output_prefix: Option<String>,
    },
    DefineComponent {
        name: String,
        selection: components::ComponentSelection,
    },
    RemoveComponent {
        name: String,
    },
    DefineProgram {
        program: program::Program,
    },
    SetParameters {
        values: BTreeMap<String, f64>,
    },
    ReplaceProgram {
        program: program::Program,
    },
    BakeProgram {},
    SelectQuery {
        name: String,
        query: mesh_model::queries::Query,
    },
    SelectNormal {
        name: String,
        normal: [f64; 3],
        min_dot: f64,
    },
    ApplyToSelection {
        name: String,
        operation: SelectionOperation,
        #[serde(default)]
        output_prefix: Option<String>,
    },
    Operation {
        operation: Operation,
        #[serde(default)]
        output_prefix: Option<String>,
    },
    SetSelection {
        name: String,
        selection: Selection,
    },
    SelectOutput {
        name: String,
        role: String,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Vertex,
    Edge,
    Face,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SelectionOperation {
    QuadPatchReplace {
        params: Box<mesh_model::quad_patch_replace::QuadPatchReplaceParams>,
    },
    BevelQuadChain {
        params: mesh_model::quad_chain_bevel::Params,
    },
    InsertQuadChainStations {
        params: mesh_model::quad_chain_stations::Params,
    },
    QuadDetailGraph {
        params: program_quad_detail_graph::SelectionParams,
    },
    QuadProfileGraph {
        graph: String,
        params: program_quad_profile_graph::SelectionParams,
    },
    QuadProfileNetwork {
        graph: String,
        params: program_quad_profile_network::SelectionParams,
    },
    QuadProfileNetworkRefined {
        graph: String,
        params: program_quad_profile_network_refined::SelectionParams,
    },
    QuadProfileNetworkBlended {
        graph: String,
        params: program_quad_profile_network_blended::SelectionParams,
    },
    QuadProfileNetworkExtended {
        graph: String,
        params: program_quad_profile_network_extended::SelectionParams,
    },
    TerrainCorridor {
        params: mesh_model::terrain_corridor::TerrainCorridorParams,
    },
    TerrainEarthwork {
        params: mesh_model::terrain_earthwork::TerrainEarthworkParams,
    },
    RetainingWall {
        params: mesh_model::retaining_wall::RetainingWallParams,
    },
    TerrainGrade {
        params: mesh_model::terrain_grade::TerrainGradeParams,
    },
    TerrainFootprint {
        params: mesh_model::terrain_footprint::TerrainFootprintParams,
    },
    TerrainNetwork {
        params: mesh_model::terrain_network::TerrainNetworkParams,
    },
    TerrainStrip {
        params: mesh_model::terrain_strip::TerrainStripParams,
    },
    SurfaceProfilePaths {
        params: Box<program_surface_profile_paths::SelectionParams>,
    },
    SurfaceProfilePathsFinished {
        params: Box<program_surface_profile_paths_finished::SelectionParams>,
    },
    SurfaceProfileNetwork {
        graph: String,
        params: program_surface_profile_network::SelectionParams,
    },
    QuadProfileNetworkCurved {
        graph: String,
        params: program_quad_profile_network_curved::SelectionParams,
    },
    BevelQuadRoute {
        params: program_quad_bevel_route::SelectionParams,
    },
    BevelQuadChainsConnected {
        params: mesh_model::connected_quad_bevel::Params,
    },
    BevelQuadChainTerminated {
        params: program_connected_bevel::SelectionTerminated,
    },
    BevelQuadChainControlled {
        params: program_controlled_bevel::SelectionControlled,
    },
    BevelQuadCorner {
        params: mesh_model::quad_corner_bevel::Params,
    },
    InsetPerforatedSurfaceRegion {
        holes: Vec<program_perforated_region_extrude::SelectionHole>,
        params: Box<mesh_model::perforated_surface_inset::Params>,
    },
    InsetSurfaceRegion {
        params: mesh_model::inset_surface_region::Params,
    },
    InsetCurvedRegion {
        params: mesh_model::inset_curved_region::Params,
    },
    QuadRegionInset {
        params: mesh_model::quad_region_inset::Params,
    },
    QuadInsetBand {
        params: mesh_model::quad_inset_band::QuadInsetBandParams,
    },
    SolvedPartialQuadStripRemove {
        params: Box<mesh_model::solved_partial_quad_strip_remove::Params>,
    },
    SolvedQuadStripInsert {
        params: mesh_model::solved_quad_strip_insert::Params,
    },
    ProfileQuadRow {
        params: Box<mesh_model::profile_quad_row::Params>,
    },
    EdgePathSweep {
        params: Box<program_edge_path_sweep::SelectionParams>,
    },
    SolvedPartialQuadStripInsert {
        params: mesh_model::solved_partial_quad_strip_insert::Params,
    },
    PartialQuadStripInsert {
        params: Box<mesh_model::partial_quad_strip_insert::Params>,
    },
    PartialQuadStripRemove {
        params: Box<mesh_model::partial_quad_strip_remove::Params>,
    },
    QuadStripRemove {
        params: mesh_model::quad_strip_remove::Params,
    },
    SurfaceOffsetBand {
        params: program_facial::SelectionBand,
    },
    IrregularQuadFill {
        params: Box<mesh_model::irregular_quad_fill::IrregularQuadFillPatch>,
    },
    AdaptiveQuadBridge {
        second: String,
        params: Box<mesh_model::adaptive_quad_bridge::Params>,
    },
    ProfileJunctionPatch {
        params: Box<mesh_model::profile_junction_patch::Params>,
    },
    DimensionalProfileJunction {
        params: Box<mesh_model::dimensional_profile_junction::Params>,
    },
    BoundaryBlendingRows {
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_model::boundary_blending_rows::Params>,
    },
    BoundaryRowControl {
        #[serde(default)]
        pins: Option<String>,
        params: Box<mesh_model::boundary_row_control::Params>,
    },
    TangentJunctionPatch {
        params: Box<mesh_model::tangent_junction_patch::Params>,
    },
    GeneratedPolePatch {
        params: Box<mesh_model::generated_pole_patch::Params>,
    },
    ControlledShoulderTransition {
        second: String,
        #[serde(default)]
        replace_faces: Option<String>,
        params: Box<mesh_model::controlled_shoulder_transition::Params>,
    },
    GuidedIrregularQuadFill {
        params: Box<mesh_model::guided_irregular_quad_fill::Params>,
    },
    RemeshDensity {
        #[serde(default)]
        pins: Option<String>,
        params: program_facial::SelectionDensity,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    VolumeArap {
        #[serde(default)]
        pins: Option<String>,
        handles: Vec<program_anatomy::SelectionHandle>,
        params: program_facial::SelectionVolume,
    },
    SurfaceTrace {
        params: program_anatomy::SelectionTrace,
    },
    CurveSculpt {
        #[serde(default)]
        pins: Option<String>,
        #[serde(default)]
        masks: Vec<program_character::SelectionMask>,
        params: Box<program_anatomy::SelectionCurve>,
    },
    ArapDeform {
        #[serde(default)]
        pins: Option<String>,
        handles: Vec<program_anatomy::SelectionHandle>,
        params: mesh_model::arap_deform::Params,
    },
    SubdivisionDirectionalHandles {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_form_control::Directional<String, f32>>,
    },
    SubdivisionJointFit {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_constrained_form::JointFit<String, f64, f32>>,
    },
    SubdivisionConstrainedFair {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_constrained_form::ConstrainedFair<String, f64, f32>>,
    },
    SubdivisionSurfaceFit {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_constrained_form::SurfaceFit>,
    },
    SubdivisionCurveBrush {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_constrained_form::CurveBrush<String, f64, f32>>,
    },
    SubdivisionContourSpacing {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_constrained_form::ContourSpacing<String, f64, f32>>,
    },
    SubdivisionFrameFit {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_form_control::FrameFit<String, f64, f32>>,
    },
    SubdivisionViewContourFit {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_form_control::ViewContourFit<String, f64, f32>>,
    },
    SubdivisionSurfaceHandles {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_surface_control::Handles<String, f32>>,
    },
    SubdivisionContourFit {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_surface_control::Contour<String, f32>>,
    },
    SubdivisionPatchFit {
        #[serde(default)]
        pins: Option<String>,
        params: Box<program_surface_control::Patch<String, f32>>,
    },
    SubdivisionPatchFair {
        #[serde(default)]
        pins: Option<String>,
        params: mesh_model::subdivision_patch_fair::Params,
    },
    SubdivisionCreaseFair {
        #[serde(default)]
        pins: Option<String>,
        params: mesh_model::subdivision_crease_fair::Params,
    },
    SolvedQuadJunction {
        params: Box<mesh_model::solved_quad_junction::Params>,
    },
    QuadJunction {
        params: Box<mesh_model::quad_junction::QuadJunctionPatch>,
    },
    RetopoStrip {
        params: mesh_model::character_retopology::StripParameters,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    RetopoBridge {
        second: String,
        params: Box<mesh_model::character_retopology::BridgeParameters>,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    RetopoPatch {
        params: Box<mesh_model::NonplanarQuadFillParameters>,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    RemeshTriangles {
        #[serde(default)]
        pins: Option<String>,
        params: mesh_model::character_remesh::RemeshParams,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    CharacterShape {
        #[serde(default)]
        seeds: Option<String>,
        #[serde(default)]
        pins: Option<String>,
        #[serde(default)]
        masks: Vec<program_character::SelectionMask>,
        params: Box<mesh_model::character_shape::CharacterShapeParams>,
    },
    QuadPoleRoute {
        params: mesh_model::quad_pole_route::Params,
    },
    QuadPoleRelocate {
        rotation: u32,
        max_distance: f32,
    },
    QuadRotateEdge {
        rotation: u32,
    },
    RetopoExtrudeQuad {
        points: [[f32; 3]; 2],
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    RetopoRelax {
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
        factor: f32,
        iterations: u32,
    },
    TaperedProfileBevel {
        reference_face: String,
        widths: Vec<program_shoulders::SelectionBevelWidth>,
        profile: Vec<[f32; 2]>,
    },
    QuadTransitionBridge {
        second: String,
        first_anchor: [f32; 3],
        second_anchor: [f32; 3],
        anchor_tolerance: f32,
    },
    QuadResampleBoundary {
        seed: String,
        pins: String,
        count: u32,
    },
    OffsetSurfaceEdgeLoop {
        side_faces: String,
        distance: f32,
        miter_limit: f32,
    },
    VariableProfileBevel {
        reference_face: String,
        widths: Vec<program_shoulders::SelectionBevelWidth>,
        profile: Vec<[f32; 2]>,
    },
    DirectionalQuadShell {
        params: mesh_model::directional_quad_shell::DirectionalQuadShellParams,
    },
    QuadShell {
        thickness: f32,
        placement: mesh_model::variable_shell::ShellPlacement,
        weights: Vec<program_variable_shell::SelectionThicknessWeight>,
    },
    SurfaceMatchedBridge {
        second: String,
        params: mesh_model::SurfaceMatchedBridgeParameters,
    },
    SurfaceMatchedFill {
        params: mesh_model::SurfaceMatchedFillParameters,
    },
    BranchSurface {
        second: String,
        third: String,
        params: mesh_model::branch_surface::BranchSurfaceParams,
    },
    AttachedChainLoft {
        second: String,
        params: mesh_model::AttachedChainLoftParams,
    },
    AttachedLoft {
        second: String,
        params: mesh_model::AttachedLoftParameters,
    },
    NonplanarQuadFill {
        params: mesh_model::NonplanarQuadFillParameters,
    },
    VariableShell {
        thickness: f32,
        placement: mesh_model::variable_shell::ShellPlacement,
        weights: Vec<program_variable_shell::SelectionThicknessWeight>,
    },
    AngledProfileBevel {
        reference_face: String,
        width: f32,
        profile: Vec<[f32; 2]>,
    },
    CustomProfileBevel {
        reference_face: String,
        width: f32,
        profile: Vec<[f32; 2]>,
    },
    GuidedQuadFill {
        corners: [[f32; 3]; 4],
        anchor_tolerance: f32,
        bulge: [f32; 3],
        tangents: [[f32; 3]; 4],
        material: u32,
    },
    ExtrudeAlongCurve {
        params: mesh_model::attached_curve_extrude::Params,
    },
    OffsetEdgeChain {
        distance: f32,
        miter_limit: f32,
        endpoints: mesh_model::open_edge_offset::EndpointTreatment,
    },
    OffsetInternalEdgeLoop {
        side_faces: String,
        distance: f32,
        miter_limit: f32,
    },
    ResampleBoundary {
        seed: String,
        pins: String,
        count: u32,
    },
    CurvedBridge {
        second: String,
        first_anchor: [f32; 3],
        second_anchor: [f32; 3],
        anchor_tolerance: f32,
        controls: [[f32; 3]; 2],
        segments: u32,
        bulge_scale: f32,
        twist_radians: f32,
    },
    SurfaceWireframe {
        width: f32,
        thickness: f32,
    },

    OffsetEdgeLoop {
        distance: f32,
        miter_limit: f32,
    },
    Wireframe {
        width: f32,
        thickness: f32,
    },
    RoundedBevelVertices {
        width: f32,
        segments: u32,
    },
    Spherize {
        center: [f32; 3],
        radii: [f32; 3],
        strength: f32,
    },

    ShrinkFatten {
        distance: f32,
        normal_mode: mesh_model::shrink_fatten::NormalMode,
    },
    CircularizeLoop {
        center: [f32; 3],
        normal: [f32; 3],
        axis: [f32; 3],
        radii: [f32; 2],
        strength: f32,
    },
    FitPatchBoundary {
        points: Vec<[f32; 3]>,
        landmarks: Vec<mesh_model::loop_shaping::CurveLandmark>,
        pins: Option<String>,
        strength: f32,
        params: mesh_model::arap_deform::Params,
    },
    FitLoopCurve {
        points: Vec<[f32; 3]>,
        landmarks: Vec<mesh_model::loop_shaping::CurveLandmark>,
        strength: f32,
    },
    FitEdgeChain {
        points: Vec<[f32; 3]>,
        landmarks: Vec<mesh_model::loop_shaping::CurveLandmark>,
        strength: f32,
        #[serde(default)]
        deformation: Option<ChainDeformationSelection>,
    },
    SpaceLoop {
        pins: Option<String>,
        strength: f32,
    },
    SpinExtrude {
        center: [f32; 3],
        axis: [f32; 3],
        angle_degrees: f32,
        axial_distance: f32,
        segments: u32,
    },
    TriangulateFaces {},
    TrianglesToQuads {},
    VertexSlide {
        direction: [f32; 3],
        min_dot: f32,
        factor: f32,
    },
    RipEdges {
        side_faces: String,
        offset: [f32; 3],
    },
    RipVertices {
        side_faces: String,
        offset: [f32; 3],
    },
    DissolveVertices {},
    DissolveEdgesRegion {},
    DissolveFaces {},
    KnifeSurfacePath {
        points: Vec<[f32; 3]>,
    },
    CutSurfaceLoop {
        points: Vec<[f32; 3]>,
    },
    KnifePath {
        points: Vec<[f32; 3]>,
    },
    KnifeVertexPath {
        points: Vec<[f32; 3]>,
    },
    ConnectVertexPath {
        vertices: Vec<String>,
    },
    SubdivideFaces {
        segments: u32,
    },
    SubdivideSurfaceFaces {
        segments: u32,
    },
    InsetFacesIndividual {
        distance: f32,
    },
    ExtrudeFacesIndividual {
        distance: f32,
        scale: f32,
    },
    SplitSurfaceEdges {
        fractions: Vec<f32>,
    },
    SplitEdges {
        fractions: Vec<f32>,
    },
    MergeVertices {
        target: mesh_edit::MergeTarget,
    },
    CollapseEdgeTo {
        target: mesh_edit::MergeTarget,
        max_displacement: f32,
    },
    RotateTriangleEdge {
        max_deviation: f32,
        max_normal_angle_degrees: f32,
    },
    BevelVertices {
        width: f32,
        segments: u32,
    },
    ExtrudeEdges {
        offset: [f32; 3],
        segments: u32,
    },
    ExtrudeNormalRegion {
        params: mesh_model::extrude_normal_region::Params,
    },
    ExtrudeCurvedRegion {
        params: mesh_model::curved_region_extrude::Params,
    },
    ExtrudePerforatedRegion {
        holes: Vec<program_perforated_region_extrude::SelectionHole>,
        params: Box<mesh_model::curved_region_extrude::Params>,
    },
    ExtrudeRegionTransform {
        params: mesh_model::region_extrude_transform::Params,
    },
    Game {
        edit: mesh_model::game::Edit,
    },
    FaceFeature {
        feature: mesh_model::mechanical::MechanicalFeature,
        anchor: [f32; 3],
        tangent: [f32; 3],
        offset: [f32; 3],
        material: u32,
    },
    PrismaticFillet {
        width: f32,
        segments: u32,
    },
    FilletEdges {
        radius: f32,
        segments: u32,
    },
    InsetRegion {
        distance: f32,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::RegionAttributePolicy::is_legacy"
        )]
        attribute_policy: mesh_model::RegionAttributePolicy,
    },
    ExtrudeRegion {
        distance: f32,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::RegionAttributePolicy::is_legacy"
        )]
        attribute_policy: mesh_model::RegionAttributePolicy,
    },
    FilletNetwork {
        radius: f32,
        segments: u32,
    },
    ProfileOffsetMiter {
        distance: f32,
    },
    ProfileOffsetJoined {
        params: mesh_model::planar_offset::ProfileOffsetJoinedParams,
    },
    ProfileOffsetBand {
        params: mesh_model::planar_offset::ProfileOffsetBandParams,
    },
    ProfileOffset {
        distance: f32,
    },
    ProfileExtrudeDraft {
        params: mesh_model::profile_solid::ProfileExtrudeDraftParams,
    },
    ProfileExtrudeStepped {
        params: mesh_model::profile_solid::ProfileExtrudeSteppedParams,
    },
    ProfileHollow {
        params: mesh_model::profile_solid::ProfileHollowParams,
    },
    HollowExtrude {
        height: f32,
        wall: f32,
        floor: f32,
    },
    ClosedSweep {
        path: Vec<[f32; 3]>,
        initial_up: [f32; 3],
        twist_degrees: f32,
    },
    ChamferNetwork {
        width: f32,
    },
    Deform {
        deformation: mesh_model::deform::Deformation,
    },
    Mirror {
        origin: [f32; 3],
        normal: [f32; 3],
        keep_original: bool,
    },
    PlaneTrim {
        params: Box<mesh_model::plane_trim::Params>,
    },
    PartingCut {
        params: Box<mesh_model::parting_cut::Params>,
    },
    ExtrudeSection {
        params: Box<mesh_model::section_extrude::Params>,
    },
    StitchBoundaryLoops {
        moving: String,
        params: Box<program_stitch_boundary_loops::SelectionParams>,
    },
    CapBoundaryRegion {
        holes: Vec<program_cap_boundary_region::SelectionHole>,
        params: Box<mesh_model::cap_boundary_region::Params>,
    },
    MirrorWeld {
        seam: String,
        params: Box<mesh_model::mirror_weld::Params>,
    },
    CopyFaceRegion {
        offset: [f32; 3],
    },
    LinearArray {
        offset: [f32; 3],
        count: u32,
    },
    RadialArray {
        axis_origin: [f32; 3],
        axis_direction: [f32; 3],
        step_degrees: f32,
        count: u32,
    },
    ClosedPathFeature {
        params: mesh_model::closed_path_feature::Params,
    },
    EdgeFlange {
        edge_selection: String,
        params: mesh_model::edge_flange::Params,
    },
    FeaturePattern {
        params: mesh_model::feature_pattern::Params,
    },
    RaisedProfile {
        params: mesh_model::raised_profile::Params,
    },
    PocketFinish {
        params: mesh_model::pocket_finish::Params,
    },
    PathFeature {
        params: mesh_model::path_feature::Params,
    },
    ProfilePocket {
        params: mesh_model::profile_pocket::Params,
    },
    IntegratedPanelSeat {
        params: mesh_model::integrated_panel::Params,
    },
    PanelSeat {
        params: mesh_model::panel_seat::Params,
    },
    FittedPanel {
        target_selection: String,
        params: mesh_model::fitted_panel::Params,
    },
    ShellFinish {
        params: mesh_model::shell_finish::ShellParams,
    },
    ShellHoledSheet {
        params: mesh_model::shell_finish::ShellParams,
    },
    SurfaceAttach {
        target_selection: String,
        params: mesh_model::surface_attach::SurfaceAttachParams,
    },
    PathDeform {
        params: mesh_model::path_deform::PathDeformParams,
    },
    CurveRepeat {
        params: mesh_model::curve_repeat::CurveRepeatParams,
    },
    Subdivide {},
    SubdivideSemiSharp {
        decay: f32,
    },
    OpeningRim {
        hole: String,
        width: f32,
        segments: u32,
        profile: mesh_model::opening_rim::Profile,
    },
    ShapedOpeningRim {
        hole: String,
        width: f32,
        segments: u32,
        profile: mesh_model::opening_rim::Profile,
        corners: mesh_model::opening_rim::Corners,
    },
    EditedOpeningRim {
        hole: String,
        width: f32,
        segments: u32,
        profile: mesh_model::opening_rim::Profile,
        corners: mesh_model::opening_rim::Corners,
    },
    PrismaticBevel {
        width: f32,
        segments: u32,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::BevelAttributePolicy::is_legacy"
        )]
        attribute_policy: mesh_model::BevelAttributePolicy,
    },
    ConnectedBevel {
        width: f32,
    },
    RoundedBevel {
        width: f32,
        segments: u32,
    },
    LocalBevel {
        width: f32,
        segments: u32,
    },
    SurfaceRegion {
        inset: f32,
        depth: f32,
    },
    SurfaceCut {
        path: Vec<[f32; 3]>,
        direction: [f32; 3],
        max_distance: f32,
    },
    ConformSurface {
        target_selection: String,
        projection: mesh_model::conform::Projection,
        max_distance: f32,
        offset: f32,
        miss: mesh_model::conform::MissPolicy,
        normal_policy: mesh_model::conform::NormalPolicy,
        ambiguity: mesh_model::conform::AmbiguityPolicy,
    },
    Conform {
        target_selection: String,
        projection: mesh_model::conform::Projection,
        max_distance: f32,
        offset: f32,
        miss: mesh_model::conform::MissPolicy,
    },
    LoopCut {
        factor: f32,
    },
    EdgeSlide {
        direction: [f32; 3],
        min_dot: f32,
        factor: f32,
    },
    CurvedLoopCutReprofile {
        factor: f32,
    },
    CurvedEdgeSlide {
        direction: [f32; 3],
        min_dot: f32,
        factor: f32,
    },
    DissolveEdges {},
    BevelProfile {
        width: f32,
        segments: u32,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::BevelAttributePolicy::is_legacy"
        )]
        attribute_policy: mesh_model::BevelAttributePolicy,
    },
    SetQuadDiagonal {
        diagonal: Option<QuadDiagonal>,
    },
    SetFaceShading {
        shading: FaceShading,
    },
    Sweep {
        path: Vec<[f32; 3]>,
        initial_up: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_tangent: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_tangent: Option<[f32; 3]>,
        twist_degrees: f32,
    },
    Revolve {
        axis_origin: [f32; 3],
        axis_direction: [f32; 3],
        angle_degrees: f32,
        segments: u32,
    },
    ExtrudeProfile {
        height: f32,
    },
    BevelEdges {
        width: f32,
    },
    Bevel {
        width: f32,
    },
    SetMaterial {
        material: u32,
    },
    SetEdgeAttributes {
        seam: bool,
        crease: f32,
    },
    SetCornerUvs {
        uvs: Vec<[f32; 2]>,
    },
    Extrude {
        offset: [f32; 3],
    },
    Inset {
        distance: f32,
    },
    DeleteFaces {},
    PreciseSolidUnion {
        tool: program::Target,
        tool_placement: mesh_model::precise::placement::Params,
    },
    PrecisePlaneTrim {
        params: mesh_model::precise::cutting::TrimParams,
    },
    PrecisePlaneBisect {
        params: mesh_model::precise::cutting::BisectParams,
    },
    PreciseProfileCut {
        params: mesh_model::precise::cutting::ProfileCutParams,
    },
    PreciseOpenBoundary {
        params: mesh_model::precise::connections::OpenParams,
    },
    PreciseCapBoundary {
        params: mesh_model::precise::connections::CapParams,
    },
    PreciseResampleBoundary {
        params: mesh_model::precise::connections::ResampleParams,
    },
    PreciseBridgeLoops {
        second: program::Target,
        params: mesh_model::precise::connections::BridgeParams,
    },
    PreciseStitchLoops {
        second: program::Target,
        params: mesh_model::precise::connections::StitchParams,
    },
    PrecisePlace {
        params: mesh_model::precise::placement::Params,
    },
    PreciseQuadShell {
        params: mesh_model::precise::PreciseQuadShellParams,
    },
    PreciseRimFillet {
        params: mesh_model::precise::rounded_detail::RimFilletParams,
    },
    PreciseRoundedSolidDetail {
        profile: mesh_model::precise::rounded_detail::Profile,
        params: mesh_model::precise::rounded_detail::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<program::Target>,
    },
    PreciseRimChamfer {
        params: mesh_model::precise::solid_detail::RimChamferParams,
    },
    PreciseSolidDetail {
        profile: mesh_model::precise::solid_detail::Profile,
        params: mesh_model::precise::solid_detail::Params,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<program::Target>,
    },
    Transform {
        matrix: [[f32; 3]; 3],
        offset: [f32; 3],
    },
    EdgeFlip {},
    EdgeCollapse {},
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RevisionRef {
    pub document_id: String,
    pub revision: u64,
    pub entity: EntityRef,
}
impl From<Operation> for Command {
    fn from(operation: Operation) -> Self {
        Self::Operation {
            operation,
            output_prefix: None,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Content {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub components: BTreeMap<String, components::ComponentSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<program::ProgramState>,
    pub mesh: PolyMesh,
    pub selections: BTreeMap<String, Selection>,
    pub outputs: BTreeMap<String, Selection>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Provenance {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_step: Option<String>,
    pub operation_index: usize,
    pub operation_version: u32,
    pub backend: String,
    pub created: Vec<EntityRef>,
    pub removed: Vec<EntityRef>,
    pub output_roles: BTreeMap<String, Selection>,
    pub face_ancestry: BTreeMap<FaceId, Vec<FaceId>>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CommitReceipt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goals: Option<guards::GuardReport>,
    pub request_id: String,
    pub revision: u64,
    pub backend: String,
    pub replayed: bool,
    pub outputs: BTreeMap<String, Selection>,
    pub provenance: Vec<Provenance>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Entry {
    before: Content,
    after: Content,
    commands: Vec<Command>,
    receipt: CommitReceipt,
    operation_version: u32,
}
// Asset transactions fork a local document before editing it. Previously
// committed history can be shared across those forks, including when an undo
// followed by a new edit truncates one fork's visible history.
#[derive(Clone, Serialize, Deserialize)]
#[serde(transparent)]
struct HistoryEntry(std::sync::Arc<Entry>);

impl std::ops::Deref for HistoryEntry {
    type Target = Entry;

    fn deref(&self) -> &Entry {
        &self.0
    }
}

#[cfg(test)]
impl std::ops::DerefMut for HistoryEntry {
    fn deref_mut(&mut self) -> &mut Entry {
        std::sync::Arc::make_mut(&mut self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Request {
    commands: Vec<Command>,
    receipt: CommitReceipt,
}
#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    document_id: String,
    schema: u32,
    capabilities: Vec<String>,
    revision: u64,
    next_id: u64,
    content: Content,
    #[schemars(with = "Vec<Entry>")]
    history: Vec<HistoryEntry>,
    cursor: usize,
    requests: BTreeMap<String, Request>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    retired_requests: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    history_base_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dimension_target: Option<DimensionTarget>,
}
/// Bounded delivery expectations, stamped independently of editable content/history.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DimensionTarget {
    pub revision: u64,
    /// Independent drawing data. See DIMENSION_TARGET_KINDS for supported kinds.
    /// The SDK validates the full geometry policy.
    pub target: serde_json::Map<String, serde_json::Value>,
}
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct FileEnvelope {
    schema: u32,
    checksum: String,
    payload: Checkpoint,
}
fn checksum(state: &Checkpoint) -> Result<String> {
    let bytes = serde_json::to_vec(state)?;
    let value = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    Ok(format!("fnv1a64:{value:016x}"))
}
pub struct Document {
    identity: u64,
    state: Checkpoint,
    // Derived from published geometry only. Clones of persisted state and
    // private local-part forks never carry this potentially large index.
    query_index: std::sync::OnceLock<Box<mesh_model::spatial::SpatialIndex>>,
}
/// Unforgeable private candidate, tied to one live document identity and revision.
/// Moving or cloning a mesh out of preview does not authorize publication.
pub struct PreparedTransaction {
    goals: Option<guards::GuardReport>,
    owner: u64,
    base_revision: u64,
    request_id: String,
    commands: Vec<Command>,
    candidate: Content,
    backend: String,
    provenance: Vec<Provenance>,
    replay: Option<CommitReceipt>,
}
impl PreparedTransaction {
    pub fn replayed(&self) -> bool {
        self.replay.is_some()
    }
    pub fn goals(&self) -> Option<&guards::GuardReport> {
        self.goals.as_ref()
    }
    pub fn preview(&self) -> &Content {
        &self.candidate
    }
    pub fn base_revision(&self) -> u64 {
        self.base_revision
    }
    pub fn provenance(&self) -> &[Provenance] {
        &self.provenance
    }
}
fn new_document_id() -> Result<String> {
    let mut entropy = [0u8; 16];
    getrandom::fill(&mut entropy).map_err(|e| {
        DocumentError::Invalid(format!("OS document identity entropy unavailable: {e}"))
    })?;
    Ok(entropy.iter().map(|v| format!("{v:02x}")).collect())
}
fn model<T>(r: std::result::Result<T, mesh_model::ModelError>) -> Result<T> {
    r.map_err(DocumentError::Model)
}
fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}
fn refs(mesh: &PolyMesh) -> BTreeSet<EntityRef> {
    mesh.vertices
        .keys()
        .copied()
        .map(EntityRef::Vertex)
        .chain(mesh.edges.keys().copied().map(EntityRef::Edge))
        .chain(mesh.faces.keys().copied().map(EntityRef::Face))
        .collect()
}
fn mesh_has_entity(mesh: &PolyMesh, entity: EntityRef) -> bool {
    match entity {
        EntityRef::Vertex(id) => mesh.vertices.contains_key(&id),
        EntityRef::Edge(id) => mesh.edges.contains_key(&id),
        EntityRef::Face(id) => mesh.faces.contains_key(&id),
    }
}
fn check_selection(mesh: &PolyMesh, s: &Selection) -> Result<()> {
    // Program outputs normally arrive in ascending order. Unordered selections
    // are also valid; check their uniqueness without changing the authored order.
    let unique = s.entities.is_sorted_by(|a, b| a < b)
        || s.entities.iter().collect::<BTreeSet<_>>().len() == s.entities.len();
    if !unique
        || !s
            .entities
            .iter()
            .all(|&entity| mesh_has_entity(mesh, entity))
    {
        return Err(DocumentError::Invalid(
            "selection contains duplicate, missing, or wrong-kind IDs".into(),
        ));
    }
    Ok(())
}
fn check_content(c: &Content) -> Result<()> {
    if let Some(p) = &c.program {
        p.definition.validate()?;
        model(mesh_model::validate(&p.base))?;
        if p.base.next_id > c.mesh.next_id {
            return Err(DocumentError::Invalid(
                "program base allocator exceeds evaluated content".into(),
            ));
        }
    }
    model(mesh_model::validate(&c.mesh))?;
    for (name, s) in c.selections.iter().chain(c.outputs.iter()) {
        if !valid_name(name) {
            return Err(DocumentError::Invalid(
                "invalid selection/output name".into(),
            ));
        }
        check_selection(&c.mesh, s)?;
    }
    components::check(c)?;
    Ok(())
}
fn prune(c: &mut Content) {
    for s in c.selections.values_mut().chain(c.outputs.values_mut()) {
        s.entities.retain(|&r| mesh_has_entity(&c.mesh, r));
    }
}
impl Document {
    pub fn new(mesh: PolyMesh) -> Result<Self> {
        model(mesh_model::validate(&mesh))?;
        let next_id = mesh.next_id;
        Ok(Self {
            identity: NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed),
            query_index: Default::default(),
            state: Checkpoint {
                document_id: new_document_id()?,
                schema: SCHEMA,
                capabilities: capabilities(),
                revision: 0,
                next_id,
                content: Content {
                    components: BTreeMap::new(),
                    program: None,
                    mesh,
                    selections: BTreeMap::new(),
                    outputs: BTreeMap::new(),
                },
                history: vec![],
                cursor: 0,
                requests: BTreeMap::new(),
                retired_requests: BTreeSet::new(),
                history_base_revision: None,
                dimension_target: None,
            },
        })
    }
    pub fn capabilities(&self) -> Vec<String> {
        self.state.capabilities.clone()
    }
    pub fn revision(&self) -> u64 {
        self.state.revision
    }
    /// Read-only delivery metadata. A stamp older than revision() is stale data.
    pub fn dimension_target(&self) -> Option<&DimensionTarget> {
        self.state.dimension_target.as_ref()
    }
    pub fn next_id(&self) -> u64 {
        self.state.next_id
    }
    pub fn content(&self) -> &Content {
        &self.state.content
    }
    pub fn mesh(&self) -> &PolyMesh {
        &self.state.content.mesh
    }
    /// Spatial queries share the index of this live document's published mesh.
    pub fn spatial_index(
        &self,
    ) -> std::result::Result<&mesh_model::spatial::SpatialIndex, mesh_model::ModelError> {
        if let Some(index) = self.query_index.get() {
            return Ok(index);
        }
        let index = mesh_model::spatial::SpatialIndex::new(self.mesh())?;
        Ok(self.query_index.get_or_init(|| Box::new(index)))
    }
    pub fn selection(&self, name: &str) -> Option<&Selection> {
        self.state.content.selections.get(name)
    }
    pub fn output(&self, name: &str) -> Option<&Selection> {
        self.state.content.outputs.get(name)
    }
    pub fn can_undo(&self) -> bool {
        self.state.cursor > 0
    }
    pub fn can_redo(&self) -> bool {
        self.state.cursor < self.state.history.len()
    }
    pub fn prepare(
        &mut self,
        request_id: impl Into<String>,
        operations: Vec<Operation>,
        executor: &mut impl Executor,
    ) -> Result<PreparedTransaction> {
        self.prepare_commands(
            request_id,
            operations.into_iter().map(Command::from).collect(),
            executor,
        )
    }
    pub fn prepare_commands(
        &mut self,
        request_id: impl Into<String>,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Result<PreparedTransaction> {
        let request_id = request_id.into();
        mesh_model::spatial::with_intersection_audit_reuse(|| {
            self.prepare_commands_scoped(request_id, commands, executor)
        })
    }

    fn prepare_commands_scoped(
        &mut self,
        request_id: String,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Result<PreparedTransaction> {
        if !valid_name(&request_id) || commands.is_empty() {
            return Err(DocumentError::Invalid(
                "request ID and nonempty commands required".into(),
            ));
        }
        let backend = executor.backend_name().to_owned();
        if !valid_name(&backend) {
            return Err(DocumentError::Invalid(
                "executor must identify actual backend".into(),
            ));
        }
        if let Some(receipt) = self.lookup_receipt(&request_id, &commands)? {
            return Ok(PreparedTransaction {
                goals: receipt.goals.clone(),
                owner: self.identity,
                base_revision: self.state.revision,
                request_id,
                commands,
                candidate: self.state.content.clone(),
                backend,
                provenance: vec![],
                replay: Some(receipt),
            });
        }
        let mut candidate = self.state.content.clone();
        let mut provenance = vec![];
        let goals = commands
            .iter()
            .filter_map(|c| match c {
                Command::CheckGoals { goals } => Some(goals.as_slice()),
                _ => None,
            })
            .flatten()
            .cloned()
            .collect::<Vec<_>>();
        if goals.len() > 128 {
            return Err(DocumentError::Invalid(
                "at most 128 transaction goals".into(),
            ));
        }
        guards::validate(&goals)?;
        let mut sampled_surface_work = 0usize;
        for (operation_index, command) in commands.iter().enumerate() {
            if matches!(command, Command::CheckGoals { .. }) {
                continue;
            }
            sampled_surface_work = sampled_surface_work
                .saturating_add(program_sampled_surface::command_work(command, &candidate)?);
            if sampled_surface_work > mesh_model::sampled_surface::MAX_EVALUATIONS {
                return Err(program::failure(
                    None,
                    "transaction sampled surfaces exceed 2000000 node evaluations",
                ));
            }
            self.execute_command(
                &mut candidate,
                command,
                operation_index,
                &backend,
                executor,
                &mut provenance,
            )?;
        }
        check_content(&candidate)?;
        let goals = if goals.is_empty() {
            None
        } else {
            let report = guards::evaluate(&self.state.content, &candidate, &goals)?;
            if !report.passed {
                return Err(DocumentError::Goals(Box::new(report)));
            }
            Some(report)
        };
        Ok(PreparedTransaction {
            goals,
            owner: self.identity,
            base_revision: self.state.revision,
            request_id,
            commands,
            candidate,
            backend,
            provenance,
            replay: None,
        })
    }
    fn execute_command(
        &mut self,
        candidate: &mut Content,
        command: &Command,
        operation_index: usize,
        backend: &str,
        executor: &mut impl Executor,
        provenance: &mut Vec<Provenance>,
    ) -> Result<()> {
        match command {
            Command::DefineProgram {
                program: definition,
            } => {
                if candidate.program.is_some() {
                    return Err(program::failure(
                        None,
                        "program already active; replace its definition or bake first",
                    ));
                }
                let state = program::ProgramState {
                    definition: definition.clone(),
                    base: candidate.mesh.clone(),
                };
                return self.regenerate(
                    candidate,
                    state,
                    operation_index,
                    backend,
                    executor,
                    provenance,
                );
            }
            Command::SetParameters { values } => {
                let mut state = candidate
                    .program
                    .clone()
                    .ok_or_else(|| program::failure(None, "no active program"))?;
                state.definition.set_parameters(values)?;
                return self.regenerate(
                    candidate,
                    state,
                    operation_index,
                    backend,
                    executor,
                    provenance,
                );
            }
            Command::ReplaceProgram {
                program: definition,
            } => {
                let mut state = candidate
                    .program
                    .clone()
                    .ok_or_else(|| program::failure(None, "no active program"))?;
                state.definition = definition.clone();
                return self.regenerate(
                    candidate,
                    state,
                    operation_index,
                    backend,
                    executor,
                    provenance,
                );
            }
            Command::BakeProgram {} => {
                if candidate.program.take().is_none() {
                    return Err(program::failure(None, "no active program"));
                }
                return Ok(());
            }
            _ if candidate.program.is_some() => {
                return Err(program::failure(
                    None,
                    "direct edit blocked: revise the program or explicitly bake it first",
                ));
            }
            _ => {}
        }
        let target_command;
        let command = match command {
            Command::SelectTarget { name, target } => {
                target_command = Command::SetSelection {
                    name: name.clone(),
                    selection: target.resolve(candidate, "select_target")?,
                };
                &target_command
            }
            Command::ApplyToTarget {
                target,
                operation,
                output_prefix,
            } => {
                target_command = Command::Operation {
                    operation: resolve_target_operation(candidate, target, operation)?,
                    output_prefix: output_prefix.clone(),
                };
                &target_command
            }
            _ => command,
        };
        let resolved;
        let command = if let Command::ApplyToSelection {
            name,
            operation,
            output_prefix,
        } = command
        {
            resolved = Command::Operation {
                operation: resolve_operation(candidate, name, operation)?,
                output_prefix: output_prefix.clone(),
            };
            &resolved
        } else {
            command
        };
        match command {
            Command::DefineComponent { name, selection } => {
                if !valid_name(name)
                    || candidate.components.contains_key(name)
                    || candidate.selections.contains_key(name)
                    || candidate.outputs.contains_key(name)
                {
                    return Err(DocumentError::Invalid(
                        "invalid or already used component selection name".into(),
                    ));
                }
                selection.resolve(candidate, name)?;
                candidate.components.insert(name.clone(), selection.clone());
            }
            Command::RemoveComponent { name } => {
                if candidate.components.remove(name).is_none() {
                    return Err(DocumentError::Invalid("unknown component selection".into()));
                }
            }
            Command::Operation {
                operation,
                output_prefix,
            } => {
                if output_prefix.as_ref().is_some_and(|s| !valid_name(s)) {
                    return Err(DocumentError::Invalid("invalid output prefix".into()));
                }
                candidate.mesh.next_id = self.state.next_id;
                let plan = match mesh_model::plan(&candidate.mesh, operation) {
                    Ok(plan) => plan,
                    Err(source) => {
                        // Intersection reports expose provisional IDs. Reserve their
                        // entire allocation range so a retry cannot alias those IDs.
                        if let mesh_model::ModelError::Intersection {
                            candidate_next_id, ..
                        } = &source
                        {
                            self.state.next_id = self.state.next_id.max(*candidate_next_id);
                        }
                        return Err(DocumentError::Operation {
                            index: operation_index,
                            operation: Box::new(operation.clone()),
                            source,
                        });
                    }
                };
                // Planned IDs are reserved even if execution/validation later rejects. No
                // published state changes, and a stale/abandoned preview cannot reuse IDs.
                self.state.next_id = self.state.next_id.max(plan.topology.next_id);
                let output = match executor.execute_detailed(&plan) {
                    Ok(output) => output,
                    Err(ExecutionFailure::Backend(reason)) => {
                        return Err(DocumentError::Execution {
                            backend: backend.to_owned(),
                            reason,
                        });
                    }
                    Err(ExecutionFailure::Model(source)) => {
                        return Err(DocumentError::Operation {
                            index: operation_index,
                            operation: Box::new(operation.clone()),
                            source,
                        });
                    }
                };
                mesh_model::validate(&output).map_err(|source| DocumentError::Operation {
                    index: operation_index,
                    operation: Box::new(operation.clone()),
                    source,
                })?;
                if output.game_attributes != plan.topology.game_attributes
                    || output.faces != plan.topology.faces
                    || output.edges != plan.topology.edges
                    || output.next_id != plan.topology.next_id
                    || output.vertices.keys().ne(plan.topology.vertices.keys())
                {
                    return Err(DocumentError::Invalid(
                        "executor returned topology/IDs outside the prepared plan".into(),
                    ));
                }
                let old = refs(&candidate.mesh);
                let new = refs(&output);
                let mut roles = BTreeMap::new();
                if let Operation::PartingCut { faces, params } = operation {
                    parting_cut_ancestry::remap(candidate, &output, &plan, faces, params)?;
                } else if let Operation::PlaneTrim { faces, params } = operation {
                    plane_trim_ancestry::remap(candidate, &output, &plan, faces, params)?;
                } else if matches!(
                    operation,
                    Operation::BooleanSolid { .. }
                        | Operation::AttributedBooleanSolid { .. }
                        | Operation::MechanicalFeature { .. }
                        | Operation::FaceFeature { .. }
                        | Operation::PlaneCut { .. }
                        | Operation::InsetRegion { .. }
                ) {
                    let edges = candidate
                        .outputs
                        .values()
                        .chain(candidate.selections.values())
                        .flat_map(|s| s.entities.iter())
                        .filter_map(|r| {
                            if let EntityRef::Edge(id) = r {
                                Some(*id)
                            } else {
                                None
                            }
                        })
                        .collect();
                    let edge_map = model(mesh_model::boolean::edge_descendants(
                        &candidate.mesh,
                        &output,
                        &edges,
                    ))?;
                    let mut face_map = BTreeMap::<FaceId, Vec<FaceId>>::new();
                    for (child, parents) in &plan.provenance {
                        for parent in parents {
                            face_map.entry(*parent).or_default().push(*child);
                        }
                    }
                    for selection in candidate
                        .outputs
                        .values_mut()
                        .chain(candidate.selections.values_mut())
                    {
                        selection.entities = selection
                            .entities
                            .iter()
                            .flat_map(|r| match r {
                                EntityRef::Face(id) => face_map
                                    .get(id)
                                    .into_iter()
                                    .flatten()
                                    .copied()
                                    .map(EntityRef::Face)
                                    .collect::<Vec<_>>(),
                                EntityRef::Edge(id) => edge_map
                                    .get(id)
                                    .into_iter()
                                    .flatten()
                                    .copied()
                                    .map(EntityRef::Edge)
                                    .collect(),
                                EntityRef::Vertex(id) => {
                                    if output.vertices.contains_key(id) {
                                        vec![EntityRef::Vertex(*id)]
                                    } else {
                                        vec![]
                                    }
                                }
                            })
                            .collect();
                    }
                }
                candidate.mesh = output;
                prune(candidate);
                for (role, faces) in &plan.output_roles {
                    let role = output_prefix
                        .as_ref()
                        .map_or_else(|| role.clone(), |p| format!("{p}.{role}"));
                    if !valid_name(&role) {
                        return Err(DocumentError::Invalid("invalid output role".into()));
                    }
                    let selection = Selection::faces(faces.iter().copied());
                    check_selection(&candidate.mesh, &selection)?;
                    candidate.outputs.insert(role.clone(), selection.clone());
                    roles.insert(role, selection);
                }
                for (role, ids) in &plan.vertex_roles {
                    let name = output_prefix.as_ref().map_or_else(
                        || format!("vertices.{role}"),
                        |p| format!("{p}.vertices.{role}"),
                    );
                    let selection = Selection {
                        entities: ids.iter().copied().map(EntityRef::Vertex).collect(),
                    };
                    check_selection(&candidate.mesh, &selection)?;
                    candidate.outputs.insert(name.clone(), selection.clone());
                    roles.insert(name, selection);
                }
                for (role, ids) in &plan.edge_roles {
                    let name = output_prefix
                        .as_ref()
                        .map_or_else(|| format!("edges.{role}"), |p| format!("{p}.edges.{role}"));
                    let selection = Selection {
                        entities: ids.iter().copied().map(EntityRef::Edge).collect(),
                    };
                    check_selection(&candidate.mesh, &selection)?;
                    candidate.outputs.insert(name.clone(), selection.clone());
                    roles.insert(name, selection);
                }
                provenance.push(Provenance {
                    program_step: None,
                    operation_index,
                    operation_version: OPERATION_VERSION,
                    backend: backend.to_owned(),
                    created: new.difference(&old).copied().collect(),
                    removed: old.difference(&new).copied().collect(),
                    output_roles: roles,
                    face_ancestry: plan.provenance.clone(),
                });
            }
            Command::PreciseFeatureStack { .. }
            | Command::PreciseProfileSolid { .. }
            | Command::PreciseRevolve { .. }
            | Command::PreciseProfileSweep { .. }
            | Command::PreciseLoft { .. }
            | Command::PreciseOpenSweep { .. } => {
                return Err(DocumentError::Invalid(
                    "precise constructors and feature stacks require a precise document".into(),
                ));
            }
            Command::DefineProgram { .. }
            | Command::SetParameters { .. }
            | Command::ReplaceProgram { .. }
            | Command::BakeProgram {}
            | Command::CheckGoals { .. } => unreachable!("handled before ordinary commands"),
            Command::ApplyToTarget { .. }
            | Command::SelectTarget { .. }
            | Command::ApplyToSelection { .. } => {
                return Err(DocumentError::Invalid("unresolved named operation".into()));
            }
            Command::SelectNormal {
                name,
                normal,
                min_dot,
            } => {
                if !valid_name(name) {
                    return Err(DocumentError::Invalid("invalid selection name".into()));
                }
                let faces = model(mesh_model::select_normal(
                    &candidate.mesh,
                    *normal,
                    *min_dot,
                ))?;
                candidate
                    .selections
                    .insert(name.clone(), Selection::faces(faces));
            }
            Command::SelectQuery { name, query } => {
                if !valid_name(name) {
                    return Err(DocumentError::Invalid("invalid selection name".into()));
                }
                let result = model(mesh_model::queries::evaluate(&candidate.mesh, query))?;
                use mesh_model::queries::SelectionKind;
                let entities = match result.kind {
                    SelectionKind::Faces => result.faces.into_iter().map(EntityRef::Face).collect(),
                    SelectionKind::Edges => result.edges.into_iter().map(EntityRef::Edge).collect(),
                    SelectionKind::Vertices => {
                        result.vertices.into_iter().map(EntityRef::Vertex).collect()
                    }
                };
                let selection = Selection { entities };
                check_selection(&candidate.mesh, &selection)?;
                candidate.selections.insert(name.clone(), selection);
            }
            Command::SetSelection { name, selection } => {
                if !valid_name(name) {
                    return Err(DocumentError::Invalid("invalid selection name".into()));
                }
                check_selection(&candidate.mesh, selection)?;
                candidate.selections.insert(name.clone(), selection.clone());
            }
            Command::SelectOutput { name, role } => {
                if !valid_name(name) {
                    return Err(DocumentError::Invalid("invalid selection name".into()));
                }
                let s = candidate
                    .outputs
                    .get(role)
                    .ok_or_else(|| DocumentError::Invalid("unknown output role".into()))?
                    .clone();
                candidate.selections.insert(name.clone(), s);
            }
        }
        Ok(())
    }
    fn regenerate(
        &mut self,
        candidate: &mut Content,
        state: program::ProgramState,
        operation_index: usize,
        backend: &str,
        executor: &mut impl Executor,
        provenance: &mut Vec<Provenance>,
    ) -> Result<()> {
        state.definition.validate()?;
        let previous = refs(&candidate.mesh);
        let base_refs = refs(&state.base);
        *candidate = Content {
            components: BTreeMap::new(),
            program: None,
            mesh: state.base.clone(),
            selections: BTreeMap::new(),
            outputs: BTreeMap::new(),
        };
        candidate.mesh.next_id = self.state.next_id;
        // Reset retires the previous generated entities; immutable base identities survive.
        provenance.push(Provenance {
            program_step: Some("$base".into()),
            operation_index,
            operation_version: OPERATION_VERSION,
            backend: backend.to_owned(),
            created: base_refs.difference(&previous).copied().collect(),
            removed: previous.difference(&base_refs).copied().collect(),
            output_roles: BTreeMap::new(),
            face_ancestry: BTreeMap::new(),
        });
        let mut bodies = BTreeMap::new();
        for step in &state.definition.steps {
            if program_resources::is_definition(&step.action) {
                continue;
            }
            if let program::Action::Body { steps, outputs } = &step.action {
                let mut body = Document::new(PolyMesh::default())?;
                body.apply_commands(
                    "body",
                    vec![Command::DefineProgram {
                        program: program::Program {
                            version: state.definition.version,
                            parameters: state.definition.parameters.clone(),
                            steps: steps.clone(),
                        },
                    }],
                    executor,
                )
                .map_err(|source| DocumentError::Program {
                    step: Some(step.name.clone()),
                    condition: "body_step_failed".into(),
                    candidates: vec![],
                    candidate_count: 0,
                    source: Some(Box::new(source)),
                })?;
                if body.mesh().vertices.len() > 2048 || body.mesh().faces.len() > 2048 {
                    return Err(program::failure(
                        Some(&step.name),
                        "named body exceeds solid operand capacity2048",
                    ));
                }
                let mut body_content = body.content().clone();
                for (name, target) in outputs {
                    let selection = target.resolve(&body_content, &step.name)?;
                    body_content.outputs.insert(name.clone(), selection);
                }
                bodies.insert(step.name.clone(), body_content);
                continue;
            }
            let start = provenance.len();
            let command = step
                .compile(&state.definition, candidate, &bodies)
                .map_err(|e| program::step_failure(&step.name, e))?;
            self.execute_command(
                candidate,
                &command,
                operation_index,
                backend,
                executor,
                provenance,
            )
            .map_err(|e| program::step_failure(&step.name, e))?;
            for p in &mut provenance[start..] {
                p.program_step = Some(step.name.clone());
            }
        }
        candidate.program = Some(state);
        check_content(candidate)
    }
    pub fn commit(&mut self, prepared: PreparedTransaction) -> Result<CommitReceipt> {
        if prepared.owner != self.identity || prepared.base_revision != self.state.revision {
            return Err(DocumentError::Stale);
        }
        if let Some(mut receipt) = prepared.replay {
            receipt.replayed = true;
            return Ok(receipt);
        }
        if self.state.retired_requests.contains(&prepared.request_id) {
            return Err(DocumentError::RequestRetired);
        }
        if self.state.requests.contains_key(&prepared.request_id) {
            return Err(DocumentError::RequestConflict);
        }
        // Preparation checked this entire owned candidate. The token only exposes
        // shared borrows and is consumed here after verifying its owner and revision.
        let revision = self
            .state
            .revision
            .checked_add(1)
            .ok_or_else(|| DocumentError::Invalid("revision exhausted".into()))?;
        let receipt = CommitReceipt {
            goals: prepared.goals,
            request_id: prepared.request_id.clone(),
            revision,
            backend: prepared.backend,
            replayed: false,
            outputs: prepared.candidate.outputs.clone(),
            provenance: prepared.provenance,
        };
        let entry = Entry {
            before: self.state.content.clone(),
            after: prepared.candidate.clone(),
            commands: prepared.commands.clone(),
            receipt: receipt.clone(),
            operation_version: OPERATION_VERSION,
        };
        self.state.history.truncate(self.state.cursor);
        self.state
            .history
            .push(HistoryEntry(std::sync::Arc::new(entry)));
        self.state.cursor += 1;
        self.query_index.take();
        self.state.content = prepared.candidate;
        self.state.revision = revision;
        self.state.requests.insert(
            prepared.request_id,
            Request {
                commands: prepared.commands,
                receipt: receipt.clone(),
            },
        );
        Ok(receipt)
    }
    pub fn apply(
        &mut self,
        request_id: impl Into<String>,
        operations: Vec<Operation>,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let p = self.prepare(request_id, operations, executor)?;
        self.commit(p)
    }
    pub fn apply_commands(
        &mut self,
        request_id: impl Into<String>,
        commands: Vec<Command>,
        executor: &mut impl Executor,
    ) -> Result<CommitReceipt> {
        let p = self.prepare_commands(request_id, commands, executor)?;
        self.commit(p)
    }
    pub fn undo(&mut self) -> Result<()> {
        if !self.can_undo() {
            return Err(DocumentError::NoHistory);
        }
        let revision = self
            .state
            .revision
            .checked_add(1)
            .ok_or_else(|| DocumentError::Invalid("revision exhausted".into()))?;
        self.state.cursor -= 1;
        self.query_index.take();
        self.state.content = self.state.history[self.state.cursor].before.clone();
        self.state.revision = revision;
        Ok(())
    }
    pub fn redo(&mut self) -> Result<()> {
        if !self.can_redo() {
            return Err(DocumentError::NoHistory);
        }
        let revision = self
            .state
            .revision
            .checked_add(1)
            .ok_or_else(|| DocumentError::Invalid("revision exhausted".into()))?;
        self.query_index.take();
        self.state.content = self.state.history[self.state.cursor].after.clone();
        self.state.cursor += 1;
        self.state.revision = revision;
        Ok(())
    }
    fn check(&self) -> Result<()> {
        if let Some(target) = &self.state.dimension_target {
            native::validate_dimension_target(target, self.state.revision)?;
        }
        if self.state.next_id == 0 || !valid_name(&self.state.document_id) {
            return Err(DocumentError::Invalid("invalid document ID".into()));
        }
        if self.state.schema != SCHEMA || self.state.capabilities != capabilities() {
            return Err(DocumentError::Invalid(
                "unsupported checkpoint schema/capabilities".into(),
            ));
        }
        if self.state.cursor > self.state.history.len() {
            return Err(DocumentError::Invalid(
                "history cursor out of bounds".into(),
            ));
        }
        if self
            .state
            .history_base_revision
            .is_some_and(|r| r > self.state.revision)
            || (self.state.history_base_revision.is_none()
                && !self.state.retired_requests.is_empty())
            || self
                .state
                .retired_requests
                .iter()
                .any(|id| !valid_name(id) || self.state.requests.contains_key(id))
        {
            return Err(DocumentError::Invalid(
                "invalid current-state checkpoint request barriers/history base".into(),
            ));
        }
        check_content(&self.state.content)?;
        let mut previous = None;
        let mut previous_revision = 0;
        for entry in &self.state.history {
            if self
                .state
                .history_base_revision
                .is_some_and(|r| entry.receipt.revision <= r)
                || entry.receipt.revision <= previous_revision
                || entry.operation_version != OPERATION_VERSION
                || entry.commands.is_empty()
                || entry.receipt.replayed
                || entry.receipt.revision > self.state.revision
                || !valid_name(&entry.receipt.backend)
            {
                return Err(DocumentError::Invalid(
                    "invalid history operation metadata".into(),
                ));
            }
            previous_revision = entry.receipt.revision;
            check_content(&entry.before)?;
            check_content(&entry.after)?;
            if previous.is_some_and(|p| p != &entry.before) {
                return Err(DocumentError::Invalid("broken history chain".into()));
            }
            previous = Some(&entry.after);
            let request = self
                .state
                .requests
                .get(&entry.receipt.request_id)
                .ok_or_else(|| DocumentError::Invalid("history request missing".into()))?;
            if request.commands != entry.commands || request.receipt != entry.receipt {
                return Err(DocumentError::Invalid("history request mismatch".into()));
            }
            if entry.receipt.outputs != entry.after.outputs {
                return Err(DocumentError::Invalid(
                    "history output receipt mismatch".into(),
                ));
            }
        }
        if let Some(first) = self.state.history.first() {
            let expected = if self.state.cursor == 0 {
                &first.before
            } else {
                &self.state.history[self.state.cursor - 1].after
            };
            if expected != &self.state.content {
                return Err(DocumentError::Invalid(
                    "current content differs from history cursor".into(),
                ));
            }
        }
        for (id, request) in &self.state.requests {
            if self
                .state
                .history_base_revision
                .is_some_and(|r| request.receipt.revision <= r)
                || !valid_name(id)
                || id != &request.receipt.request_id
                || request.commands.is_empty()
                || request.receipt.revision > self.state.revision
                || request.receipt.replayed
                || !valid_name(&request.receipt.backend)
            {
                return Err(DocumentError::Invalid("invalid request ledger".into()));
            }
            for p in &request.receipt.provenance {
                if p.operation_version != OPERATION_VERSION
                    || p.operation_index >= request.commands.len()
                    || p.backend != request.receipt.backend
                {
                    return Err(DocumentError::Invalid("invalid provenance".into()));
                }
                for face in p
                    .face_ancestry
                    .iter()
                    .flat_map(|(face, ancestors)| std::iter::once(face).chain(ancestors.iter()))
                {
                    if face.0 == 0 || face.0 >= self.state.next_id {
                        return Err(DocumentError::Invalid(
                            "ancestry ID exceeds allocator".into(),
                        ));
                    }
                }
                for r in p.created.iter().chain(&p.removed) {
                    let id = match r {
                        EntityRef::Vertex(v) => v.0,
                        EntityRef::Edge(e) => e.0,
                        EntityRef::Face(f) => f.0,
                    };
                    if id == 0 || id >= self.state.next_id {
                        return Err(DocumentError::Invalid(
                            "provenance ID exceeds allocator".into(),
                        ));
                    }
                }
            }
        }
        for c in std::iter::once(&self.state.content).chain(
            self.state
                .history
                .iter()
                .flat_map(|e| [&e.before, &e.after]),
        ) {
            if c.mesh.next_id > self.state.next_id {
                return Err(DocumentError::Invalid(
                    "allocator high-water mark moved backward".into(),
                ));
            }
        }
        Ok(())
    }
}

fn resolve(c: &Content, name: &str) -> Result<Selection> {
    let name = name.strip_prefix('$').unwrap_or(name);
    if let Some(component) = c.components.get(name) {
        if c.selections.contains_key(name) || c.outputs.contains_key(name) {
            return Err(DocumentError::Invalid(
                "ambiguous component selection name".into(),
            ));
        }
        return component.resolve(c, name);
    }
    let selection = match (c.selections.get(name), c.outputs.get(name)) {
        (Some(a), Some(b)) if a != b => {
            return Err(DocumentError::Invalid(
                "ambiguous selection/output name".into(),
            ));
        }
        (Some(a), _) | (_, Some(a)) => a.clone(),
        _ => return Err(DocumentError::Invalid("unknown selection/output".into())),
    };
    check_selection(&c.mesh, &selection)?;
    if selection.entities.is_empty() {
        return Err(DocumentError::Invalid(
            "selection is empty after topology changes".into(),
        ));
    }
    Ok(selection)
}
fn resolve_target_operation(
    c: &Content,
    target: &program::Target,
    operation: &SelectionOperation,
) -> Result<Operation> {
    let selection = target.resolve(c, "apply_to_target")?;
    let mut scoped = c.clone();
    let mut name = "__resolved_target".to_owned();
    while scoped.selections.contains_key(&name)
        || scoped.outputs.contains_key(&name)
        || scoped.components.contains_key(&name)
    {
        name.push('_');
    }
    scoped.selections.insert(name.clone(), selection);
    resolve_operation(&scoped, &name, operation)
}
fn resolve_operation(c: &Content, name: &str, op: &SelectionOperation) -> Result<Operation> {
    let s = resolve(c, name)?;
    let faces = || {
        s.entities
            .iter()
            .map(|r| {
                if let EntityRef::Face(id) = r {
                    Ok(*id)
                } else {
                    Err(DocumentError::Invalid("operation requires faces".into()))
                }
            })
            .collect::<Result<Vec<_>>>()
    };
    let edges = || {
        s.entities
            .iter()
            .map(|r| {
                if let EntityRef::Edge(id) = r {
                    Ok(*id)
                } else {
                    Err(DocumentError::Invalid("operation requires edges".into()))
                }
            })
            .collect::<Result<Vec<_>>>()
    };
    let vertices = || {
        s.entities
            .iter()
            .map(|r| match r {
                EntityRef::Vertex(id) => Ok(*id),
                _ => Err(DocumentError::Invalid("operation requires vertices".into())),
            })
            .collect::<Result<Vec<_>>>()
    };
    Ok(match op {
        SelectionOperation::QuadPatchReplace { params } => Operation::QuadPatchReplace {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::InsertQuadChainStations { params } => {
            Operation::InsertQuadChainStations {
                edges: edges()?,
                params: params.clone(),
            }
        }
        SelectionOperation::QuadDetailGraph { params } => Operation::QuadDetailGraph {
            edges: edges()?,
            params: program_quad_detail_graph::resolve(params, c)?,
        },
        SelectionOperation::QuadProfileGraph { graph, params } => Operation::QuadProfileGraph {
            faces: faces()?,
            edges: program_quad_profile_graph::resolve_graph(graph, c)?,
            params: params.clone(),
        },
        SelectionOperation::QuadProfileNetworkBlended { graph, params } => {
            Operation::QuadProfileNetworkBlended {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::QuadProfileNetworkExtended { graph, params } => {
            Operation::QuadProfileNetworkExtended {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::TerrainCorridor { params } => Operation::TerrainCorridor {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainEarthwork { params } => Operation::TerrainEarthwork {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::RetainingWall { params } => Operation::RetainingWall {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainGrade { params } => Operation::TerrainGrade {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainFootprint { params } => Operation::TerrainFootprint {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainNetwork { params } => Operation::TerrainNetwork {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::TerrainStrip { params } => Operation::TerrainStrip {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::SurfaceProfilePaths { params } => Operation::SurfaceProfilePaths {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::SurfaceProfilePathsFinished { params } => {
            Operation::SurfaceProfilePathsFinished {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::SurfaceProfileNetwork { graph, params } => {
            Operation::SurfaceProfileNetwork {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: Box::new(params.resolve(c)?),
            }
        }
        SelectionOperation::QuadProfileNetworkCurved { graph, params } => {
            Operation::QuadProfileNetworkCurved {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::QuadProfileNetworkRefined { graph, params } => {
            Operation::QuadProfileNetworkRefined {
                faces: faces()?,
                edges: program_quad_profile_network::resolve_graph(graph, c)?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::QuadProfileNetwork { graph, params } => Operation::QuadProfileNetwork {
            faces: faces()?,
            edges: program_quad_profile_network::resolve_graph(graph, c)?,
            params: params.resolve(c)?,
        },
        SelectionOperation::BevelQuadRoute { params } => Operation::BevelQuadRoute {
            edges: edges()?,
            params: params.resolve(c)?,
        },
        SelectionOperation::BevelQuadChainsConnected { params } => {
            Operation::BevelQuadChainsConnected {
                edges: edges()?,
                params: params.clone(),
            }
        }
        SelectionOperation::BevelQuadChainTerminated { params } => {
            Operation::BevelQuadChainTerminated {
                edges: edges()?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::BevelQuadChainControlled { params } => {
            Operation::BevelQuadChainControlled {
                edges: edges()?,
                params: params.resolve(c)?,
            }
        }
        SelectionOperation::BevelQuadCorner { params } => Operation::BevelQuadCorner {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::BevelQuadChain { params } => Operation::BevelQuadChain {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::InsetPerforatedSurfaceRegion { holes, params } => {
            Operation::InsetPerforatedSurfaceRegion {
                faces: faces()?,
                holes: program_perforated_region_extrude::resolve_inset_holes(c, holes)?,
                params: params.clone(),
            }
        }
        SelectionOperation::InsetSurfaceRegion { params } => Operation::InsetSurfaceRegion {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::InsetCurvedRegion { params } => Operation::InsetCurvedRegion {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::QuadRegionInset { params } => Operation::QuadRegionInset {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::QuadInsetBand { params } => Operation::QuadInsetBand {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::SolvedPartialQuadStripRemove { params } => {
            Operation::SolvedPartialQuadStripRemove {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::SolvedQuadStripInsert { params } => Operation::SolvedQuadStripInsert {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::ProfileQuadRow { params } => Operation::ProfileQuadRow {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::EdgePathSweep { params } => Operation::EdgePathSweep {
            edges: edges()?,
            params: Box::new(params.resolve(c)?),
        },
        SelectionOperation::SolvedPartialQuadStripInsert { params } => {
            Operation::SolvedPartialQuadStripInsert {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::PartialQuadStripInsert { params } => {
            Operation::PartialQuadStripInsert {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::PartialQuadStripRemove { params } => {
            Operation::PartialQuadStripRemove {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::QuadStripRemove { params } => Operation::QuadStripRemove {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::SurfaceOffsetBand { params } => Operation::SurfaceOffsetBand {
            faces: faces()?,
            params: params.resolve(c)?,
        },
        SelectionOperation::IrregularQuadFill { params } => Operation::IrregularQuadFill {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::AdaptiveQuadBridge { second, params } => {
            Operation::AdaptiveQuadBridge {
                first: edges()?,
                second: mesh_edit::selected_edges(c, second)?,
                params: params.clone(),
            }
        }
        SelectionOperation::ProfileJunctionPatch { params } => Operation::ProfileJunctionPatch {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::DimensionalProfileJunction { params } => {
            Operation::DimensionalProfileJunction {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::BoundaryBlendingRows { pins, params } => {
            Operation::BoundaryBlendingRows {
                faces: faces()?,
                pins: program_character::resolve_vertices(c, pins.as_deref())?,
                params: params.clone(),
            }
        }
        SelectionOperation::BoundaryRowControl { pins, params } => Operation::BoundaryRowControl {
            faces: faces()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            params: params.clone(),
        },
        SelectionOperation::TangentJunctionPatch { params } => Operation::TangentJunctionPatch {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::GeneratedPolePatch { params } => Operation::GeneratedPolePatch {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::ControlledShoulderTransition {
            second,
            replace_faces,
            params,
        } => Operation::ControlledShoulderTransition {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            replace_faces: program_surface_topology::resolve_faces(c, replace_faces.as_deref())?,
            params: params.clone(),
        },
        SelectionOperation::GuidedIrregularQuadFill { params } => {
            Operation::GuidedIrregularQuadFill {
                edges: edges()?,
                params: params.clone(),
            }
        }
        SelectionOperation::RemeshDensity {
            pins,
            params,
            reference,
        } => Operation::RemeshDensity {
            faces: faces()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            params: params.resolve(c)?,
            reference: reference.clone(),
        },
        SelectionOperation::VolumeArap {
            pins,
            handles,
            params,
        } => Operation::VolumeArap {
            vertices: vertices()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            handles: program_anatomy::resolve_handles(c, handles)?,
            params: params.resolve(c)?,
        },
        SelectionOperation::SurfaceTrace { params } => Operation::SurfaceTrace {
            faces: faces()?,
            params: params.resolve(c)?,
        },
        SelectionOperation::CurveSculpt {
            pins,
            masks,
            params,
        } => Operation::CurveSculpt {
            faces: faces()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            masks: program_character::resolve_masks(c, masks)?,
            params: Box::new(params.resolve(c)?),
        },
        SelectionOperation::ArapDeform {
            pins,
            handles,
            params,
        } => Operation::ArapDeform {
            vertices: vertices()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            handles: program_anatomy::resolve_handles(c, handles)?,
            params: *params,
        },
        SelectionOperation::SubdivisionDirectionalHandles { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionJointFit { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionConstrainedFair { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionSurfaceFit { .. } => {
            return Err(DocumentError::Invalid(
                "subdivision_surface_fit requires precise_polygon_mesh_v1".into(),
            ));
        }
        SelectionOperation::SubdivisionCurveBrush { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionContourSpacing { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionFrameFit { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionViewContourFit { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionSurfaceHandles { pins, params } => params
            .resolve_operation(
                c,
                faces()?,
                program_character::resolve_vertices(c, pins.as_deref())?,
            )?,
        SelectionOperation::SubdivisionContourFit { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionPatchFit { pins, params } => params.resolve_operation(
            c,
            faces()?,
            program_character::resolve_vertices(c, pins.as_deref())?,
        )?,
        SelectionOperation::SubdivisionPatchFair { pins, params } => {
            Operation::SubdivisionPatchFair {
                faces: faces()?,
                pins: program_character::resolve_vertices(c, pins.as_deref())?,
                params: params.clone(),
            }
        }
        SelectionOperation::SubdivisionCreaseFair { pins, params } => {
            Operation::SubdivisionCreaseFair {
                faces: faces()?,
                pins: program_character::resolve_vertices(c, pins.as_deref())?,
                params: params.clone(),
            }
        }
        SelectionOperation::SolvedQuadJunction { params } => Operation::SolvedQuadJunction {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::QuadJunction { params } => Operation::QuadJunction {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::RetopoStrip { params, reference } => Operation::RetopoStrip {
            edges: edges()?,
            params: params.clone(),
            reference: reference.clone(),
        },
        SelectionOperation::RetopoBridge {
            second,
            params,
            reference,
        } => Operation::RetopoBridge {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            params: params.clone(),
            reference: reference.clone(),
        },
        SelectionOperation::RetopoPatch { params, reference } => Operation::RetopoPatch {
            edges: edges()?,
            params: params.clone(),
            reference: reference.clone(),
        },
        SelectionOperation::RemeshTriangles {
            pins,
            params,
            reference,
        } => Operation::RemeshTriangles {
            faces: faces()?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            params: params.clone(),
            reference: reference.clone(),
        },
        SelectionOperation::CharacterShape {
            seeds,
            pins,
            masks,
            params,
        } => Operation::CharacterShape {
            vertices: vertices()?,
            seeds: program_character::resolve_vertices(c, seeds.as_deref())?,
            pins: program_character::resolve_vertices(c, pins.as_deref())?,
            masks: program_character::resolve_masks(c, masks)?,
            params: params.clone(),
        },
        SelectionOperation::QuadPoleRoute { params } => Operation::QuadPoleRoute {
            edge: program_character::one_edge(edges()?)?,
            params: params.clone(),
        },
        SelectionOperation::QuadPoleRelocate {
            rotation,
            max_distance,
        } => Operation::QuadPoleRelocate {
            edge: program_character::one_edge(edges()?)?,
            rotation: *rotation,
            max_distance: *max_distance,
        },
        SelectionOperation::QuadRotateEdge { rotation } => Operation::QuadRotateEdge {
            edge: program_character::one_edge(edges()?)?,
            rotation: *rotation,
        },
        SelectionOperation::RetopoExtrudeQuad { points, reference } => {
            Operation::RetopoExtrudeQuad {
                edge: program_character::one_edge(edges()?)?,
                points: *points,
                reference: reference.clone(),
            }
        }
        SelectionOperation::RetopoRelax {
            reference,
            factor,
            iterations,
        } => Operation::RetopoRelax {
            vertices: vertices()?,
            reference: reference.clone(),
            factor: *factor,
            iterations: *iterations,
        },
        SelectionOperation::TaperedProfileBevel {
            reference_face,
            widths,
            profile,
        } => Operation::TaperedProfileBevel {
            edges: edges()?,
            reference_face: mesh_edit::single_face(c, reference_face)?,
            params: mesh_model::variable_profile_bevel::VariableProfileBevelParams {
                widths: program_shoulders::resolve_tapered_widths(c, widths)?,
                profile: profile.clone(),
            },
        },
        SelectionOperation::VariableProfileBevel {
            reference_face,
            widths,
            profile,
        } => Operation::VariableProfileBevel {
            edges: edges()?,
            reference_face: mesh_edit::single_face(c, reference_face)?,
            params: mesh_model::variable_profile_bevel::VariableProfileBevelParams {
                widths: program_shoulders::resolve_widths(c, widths)?,
                profile: profile.clone(),
            },
        },
        SelectionOperation::QuadTransitionBridge {
            second,
            first_anchor,
            second_anchor,
            anchor_tolerance,
        } => Operation::QuadTransitionBridge {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            first_anchor: *first_anchor,
            second_anchor: *second_anchor,
            anchor_tolerance: *anchor_tolerance,
        },
        SelectionOperation::QuadResampleBoundary { seed, pins, count } => {
            Operation::QuadResampleBoundary {
                edges: edges()?,
                seed: mesh_edit::single_vertex(c, seed)?,
                pins: mesh_edit::pin_vertices(c, pins)?,
                count: *count,
            }
        }
        SelectionOperation::OffsetSurfaceEdgeLoop {
            side_faces,
            distance,
            miter_limit,
        } => Operation::OffsetSurfaceEdgeLoop {
            edges: edges()?,
            side_faces: mesh_edit::side_faces(c, side_faces)?,
            distance: *distance,
            miter_limit: *miter_limit,
        },
        SelectionOperation::DirectionalQuadShell { params } => Operation::DirectionalQuadShell {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::QuadShell {
            thickness,
            placement,
            weights,
        } => Operation::QuadShell {
            faces: faces()?,
            params: mesh_model::quad_shell::QuadShellParams {
                thickness: *thickness,
                placement: *placement,
                weights: program_variable_shell::resolve_weights(c, weights)?,
            },
        },
        SelectionOperation::SurfaceMatchedBridge { second, params } => {
            Operation::SurfaceMatchedBridge {
                first: edges()?,
                second: mesh_edit::selected_edges(c, second)?,
                params: params.clone(),
            }
        }
        SelectionOperation::SurfaceMatchedFill { params } => Operation::SurfaceMatchedFill {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::BranchSurface {
            second,
            third,
            params,
        } => Operation::BranchSurface {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            third: mesh_edit::selected_edges(c, third)?,
            params: params.clone(),
        },
        SelectionOperation::AttachedChainLoft { second, params } => Operation::AttachedChainLoft {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            params: params.clone(),
        },
        SelectionOperation::AttachedLoft { second, params } => Operation::AttachedLoft {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            params: params.clone(),
        },
        SelectionOperation::NonplanarQuadFill { params } => Operation::NonplanarQuadFill {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::VariableShell {
            thickness,
            placement,
            weights,
        } => Operation::VariableShell {
            faces: faces()?,
            params: mesh_model::variable_shell::VariableShellParams {
                thickness: *thickness,
                placement: *placement,
                weights: program_variable_shell::resolve_weights(c, weights)?,
            },
        },
        SelectionOperation::AngledProfileBevel {
            reference_face,
            width,
            profile,
        } => Operation::AngledProfileBevel {
            edges: edges()?,
            reference_face: mesh_edit::single_face(c, reference_face)?,
            width: *width,
            profile: profile.clone(),
        },
        SelectionOperation::CustomProfileBevel {
            reference_face,
            width,
            profile,
        } => Operation::CustomProfileBevel {
            edges: edges()?,
            reference_face: mesh_edit::single_face(c, reference_face)?,
            width: *width,
            profile: profile.clone(),
        },
        SelectionOperation::GuidedQuadFill {
            corners,
            anchor_tolerance,
            bulge,
            tangents,
            material,
        } => Operation::GuidedQuadFill {
            edges: edges()?,
            corners: *corners,
            anchor_tolerance: *anchor_tolerance,
            bulge: *bulge,
            tangents: *tangents,
            material: *material,
        },
        SelectionOperation::ExtrudeAlongCurve { params } => Operation::ExtrudeAlongCurve {
            edges: edges()?,
            params: params.clone(),
        },
        SelectionOperation::OffsetEdgeChain {
            distance,
            miter_limit,
            endpoints,
        } => Operation::OffsetEdgeChain {
            edges: edges()?,
            distance: *distance,
            miter_limit: *miter_limit,
            endpoints: endpoints.clone(),
        },
        SelectionOperation::OffsetInternalEdgeLoop {
            side_faces,
            distance,
            miter_limit,
        } => Operation::OffsetInternalEdgeLoop {
            edges: edges()?,
            side_faces: mesh_edit::side_faces(c, side_faces)?,
            distance: *distance,
            miter_limit: *miter_limit,
        },
        SelectionOperation::ResampleBoundary { seed, pins, count } => Operation::ResampleBoundary {
            edges: edges()?,
            seed: mesh_edit::single_vertex(c, seed)?,
            pins: mesh_edit::pin_vertices(c, pins)?,
            count: *count,
        },
        SelectionOperation::CurvedBridge {
            second,
            first_anchor,
            second_anchor,
            anchor_tolerance,
            controls,
            segments,
            bulge_scale,
            twist_radians,
        } => Operation::CurvedBridge {
            first: edges()?,
            second: mesh_edit::selected_edges(c, second)?,
            first_anchor: *first_anchor,
            second_anchor: *second_anchor,
            anchor_tolerance: *anchor_tolerance,
            controls: *controls,
            segments: *segments,
            bulge_scale: *bulge_scale,
            twist_radians: *twist_radians,
        },
        SelectionOperation::SurfaceWireframe { width, thickness } => Operation::SurfaceWireframe {
            faces: faces()?,
            width: *width,
            thickness: *thickness,
        },
        SelectionOperation::OffsetEdgeLoop {
            distance,
            miter_limit,
        } => Operation::OffsetEdgeLoop {
            edges: edges()?,
            distance: *distance,
            miter_limit: *miter_limit,
        },
        SelectionOperation::Wireframe { width, thickness } => Operation::Wireframe {
            faces: faces()?,
            width: *width,
            thickness: *thickness,
        },
        SelectionOperation::RoundedBevelVertices { width, segments } => {
            Operation::RoundedBevelVertices {
                vertices: vertices()?,
                width: *width,
                segments: *segments,
            }
        }
        SelectionOperation::Spherize {
            center,
            radii,
            strength,
        } => Operation::Spherize {
            vertices: vertices()?,
            center: *center,
            radii: *radii,
            strength: *strength,
        },
        SelectionOperation::ShrinkFatten {
            distance,
            normal_mode,
        } => Operation::ShrinkFatten {
            vertices: vertices()?,
            distance: *distance,
            normal_mode: *normal_mode,
        },
        SelectionOperation::CircularizeLoop {
            center,
            normal,
            axis,
            radii,
            strength,
        } => Operation::CircularizeLoop {
            edges: edges()?,
            center: *center,
            normal: *normal,
            axis: *axis,
            radii: *radii,
            strength: *strength,
        },
        SelectionOperation::FitPatchBoundary {
            points,
            landmarks,
            pins,
            strength,
            params,
        } => Operation::FitPatchBoundary {
            faces: faces()?,
            points: points.clone(),
            landmarks: landmarks.clone(),
            pins: pins
                .as_deref()
                .map(|name| mesh_edit::pin_vertices(c, name))
                .transpose()?
                .unwrap_or_default(),
            strength: *strength,
            params: *params,
        },
        SelectionOperation::FitLoopCurve {
            points,
            landmarks,
            strength,
        } => Operation::FitLoopCurve {
            edges: edges()?,
            points: points.clone(),
            landmarks: landmarks.clone(),
            strength: *strength,
        },
        SelectionOperation::FitEdgeChain {
            points,
            landmarks,
            strength,
            deformation,
        } => Operation::FitEdgeChain {
            edges: edges()?,
            points: points.clone(),
            landmarks: landmarks.clone(),
            strength: *strength,
            deformation: deformation
                .as_ref()
                .map(|d| {
                    Ok::<_, DocumentError>(mesh_model::loop_shaping::ChainDeformation {
                        vertices: mesh_edit::pin_vertices(c, &d.vertices)?,
                        params: d.params,
                    })
                })
                .transpose()?,
        },
        SelectionOperation::SpaceLoop { pins, strength } => Operation::SpaceLoop {
            edges: edges()?,
            pins: pins
                .as_deref()
                .map(|name| mesh_edit::pin_vertices(c, name))
                .transpose()?
                .unwrap_or_default(),
            strength: *strength,
        },
        SelectionOperation::SpinExtrude {
            center,
            axis,
            angle_degrees,
            axial_distance,
            segments,
        } => Operation::SpinExtrude {
            edges: edges()?,
            center: *center,
            axis: *axis,
            angle_degrees: *angle_degrees,
            axial_distance: *axial_distance,
            segments: *segments,
        },
        SelectionOperation::TriangulateFaces {} => Operation::TriangulateFaces { faces: faces()? },
        SelectionOperation::TrianglesToQuads {} => Operation::TrianglesToQuads { edges: edges()? },
        SelectionOperation::VertexSlide {
            direction,
            min_dot,
            factor,
        } => {
            let selected = vertices()?;
            let moving = selected.iter().copied().collect();
            let rails = mesh_edit::slide_rails(&c.mesh, &moving, direction, *min_dot)?;
            Operation::VertexSlide {
                vertices: selected,
                rails,
                factor: *factor,
            }
        }
        SelectionOperation::RipEdges { side_faces, offset } => Operation::RipEdges {
            edges: edges()?,
            side_faces: mesh_edit::side_faces(c, side_faces)?,
            offset: *offset,
        },
        SelectionOperation::RipVertices { side_faces, offset } => Operation::RipVertices {
            vertices: vertices()?,
            side_faces: mesh_edit::side_faces(c, side_faces)?,
            offset: *offset,
        },
        SelectionOperation::DissolveVertices {} => Operation::DissolveVertices {
            vertices: vertices()?,
        },
        SelectionOperation::DissolveEdgesRegion {} => {
            Operation::DissolveEdgesRegion { edges: edges()? }
        }
        SelectionOperation::DissolveFaces {} => Operation::DissolveFaces { faces: faces()? },
        SelectionOperation::KnifeSurfacePath { points } => Operation::KnifeSurfacePath {
            faces: faces()?,
            points: points.clone(),
        },
        SelectionOperation::CutSurfaceLoop { points } => Operation::CutSurfaceLoop {
            faces: faces()?,
            points: points.clone(),
        },
        SelectionOperation::KnifePath { points } => Operation::KnifePath {
            faces: faces()?,
            points: points.clone(),
        },
        SelectionOperation::KnifeVertexPath { points } => Operation::KnifeVertexPath {
            faces: faces()?,
            points: points.clone(),
        },
        SelectionOperation::ConnectVertexPath { vertices } => {
            if !(2..=65).contains(&vertices.len()) {
                return Err(DocumentError::Invalid(
                    "connect_vertex_path requires 2..65 ordered vertex selections".into(),
                ));
            }
            Operation::ConnectVertexPath {
                faces: faces()?,
                vertices: vertices
                    .iter()
                    .map(|name| {
                        let selected = resolve(c, name)?;
                        match selected.entities.as_slice() {
                            [EntityRef::Vertex(id)] => Ok(*id),
                            _ => Err(DocumentError::Invalid(
                                "connect_vertex_path requires one vertex in each ordered selection"
                                    .into(),
                            )),
                        }
                    })
                    .collect::<Result<Vec<_>>>()?,
            }
        }
        SelectionOperation::SubdivideFaces { segments } => Operation::SubdivideFaces {
            faces: faces()?,
            segments: *segments,
        },
        SelectionOperation::SubdivideSurfaceFaces { segments } => {
            Operation::SubdivideSurfaceFaces {
                faces: faces()?,
                segments: *segments,
            }
        }
        SelectionOperation::InsetFacesIndividual { distance } => Operation::InsetFacesIndividual {
            faces: faces()?,
            distance: *distance,
        },
        SelectionOperation::ExtrudeFacesIndividual { distance, scale } => {
            Operation::ExtrudeFacesIndividual {
                faces: faces()?,
                distance: *distance,
                scale: *scale,
            }
        }
        SelectionOperation::SplitSurfaceEdges { fractions } => Operation::SplitSurfaceEdges {
            edges: edges()?,
            fractions: fractions.clone(),
        },
        SelectionOperation::SplitEdges { fractions } => Operation::SplitEdges {
            edges: edges()?,
            fractions: fractions.clone(),
        },
        SelectionOperation::BevelVertices { width, segments } => Operation::BevelVertices {
            vertices: vertices()?,
            width: *width,
            segments: *segments,
        },
        SelectionOperation::ExtrudeEdges { offset, segments } => Operation::ExtrudeEdges {
            edges: edges()?,
            offset: *offset,
            segments: *segments,
        },
        SelectionOperation::ExtrudeNormalRegion { params } => Operation::ExtrudeNormalRegion {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::ExtrudePerforatedRegion { holes, params } => {
            Operation::ExtrudePerforatedRegion {
                faces: faces()?,
                holes: program_perforated_region_extrude::resolve_holes(c, holes)?,
                params: params.clone(),
            }
        }
        SelectionOperation::ExtrudeCurvedRegion { params } => Operation::ExtrudeCurvedRegion {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::ExtrudeRegionTransform { params } => {
            Operation::ExtrudeRegionTransform {
                faces: faces()?,
                params: params.clone(),
            }
        }
        SelectionOperation::CollapseEdgeTo {
            target,
            max_displacement,
        } => {
            let selected = edges()?;
            if selected.len() != 1 {
                return Err(DocumentError::Invalid(
                    "collapse_edge_to requires exactly one edge".into(),
                ));
            }
            let target = match target {
                mesh_edit::MergeTarget::Position { position } => {
                    mesh_model::merge_vertices::Target::Position {
                        position: *position,
                    }
                }
                mesh_edit::MergeTarget::Vertex { selection } => {
                    let selected = resolve(c, selection)?;
                    let refs = selected.entities.iter().collect::<Vec<_>>();
                    let [EntityRef::Vertex(vertex)] = refs.as_slice() else {
                        return Err(DocumentError::Invalid(
                            "collapse target requires exactly one vertex".into(),
                        ));
                    };
                    mesh_model::merge_vertices::Target::Vertex { vertex: *vertex }
                }
            };
            Operation::CollapseEdgeTo {
                edge: selected[0],
                target,
                max_displacement: *max_displacement,
            }
        }
        SelectionOperation::RotateTriangleEdge {
            max_deviation,
            max_normal_angle_degrees,
        } => {
            let selected = edges()?;
            if selected.len() != 1 {
                return Err(DocumentError::Invalid(
                    "rotate_triangle_edge requires exactly one edge".into(),
                ));
            }
            Operation::RotateTriangleEdge {
                edge: selected[0],
                max_deviation: *max_deviation,
                max_normal_angle_degrees: *max_normal_angle_degrees,
            }
        }
        SelectionOperation::MergeVertices { target } => Operation::MergeVertices {
            vertices: vertices()?,
            target: match target {
                mesh_edit::MergeTarget::Position { position } => {
                    mesh_model::merge_vertices::Target::Position {
                        position: *position,
                    }
                }
                mesh_edit::MergeTarget::Vertex { selection } => {
                    let target = resolve(c, selection)?;
                    let refs = target.entities.iter().collect::<Vec<_>>();
                    let [EntityRef::Vertex(vertex)] = refs.as_slice() else {
                        return Err(DocumentError::Invalid(
                            "merge target requires exactly one vertex".into(),
                        ));
                    };
                    mesh_model::merge_vertices::Target::Vertex { vertex: *vertex }
                }
            },
        },
        SelectionOperation::Mirror {
            origin,
            normal,
            keep_original,
        } => Operation::Mirror {
            faces: faces()?,
            origin: *origin,
            normal: *normal,
            keep_original: *keep_original,
        },
        SelectionOperation::ExtrudeSection { params } => Operation::ExtrudeSection {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::PartingCut { params } => Operation::PartingCut {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::PlaneTrim { params } => Operation::PlaneTrim {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::StitchBoundaryLoops { moving, params } => {
            Operation::StitchBoundaryLoops {
                primary: edges()?,
                moving: program_stitch_boundary_loops::moving(c, moving)?,
                params: Box::new(params.resolve(c)?),
            }
        }
        SelectionOperation::CapBoundaryRegion { holes, params } => Operation::CapBoundaryRegion {
            outer: edges()?,
            holes: program_cap_boundary_region::resolve_holes(c, holes)?,
            params: params.clone(),
        },
        SelectionOperation::MirrorWeld { seam, params } => Operation::MirrorWeld {
            faces: faces()?,
            seam: program_mirror_weld::resolve_seam(c, seam)?,
            params: params.clone(),
        },
        SelectionOperation::CopyFaceRegion { offset } => Operation::CopyFaceRegion {
            faces: faces()?,
            offset: *offset,
        },
        SelectionOperation::LinearArray { offset, count } => Operation::LinearArray {
            faces: faces()?,
            offset: *offset,
            count: *count,
        },
        SelectionOperation::RadialArray {
            axis_origin,
            axis_direction,
            step_degrees,
            count,
        } => Operation::RadialArray {
            faces: faces()?,
            axis_origin: *axis_origin,
            axis_direction: *axis_direction,
            step_degrees: *step_degrees,
            count: *count,
        },
        SelectionOperation::ShellHoledSheet { params } => Operation::ShellHoledSheet {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::ShellFinish { params } => Operation::ShellFinish {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::SurfaceAttach {
            target_selection,
            params,
        } => Operation::SurfaceAttach {
            faces: faces()?,
            target_faces: resolve(c, target_selection)?
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Face(f) => Ok(*f),
                    _ => Err(DocumentError::Invalid(
                        "surface attachment target requires face selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?,
            params: params.clone(),
        },
        SelectionOperation::PathDeform { params } => Operation::PathDeform {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::CurveRepeat { params } => Operation::CurveRepeat {
            faces: faces()?,
            params: params.clone(),
        },
        SelectionOperation::Subdivide {} => Operation::Subdivide { faces: faces()? },
        SelectionOperation::SubdivideSemiSharp { decay } => Operation::SubdivideSemiSharp {
            faces: faces()?,
            decay: *decay,
        },
        SelectionOperation::OpeningRim {
            hole,
            width,
            segments,
            profile,
        } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "opening rim requires exactly one cap face".into(),
                ));
            }
            Operation::OpeningRim {
                face: fs[0],
                hole: hole.clone(),
                width: *width,
                segments: *segments,
                profile: *profile,
            }
        }
        SelectionOperation::ShapedOpeningRim {
            hole,
            width,
            segments,
            profile,
            corners,
        } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "opening rim requires exactly one cap face".into(),
                ));
            }
            Operation::ShapedOpeningRim {
                face: fs[0],
                hole: hole.clone(),
                width: *width,
                segments: *segments,
                profile: *profile,
                corners: *corners,
            }
        }
        SelectionOperation::EditedOpeningRim {
            hole,
            width,
            segments,
            profile,
            corners,
        } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "opening rim requires exactly one cap face".into(),
                ));
            }
            Operation::EditedOpeningRim {
                face: fs[0],
                hole: hole.clone(),
                width: *width,
                segments: *segments,
                profile: *profile,
                corners: *corners,
            }
        }
        SelectionOperation::PrismaticBevel {
            width,
            segments,
            attribute_policy,
        } => Operation::PrismaticBevel {
            edges: edges()?,
            width: *width,
            segments: *segments,
            attribute_policy: *attribute_policy,
        },

        SelectionOperation::ConnectedBevel { width } => Operation::ConnectedBevel {
            edges: edges()?,
            width: *width,
        },
        SelectionOperation::RoundedBevel { width, segments } => Operation::RoundedBevel {
            edges: edges()?,
            width: *width,
            segments: *segments,
        },
        SelectionOperation::LocalBevel { width, segments } => Operation::LocalBevel {
            edges: edges()?,
            width: *width,
            segments: *segments,
        },
        SelectionOperation::ClosedPathFeature { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "ClosedPathFeature requires exactly one face".into(),
                ));
            }
            Operation::ClosedPathFeature {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::FeaturePattern { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "FeaturePattern requires exactly one face".into(),
                ));
            }
            Operation::FeaturePattern {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::EdgeFlange {
            edge_selection,
            params,
        } => {
            let fs = faces()?;
            let selected = resolve(c, edge_selection)?;
            let refs = selected.entities.iter().collect::<Vec<_>>();
            let [EntityRef::Edge(edge)] = refs.as_slice() else {
                return Err(DocumentError::Invalid(
                    "EdgeFlange requires exactly one edge".into(),
                ));
            };
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "EdgeFlange requires exactly one face".into(),
                ));
            }
            Operation::EdgeFlange {
                face: fs[0],
                edge: *edge,
                params: params.clone(),
            }
        }
        SelectionOperation::RaisedProfile { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "RaisedProfile requires exactly one face".into(),
                ));
            }
            Operation::RaisedProfile {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::PocketFinish { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "PocketFinish requires exactly one face".into(),
                ));
            }
            Operation::PocketFinish {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::PathFeature { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "PathFeature requires exactly one face".into(),
                ));
            }
            Operation::PathFeature {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::ProfilePocket { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "ProfilePocket requires exactly one face".into(),
                ));
            }
            Operation::ProfilePocket {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::IntegratedPanelSeat { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "IntegratedPanelSeat requires exactly one face".into(),
                ));
            }
            Operation::IntegratedPanelSeat {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::PanelSeat { params } => {
            let fs = faces()?;
            if fs.len() != 1 {
                return Err(DocumentError::Invalid(
                    "panel_seat requires exactly one face".into(),
                ));
            }
            Operation::PanelSeat {
                face: fs[0],
                params: params.clone(),
            }
        }
        SelectionOperation::FittedPanel {
            target_selection,
            params,
        } => {
            let target_faces = resolve(c, target_selection)?
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Face(f) => Ok(*f),
                    _ => Err(DocumentError::Invalid(
                        "fitted_panel target requires face selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            Operation::FittedPanel {
                faces: faces()?,
                target_faces,
                params: params.clone(),
            }
        }
        SelectionOperation::SurfaceRegion { inset, depth } => Operation::SurfaceRegion {
            faces: faces()?,
            spec: mesh_model::surface_region::Spec {
                inset: *inset,
                depth: *depth,
            },
        },
        SelectionOperation::SurfaceCut {
            path,
            direction,
            max_distance,
        } => Operation::SurfaceCut {
            faces: faces()?,
            path: path.clone(),
            direction: *direction,
            max_distance: *max_distance,
        },
        SelectionOperation::ConformSurface {
            target_selection,
            projection,
            max_distance,
            offset,
            miss,
            normal_policy,
            ambiguity,
        } => {
            let vertices = s
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Vertex(v) => Ok(*v),
                    _ => Err(DocumentError::Invalid(
                        "conform requires vertex selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            let target_faces = resolve(c, target_selection)?
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Face(f) => Ok(*f),
                    _ => Err(DocumentError::Invalid(
                        "conform target requires face selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            if target_faces.iter().any(|f| {
                c.mesh.faces[f]
                    .vertices
                    .iter()
                    .any(|v| vertices.contains(v))
            }) {
                return Err(DocumentError::Invalid(
                    "conform source and target must be disjoint".into(),
                ));
            }
            let target = mesh_model::game::extract(
                &c.mesh,
                &target_faces,
                mesh_model::game::RegionCap::Open,
            )
            .map_err(|e| DocumentError::Invalid(e.to_string()))?;
            Operation::ConformSurface {
                vertices,
                target: Box::new(target),
                projection: projection.clone(),
                max_distance: *max_distance,
                offset: *offset,
                miss: *miss,
                normal_policy: *normal_policy,
                ambiguity: *ambiguity,
            }
        }
        SelectionOperation::Conform {
            target_selection,
            projection,
            max_distance,
            offset,
            miss,
        } => {
            let vertices = s
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Vertex(v) => Ok(*v),
                    _ => Err(DocumentError::Invalid(
                        "conform requires vertex selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            let target_faces = resolve(c, target_selection)?
                .entities
                .iter()
                .map(|r| match r {
                    EntityRef::Face(f) => Ok(*f),
                    _ => Err(DocumentError::Invalid(
                        "conform target requires face selection".into(),
                    )),
                })
                .collect::<Result<Vec<_>>>()?;
            if target_faces.iter().any(|f| {
                c.mesh.faces[f]
                    .vertices
                    .iter()
                    .any(|v| vertices.contains(v))
            }) {
                return Err(DocumentError::Invalid(
                    "conform source and target must be disjoint".into(),
                ));
            }
            let target = mesh_model::game::extract(
                &c.mesh,
                &target_faces,
                mesh_model::game::RegionCap::Open,
            )
            .map_err(|e| DocumentError::Invalid(e.to_string()))?;
            Operation::Conform {
                vertices,
                target: Box::new(target),
                projection: projection.clone(),
                max_distance: *max_distance,
                offset: *offset,
                miss: *miss,
            }
        }
        SelectionOperation::LoopCut { factor } => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "loop_cut requires exactly one seed edge".into(),
                ));
            }
            Operation::LoopCut {
                edge: e[0],
                factor: *factor,
            }
        }
        SelectionOperation::EdgeSlide {
            direction,
            min_dot,
            factor,
        } => {
            let selected = edges()?;
            let length = direction
                .iter()
                .map(|&v| f64::from(v).powi(2))
                .sum::<f64>()
                .sqrt();
            if !length.is_finite()
                || length <= 0.
                || !min_dot.is_finite()
                || !(0.0..=1.0).contains(min_dot)
            {
                return Err(DocumentError::Invalid(
                    "slide direction must be finite nonzero and min_dot in [0,1]".into(),
                ));
            }
            let moving = selected
                .iter()
                .flat_map(|id| c.mesh.edges[id].vertices)
                .collect::<BTreeSet<_>>();
            let mut rails = Vec::new();
            for &v in &moving {
                let targets = c
                    .mesh
                    .edges
                    .values()
                    .filter_map(|e| {
                        let target = if e.vertices[0] == v {
                            e.vertices[1]
                        } else if e.vertices[1] == v {
                            e.vertices[0]
                        } else {
                            return None;
                        };
                        if moving.contains(&target) {
                            return None;
                        }
                        let delta = std::array::from_fn::<_, 3, _>(|k| {
                            f64::from(c.mesh.vertices[&target][k])
                                - f64::from(c.mesh.vertices[&v][k])
                        });
                        let distance = delta.iter().map(|d| d * d).sum::<f64>().sqrt();
                        let alignment = (0..3)
                            .map(|k| delta[k] * f64::from(direction[k]))
                            .sum::<f64>()
                            / (distance * length);
                        (alignment >= f64::from(*min_dot)).then_some(target)
                    })
                    .collect::<Vec<_>>();
                if targets.len() != 1 {
                    return Err(DocumentError::Invalid(format!(
                        "slide rail direction must resolve exactly one neighbor at vertex {}; found {}",
                        v.0,
                        targets.len()
                    )));
                }
                rails.push([v, targets[0]]);
            }
            Operation::EdgeSlide {
                edges: selected,
                rails,
                factor: *factor,
            }
        }
        SelectionOperation::CurvedLoopCutReprofile { factor } => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "loop_cut requires exactly one seed edge".into(),
                ));
            }
            Operation::CurvedLoopCutReprofile {
                edge: e[0],
                factor: *factor,
            }
        }
        SelectionOperation::CurvedEdgeSlide {
            direction,
            min_dot,
            factor,
        } => {
            let selected = edges()?;
            let length = direction
                .iter()
                .map(|&v| f64::from(v).powi(2))
                .sum::<f64>()
                .sqrt();
            if !length.is_finite()
                || length <= 0.
                || !min_dot.is_finite()
                || !(0.0..=1.0).contains(min_dot)
            {
                return Err(DocumentError::Invalid(
                    "slide direction must be finite nonzero and min_dot in [0,1]".into(),
                ));
            }
            let moving = selected
                .iter()
                .flat_map(|id| c.mesh.edges[id].vertices)
                .collect::<BTreeSet<_>>();
            let mut rails = Vec::new();
            for &v in &moving {
                let targets = c
                    .mesh
                    .edges
                    .values()
                    .filter_map(|e| {
                        let target = if e.vertices[0] == v {
                            e.vertices[1]
                        } else if e.vertices[1] == v {
                            e.vertices[0]
                        } else {
                            return None;
                        };
                        if moving.contains(&target) {
                            return None;
                        }
                        let delta = std::array::from_fn::<_, 3, _>(|k| {
                            f64::from(c.mesh.vertices[&target][k])
                                - f64::from(c.mesh.vertices[&v][k])
                        });
                        let distance = delta.iter().map(|d| d * d).sum::<f64>().sqrt();
                        let alignment = (0..3)
                            .map(|k| delta[k] * f64::from(direction[k]))
                            .sum::<f64>()
                            / (distance * length);
                        (alignment >= f64::from(*min_dot)).then_some(target)
                    })
                    .collect::<Vec<_>>();
                if targets.len() != 1 {
                    return Err(DocumentError::Invalid(format!(
                        "slide rail direction must resolve exactly one neighbor at vertex {}; found {}",
                        v.0,
                        targets.len()
                    )));
                }
                rails.push([v, targets[0]]);
            }
            Operation::CurvedEdgeSlide {
                edges: selected,
                rails,
                factor: *factor,
            }
        }
        SelectionOperation::ProfileOffsetJoined { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "joined profile offset requires one face".into(),
                ));
            }
            Operation::ProfileOffsetJoined {
                face: f[0],
                params: params.clone(),
            }
        }
        SelectionOperation::ProfileOffsetBand { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile offset band requires one face".into(),
                ));
            }
            Operation::ProfileOffsetBand {
                face: f[0],
                params: params.clone(),
            }
        }
        SelectionOperation::ProfileOffsetMiter { distance } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "miter profile offset requires one face".into(),
                ));
            }
            Operation::ProfileOffsetMiter {
                face: f[0],
                distance: *distance,
            }
        }
        SelectionOperation::ProfileOffset { distance } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile offset requires one face".into(),
                ));
            }
            Operation::ProfileOffset {
                face: f[0],
                distance: *distance,
            }
        }
        SelectionOperation::ProfileExtrudeDraft { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile solid construction requires one face".into(),
                ));
            }
            Operation::ProfileExtrudeDraft {
                face: f[0],
                params: params.clone(),
            }
        }
        SelectionOperation::ProfileExtrudeStepped { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile solid construction requires one face".into(),
                ));
            }
            Operation::ProfileExtrudeStepped {
                face: f[0],
                params: params.clone(),
            }
        }
        SelectionOperation::ProfileHollow { params } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile solid construction requires one face".into(),
                ));
            }
            Operation::ProfileHollow {
                face: f[0],
                params: params.clone(),
            }
        }
        SelectionOperation::HollowExtrude {
            height,
            wall,
            floor,
        } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "hollow extrusion requires one face".into(),
                ));
            }
            Operation::HollowExtrude {
                face: f[0],
                height: *height,
                wall: *wall,
                floor: *floor,
            }
        }
        SelectionOperation::ClosedSweep {
            path,
            initial_up,
            twist_degrees,
        } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "closed sweep requires one face".into(),
                ));
            }
            Operation::ClosedSweep {
                face: f[0],
                path: path.clone(),
                initial_up: *initial_up,
                twist_degrees: *twist_degrees,
            }
        }
        SelectionOperation::InsetRegion {
            distance,
            attribute_policy,
        } => Operation::InsetRegion {
            faces: faces()?,
            distance: *distance,
            attribute_policy: *attribute_policy,
        },
        SelectionOperation::ExtrudeRegion {
            distance,
            attribute_policy,
        } => Operation::ExtrudeRegion {
            faces: faces()?,
            distance: *distance,
            attribute_policy: *attribute_policy,
        },
        SelectionOperation::Game { edit } => {
            Operation::Game(mesh_model::game::GameOperation::Edit {
                faces: faces()?,
                edit: edit.clone(),
            })
        }
        SelectionOperation::FaceFeature {
            feature,
            anchor,
            tangent,
            offset,
            material,
        } => {
            let f = faces()?;
            let face = model(mesh_model::mechanical::coplanar_frame_face(&c.mesh, &f))?;
            Operation::FaceFeature {
                face,
                feature: feature.clone(),
                anchor: *anchor,
                tangent: *tangent,
                offset: *offset,
                material: *material,
            }
        }
        SelectionOperation::PrismaticFillet { width, segments } => {
            Operation::Game(mesh_model::game::GameOperation::PrismaticFillet {
                edges: edges()?,
                width: *width,
                segments: *segments,
            })
        }
        SelectionOperation::FilletEdges { radius, segments } => Operation::FilletEdges {
            edges: edges()?,
            radius: *radius,
            segments: *segments,
        },
        SelectionOperation::FilletNetwork { radius, segments } => Operation::FilletNetwork {
            edges: edges()?,
            radius: *radius,
            segments: *segments,
        },
        SelectionOperation::ChamferNetwork { width } => Operation::ChamferNetwork {
            edges: edges()?,
            width: *width,
        },
        SelectionOperation::Deform { deformation } => {
            let vertices = s
                .entities
                .iter()
                .map(|r| {
                    if let EntityRef::Vertex(v) = r {
                        Ok(*v)
                    } else {
                        Err(DocumentError::Invalid(
                            "deformation requires vertex selection".into(),
                        ))
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            Operation::Deform {
                vertices,
                deformation: deformation.clone(),
            }
        }
        SelectionOperation::DissolveEdges {} => Operation::DissolveEdges { edges: edges()? },
        SelectionOperation::BevelProfile {
            width,
            segments,
            attribute_policy,
        } => Operation::BevelProfile {
            edges: edges()?,
            width: *width,
            segments: *segments,
            attribute_policy: *attribute_policy,
        },
        SelectionOperation::SetQuadDiagonal { diagonal } => Operation::SetQuadDiagonal {
            faces: faces()?,
            diagonal: *diagonal,
        },
        SelectionOperation::SetFaceShading { shading } => Operation::SetFaceShading {
            faces: faces()?,
            shading: *shading,
        },
        SelectionOperation::Sweep {
            path,
            initial_up,
            start_tangent,
            end_tangent,
            twist_degrees,
        } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "sweep requires exactly one face".into(),
                ));
            }
            Operation::Sweep {
                station_tangents: None,
                face: f[0],
                path: path.clone(),
                initial_up: *initial_up,
                start_tangent: *start_tangent,
                end_tangent: *end_tangent,
                twist_degrees: *twist_degrees,
            }
        }
        SelectionOperation::Revolve {
            axis_origin,
            axis_direction,
            angle_degrees,
            segments,
        } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "revolve requires exactly one face".into(),
                ));
            }
            Operation::Revolve {
                face: f[0],
                axis_origin: *axis_origin,
                axis_direction: *axis_direction,
                angle_degrees: *angle_degrees,
                segments: *segments,
            }
        }
        SelectionOperation::ExtrudeProfile { height } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "profile extrusion requires exactly one face".into(),
                ));
            }
            Operation::ExtrudeProfile {
                face: f[0],
                height: *height,
            }
        }
        SelectionOperation::BevelEdges { width } => Operation::BevelEdges {
            edges: edges()?,
            width: *width,
        },
        SelectionOperation::Bevel { width } => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "bevel requires exactly one edge".into(),
                ));
            }
            Operation::Bevel {
                edge: e[0],
                width: *width,
            }
        }
        SelectionOperation::SetMaterial { material } => Operation::SetMaterial {
            faces: faces()?,
            material: *material,
        },
        SelectionOperation::SetEdgeAttributes { seam, crease } => Operation::SetEdgeAttributes {
            edges: edges()?,
            seam: *seam,
            crease: *crease,
        },
        SelectionOperation::SetCornerUvs { uvs } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "corner UV assignment requires exactly one face".into(),
                ));
            }
            Operation::SetCornerUvs {
                face: f[0],
                uvs: uvs.clone(),
            }
        }
        SelectionOperation::Extrude { offset } => Operation::Extrude {
            faces: faces()?,
            offset: *offset,
        },
        SelectionOperation::Inset { distance } => {
            let f = faces()?;
            if f.len() != 1 {
                return Err(DocumentError::Invalid(
                    "inset requires exactly one face".into(),
                ));
            }
            Operation::Inset {
                face: f[0],
                distance: *distance,
            }
        }
        SelectionOperation::DeleteFaces {} => Operation::DeleteFaces { faces: faces()? },
        SelectionOperation::PreciseSolidUnion { .. }
        | SelectionOperation::PrecisePlaneTrim { .. }
        | SelectionOperation::PrecisePlaneBisect { .. }
        | SelectionOperation::PreciseProfileCut { .. }
        | SelectionOperation::PreciseOpenBoundary { .. }
        | SelectionOperation::PreciseCapBoundary { .. }
        | SelectionOperation::PreciseResampleBoundary { .. }
        | SelectionOperation::PreciseBridgeLoops { .. }
        | SelectionOperation::PreciseStitchLoops { .. }
        | SelectionOperation::PrecisePlace { .. }
        | SelectionOperation::PreciseQuadShell { .. }
        | SelectionOperation::PreciseSolidDetail { .. }
        | SelectionOperation::PreciseRimChamfer { .. }
        | SelectionOperation::PreciseRoundedSolidDetail { .. }
        | SelectionOperation::PreciseRimFillet { .. } => {
            return Err(DocumentError::Invalid(
                "operation requires precise document".into(),
            ));
        }
        SelectionOperation::Transform { matrix, offset } => {
            let vertices = s
                .entities
                .iter()
                .map(|r| {
                    if let EntityRef::Vertex(v) = r {
                        Ok(*v)
                    } else {
                        Err(DocumentError::Invalid(
                            "transform requires vertex selection".into(),
                        ))
                    }
                })
                .collect::<Result<Vec<_>>>()?;
            Operation::Transform {
                vertices,
                matrix: *matrix,
                offset: *offset,
            }
        }
        SelectionOperation::EdgeFlip {} => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "flip requires exactly one edge".into(),
                ));
            }
            Operation::EdgeFlip { edge: e[0] }
        }
        SelectionOperation::EdgeCollapse {} => {
            let e = edges()?;
            if e.len() != 1 {
                return Err(DocumentError::Invalid(
                    "collapse requires exactly one edge".into(),
                ));
            }
            Operation::EdgeCollapse { edge: e[0] }
        }
    })
}
struct MetadataExecutor;
impl Executor for MetadataExecutor {
    fn backend_name(&self) -> &str {
        "document-metadata"
    }
    fn execute(&mut self, _: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        Err("metadata executor cannot execute geometry".into())
    }
}
impl Document {
    pub fn lookup_receipt(
        &self,
        request_id: &str,
        commands: &[Command],
    ) -> Result<Option<CommitReceipt>> {
        if self.state.retired_requests.contains(request_id) {
            return Err(DocumentError::RequestRetired);
        }
        match self.state.requests.get(request_id) {
            None => Ok(None),
            Some(old) => {
                if old.commands != commands {
                    return Err(DocumentError::RequestConflict);
                }
                let mut receipt = old.receipt.clone();
                receipt.replayed = true;
                Ok(Some(receipt))
            }
        }
    }
    pub fn id(&self) -> &str {
        &self.state.document_id
    }
    pub fn history(&self) -> Vec<CommitReceipt> {
        self.state
            .history
            .iter()
            .map(|e| e.receipt.clone())
            .collect()
    }
    pub fn history_base_revision(&self) -> Option<u64> {
        self.state.history_base_revision
    }
    pub fn retired_request_count(&self) -> usize {
        self.state.retired_requests.len()
    }
    pub fn history_cursor(&self) -> usize {
        self.state.cursor
    }
    pub fn set_selection(
        &mut self,
        name: impl Into<String>,
        kind: EntityKind,
        ids: Vec<u64>,
    ) -> Result<CommitReceipt> {
        let name = name.into();
        let entities = ids
            .into_iter()
            .map(|id| match kind {
                EntityKind::Vertex => EntityRef::Vertex(VertexId(id)),
                EntityKind::Edge => EntityRef::Edge(EdgeId(id)),
                EntityKind::Face => EntityRef::Face(FaceId(id)),
            })
            .collect();
        self.apply_commands(
            format!(
                "selection:{}:{}",
                self.revision(),
                NEXT_DOCUMENT.fetch_add(1, Ordering::Relaxed)
            ),
            vec![Command::SetSelection {
                name,
                selection: Selection { entities },
            }],
            &mut MetadataExecutor,
        )
    }
    pub fn resolve_target_operation(
        &self,
        target: &program::Target,
        operation: &SelectionOperation,
    ) -> Result<Operation> {
        resolve_target_operation(&self.state.content, target, operation)
    }
    /// Borrow the published program after checking snapshot identity and revision.
    pub fn inspect_program(
        &self,
        expected_document_id: &str,
        expected_revision: u64,
    ) -> Result<Option<&program::Program>> {
        if expected_document_id != self.id() {
            return Err(DocumentError::Invalid(
                "program inspection belongs to another document".into(),
            ));
        }
        if expected_revision != self.revision() {
            return Err(DocumentError::Stale);
        }
        Ok(self
            .content()
            .program
            .as_ref()
            .map(|state| &state.definition))
    }

    /// Inspect one path in the published ordinary program, never a prepared candidate.
    pub fn inspect_document_path(
        &self,
        expected_document_id: &str,
        expected_revision: u64,
        name: &str,
        distances: &[f64],
    ) -> Result<program_paths::PathReport> {
        self.inspect_document_path_with_parameterization(
            expected_document_id,
            expected_revision,
            name,
            distances,
            None,
        )
    }

    /// Explicit distance parameterization with identical ordinary identity/revision guards.
    pub fn inspect_document_path_with_parameterization(
        &self,
        expected_document_id: &str,
        expected_revision: u64,
        name: &str,
        distances: &[f64],
        parameterization: Option<program_paths::PathParameterization>,
    ) -> Result<program_paths::PathReport> {
        self.inspect_program(expected_document_id, expected_revision)?
            .ok_or_else(|| {
                DocumentError::Invalid("path inspection requires an active ordinary program".into())
            })?
            .inspect_path_with_parameterization(name, distances, parameterization)
    }

    pub fn resolve_target(&self, target: &program::Target) -> Result<targets::TargetResolution> {
        let selection = target.resolve(&self.state.content, "resolve_target")?;
        let candidates: Vec<_> = selection
            .entities
            .into_iter()
            .map(|entity| RevisionRef {
                document_id: self.id().to_owned(),
                revision: self.revision(),
                entity,
            })
            .collect();
        Ok(targets::TargetResolution {
            source: target.source.clone(),
            candidate_count: candidates.len(),
            candidates,
            entity_kind: target.entity_kind,
            min_count: target.min_count,
            max_count: target.max_count,
            document_id: self.id().to_owned(),
            revision: self.revision(),
        })
    }
    pub fn resolve_selection(&self, name: &str) -> Result<Vec<RevisionRef>> {
        Ok(resolve(&self.state.content, name)?
            .entities
            .into_iter()
            .map(|entity| RevisionRef {
                document_id: self.id().to_owned(),
                revision: self.revision(),
                entity,
            })
            .collect())
    }
    pub fn check_ref(&self, reference: &RevisionRef) -> Result<EntityRef> {
        if reference.document_id != self.id() || reference.revision != self.revision() {
            return Err(DocumentError::Stale);
        }
        check_selection(
            self.mesh(),
            &Selection {
                entities: vec![reference.entity],
            },
        )?;
        Ok(reference.entity)
    }
    pub fn resolve_faces(&self, name: &str) -> Result<Vec<FaceId>> {
        self.state.content.resolve_faces(name)
    }
}

impl Content {
    /// Resolve named faces against this content's selections, outputs and components.
    pub fn resolve_faces(&self, name: &str) -> Result<Vec<FaceId>> {
        resolve(self, name)?
            .entities
            .into_iter()
            .map(|r| match r {
                EntityRef::Face(f) => Ok(f),
                _ => Err(DocumentError::Invalid(
                    "selection is not exclusively faces".into(),
                )),
            })
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChainDeformationSelection {
    pub vertices: String,
    pub params: mesh_model::arap_deform::Params,
}

#[cfg(test)]
mod typed_selection_tests {
    use super::*;

    #[test]
    fn selection_membership_matches_the_full_mesh_reference_set() {
        let operation =
            mesh_model::Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] });
        let plan = mesh_model::plan(&PolyMesh::default(), &operation).unwrap();
        let mut mesh = mesh_model::evaluate_reference(&plan).unwrap();
        let wide = VertexId((1u64 << 53) + 17);
        mesh.vertices.insert(wide, [4.; 3]);
        let known = refs(&mesh);
        let v = EntityRef::Vertex(wide);
        let e = EntityRef::Edge(*mesh.edges.keys().next().unwrap());
        let f = EntityRef::Face(*mesh.faces.keys().next().unwrap());
        let wrong_kind = EntityRef::Face(FaceId(wide.0));
        let missing = EntityRef::Vertex(VertexId(u64::MAX));
        let choices = [v, e, f, wrong_kind, missing];
        let check = |entities: Vec<EntityRef>| {
            let distinct = entities.iter().copied().collect::<BTreeSet<_>>();
            let expected = distinct.len() == entities.len() && distinct.is_subset(&known);
            let selection = Selection { entities };
            let actual = check_selection(&mesh, &selection);
            assert_eq!(actual.is_ok(), expected, "{:?}", selection.entities);
            if !expected {
                assert!(
                    matches!(actual, Err(DocumentError::Invalid(s)) if s == "selection contains duplicate, missing, or wrong-kind IDs")
                );
            }
        };
        check(vec![]);
        check(known.iter().copied().collect());
        check(known.iter().rev().copied().collect());
        for a in choices {
            check(vec![a]);
            for b in choices {
                for c in choices {
                    check(vec![a, b, c]);
                }
            }
        }
    }
}
