//! Bounded, ordered construction programs. Dependencies name prior outputs;
//! numeric IDs are deliberately absent from program targets.
use super::*;
use mesh_model::{Primitive, queries::Query};

pub const MAX_STEPS: usize = 128;
pub const MAX_PARAMETERS: usize = 64;
pub const MAX_EXPR_DEPTH: usize = 16;
pub const MAX_EXPR_NODES: usize = 64;
const VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    pub value: f64,
    pub min: f64,
    pub max: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurveLandmark {
    pub source: [Scalar; 3],
    pub point_index: u32,
    pub pinned: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PoleRouteStep {
    pub endpoints: [[Scalar; 3]; 2],
    pub rotation: u32,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PoleRouteParams {
    pub steps: Vec<PoleRouteStep>,
    pub anchor_tolerance: Scalar,
    pub max_distance: Scalar,
}

/// Bounded deterministic arithmetic expression AST over [`Scalar`] operands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ScalarExpr {
    Add {
        left: Box<Scalar>,
        right: Box<Scalar>,
    },
    Sub {
        left: Box<Scalar>,
        right: Box<Scalar>,
    },
    Mul {
        left: Box<Scalar>,
        right: Box<Scalar>,
    },
    Div {
        numerator: Box<Scalar>,
        denominator: Box<Scalar>,
    },
    Neg {
        value: Box<Scalar>,
    },
    Min {
        left: Box<Scalar>,
        right: Box<Scalar>,
    },
    Max {
        left: Box<Scalar>,
        right: Box<Scalar>,
    },
    Clamp {
        value: Box<Scalar>,
        min: Box<Scalar>,
        max: Box<Scalar>,
    },
}

/// A literal, affine parameter reference, or bounded deterministic arithmetic AST expression.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Scalar {
    Literal(f64),
    Parameter(ParameterRef),
    Expr(ScalarExpr),
}
impl Default for Scalar {
    fn default() -> Self {
        Self::Literal(0.0)
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ParameterRef {
    pub parameter: String,
    #[serde(default = "one")]
    pub scale: f64,
    #[serde(default)]
    pub offset: f64,
}
fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Program {
    pub version: u32,
    pub parameters: BTreeMap<String, Parameter>,
    pub steps: Vec<Step>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProgramState {
    pub definition: Program,
    pub base: PolyMesh,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    pub action: Action,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    PlaneCappedProfile {
        params: Box<mesh_model::plane_capped_profile::Params<Scalar>>,
    },
    SeparableHeightGrid {
        params: Box<mesh_model::separable_height_grid::Params<Scalar>>,
    },
    IndexedSurface {
        params: Box<mesh_model::indexed_surface::Params<Scalar>>,
    },
    SampledSurface {
        params: Box<mesh_model::sampled_surface::Params<Scalar>>,
    },
    ResampleProfile {
        profile: String,
        outer: crate::program_surface_resources::ProfileSampling,
        holes: Vec<crate::program_surface_resources::ProfileHoleSampling>,
    },
    DefineOpenSection {
        points: Vec<[Scalar; 2]>,
    },
    ProfileTransitionResources {
        sections: Vec<crate::program_surface_resources::ResourceTransitionSection>,
        #[serde(default)]
        material: u32,
    },
    PathLoftResources {
        path: String,
        initial_up: [Scalar; 3],
        stations: Vec<crate::program_surface_resources::ResourcePathLoftStation>,
        #[serde(default)]
        material: u32,
    },
    VariableOpenSweepResources {
        path: String,
        initial_up: [Scalar; 3],
        stations: Vec<crate::program_surface_resources::ResourceOpenSweepStation>,
        #[serde(default)]
        topology: mesh_model::rail_surface::SurfaceTopology,
        #[serde(default)]
        material: u32,
    },
    TwoRailSweepResources {
        left_rail: String,
        right_rail: String,
        stations: Vec<[Scalar; 2]>,
        section: String,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::rail_surface::SurfaceTopology::is_triangles"
        )]
        topology: mesh_model::rail_surface::SurfaceTopology,
        #[serde(default)]
        material: u32,
    },
    OpenSectionSweepResources {
        path: String,
        section: String,
        initial_up: [Scalar; 3],
        #[serde(
            default,
            skip_serializing_if = "mesh_model::rail_surface::SurfaceTopology::is_triangles"
        )]
        topology: mesh_model::rail_surface::SurfaceTopology,
        #[serde(default)]
        material: u32,
    },
    DefineClothoid {
        start: [Scalar; 3],
        start_direction: [Scalar; 3],
        normal: [Scalar; 3],
        length: Scalar,
        start_curvature: Scalar,
        end_curvature: Scalar,
        segments: u32,
    },
    DefineCatenary {
        start: [Scalar; 3],
        end: [Scalar; 3],
        gravity_direction: [Scalar; 3],
        length: Scalar,
        segments: u32,
        max_chord_deficit: Scalar,
    },
    DefineArc {
        center: [Scalar; 3],
        normal: [Scalar; 3],
        start_direction: [Scalar; 3],
        radius: Scalar,
        sweep_degrees: Scalar,
        segments_per_quarter: u32,
    },
    DefineHelix {
        radius: Scalar,
        pitch: Scalar,
        turns: Scalar,
        segments_per_turn: u32,
        #[serde(default)]
        left_handed: bool,
        #[serde(default)]
        origin: [Scalar; 3],
    },
    DefinePath {
        points: Vec<[Scalar; 3]>,
    },
    SampleCurvePath {
        curve: String,
    },
    DerivePath {
        path: String,
        edit: crate::program_paths::PathEdit,
    },
    JoinPaths {
        first: String,
        second: String,
    },
    DefineCurve {
        spans: Vec<crate::program_resources::CurveSpan>,
    },
    DefineClosedCurve {
        spans: Vec<crate::program_resources::CurveSpan>,
    },
    DeriveCurve {
        curve: String,
        edit: crate::program_resources::CurveEdit,
    },
    ClosedSweepResources {
        curve: String,
        profile: String,
        initial_up: [Scalar; 3],
        twist_turns: i32,
        #[serde(default)]
        material: u32,
    },
    LoftResources {
        sections: Vec<crate::program_resources::ResourceLoftSection>,
        #[serde(default)]
        material: u32,
    },
    DefineProfile {
        outer: ProfileShape,
        holes: Vec<ProfileHole>,
    },
    SweepPathResources {
        path: String,
        profile: String,
        up: [Scalar; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        endpoint_frames: Option<crate::program_paths::EndpointFrames>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        station_frames: Option<crate::program_paths::StationFrames>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_tangent: Option<[Scalar; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_tangent: Option<[Scalar; 3]>,
        capped: bool,
        material: u32,
    },
    SweepResources {
        #[serde(
            default,
            skip_serializing_if = "mesh_model::multi_sweep::SideVPolicy::is_default"
        )]
        side_v_policy: mesh_model::multi_sweep::SideVPolicy,
        curve: String,
        profile: String,
        spans: Vec<crate::program_resources::SweepShape>,
        up: [Scalar; 3],
        capped: bool,
        #[serde(default)]
        material: u32,
    },
    AppendProfileResource {
        profile: String,
    },
    BranchGraph {
        params: crate::program_plants::BranchGraph,
    },
    ShapedLeaf {
        params: crate::program_plants::ShapedLeaf,
    },
    PlantRosette {
        params: crate::program_plants::PlantRosette,
    },
    BranchNetwork {
        params: crate::program_vegetation::BranchNetwork,
    },
    LeafBlade {
        params: crate::program_vegetation::LeafBlade,
    },
    Frond {
        params: crate::program_vegetation::Frond,
    },
    RootFlare {
        params: crate::program_vegetation::RootFlare,
    },
    WallPath {
        params: crate::program_building::WallPath,
    },
    BuildingRoof {
        params: crate::program_building::BuildingRoof,
    },
    StairFlights {
        params: crate::program_building::StairFlights,
    },
    Stairs {
        params: crate::program_site_modeling::Stairs,
    },
    RetopoDrawQuad {
        points: [[Scalar; 3]; 4],
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
        material: u32,
    },
    DefineComponent {
        selection: crate::components::ComponentSelection,
    },
    GameConnect {
        connect: crate::program_game::Connect,
    },
    MultiSweep {
        params: crate::program_detail::MultiSweep,
    },
    GameSurface {
        surface: crate::program_game::Surface,
        origin: [Scalar; 3],
        material: u32,
    },
    PlaneCut {
        origin: [Scalar; 3],
        normal: [Scalar; 3],
        keep: mesh_model::boolean::CutSide,
        cap: bool,
        cap_material: u32,
        separation: Scalar,
    },
    MechanicalFeature {
        feature: MechanicalFeature,
        origin: [Scalar; 3],
        axis: mesh_model::mechanical::Axis,
        material: u32,
    },
    Body {
        steps: Vec<Step>,
        #[serde(default)]
        outputs: BTreeMap<String, Target>,
    },
    BooleanBody {
        mode: BooleanKind,
        body: String,
        matrix: Box<[[Scalar; 3]; 3]>,
        offset: [Scalar; 3],
        #[serde(default)]
        material: Option<u32>,
    },
    AttributedBooleanBody {
        mode: BooleanKind,
        body: String,
        matrix: Box<[[Scalar; 3]; 3]>,
        offset: [Scalar; 3],
        #[serde(default)]
        material: Option<u32>,
    },
    Loft {
        sections: Vec<LoftSection>,
        material: u32,
    },
    Boolean {
        mode: BooleanKind,
        operand: Box<Action>,
        matrix: Box<[[Scalar; 3]; 3]>,
        offset: [Scalar; 3],
        material: u32,
    },
    Sphere {
        radius: Scalar,
        segments: u32,
        rings: u32,
    },
    Cone {
        radius: Scalar,
        height: Scalar,
        segments: u32,
    },
    Frustum {
        bottom_radius: Scalar,
        top_radius: Scalar,
        height: Scalar,
        segments: u32,
    },
    Torus {
        major_radius: Scalar,
        minor_radius: Scalar,
        segments: u32,
        minor_segments: u32,
    },
    Capsule {
        radius: Scalar,
        cylinder_height: Scalar,
        segments: u32,
        hemisphere_rings: u32,
    },
    AppendProfile {
        outer: ProfileShape,
        holes: Vec<ProfileHole>,
    },
    Profile {
        outer: ProfileShape,
        holes: Vec<ProfileHole>,
    },
    Box {
        size: [Scalar; 3],
    },
    Plane {
        size: [Scalar; 2],
    },
    Cylinder {
        radius: Scalar,
        height: Scalar,
        segments: u32,
    },
    Edit {
        target: Target,
        operation: Edit,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    QuadPatchReplace {
        params: Box<crate::program_subdivision::Patch>,
    },
    BevelQuadChain {
        params: crate::program_curved_modeling::Bevel,
    },
    InsertQuadChainStations {
        params: crate::program_connected_bevel::Stations,
    },
    QuadDetailGraph {
        params: crate::program_quad_detail_graph::ProgramParams,
    },
    QuadProfileGraph {
        graph: Target,
        params: crate::program_quad_profile_graph::ProgramParams,
    },
    QuadProfileNetwork {
        graph: Target,
        params: crate::program_quad_profile_network::ProgramParams,
    },
    QuadProfileNetworkRefined {
        graph: Target,
        params: crate::program_quad_profile_network_refined::ProgramParams,
    },
    QuadProfileNetworkBlended {
        graph: Target,
        params: Box<crate::program_quad_profile_network_blended::ProgramParams>,
    },
    QuadProfileNetworkExtended {
        graph: Target,
        params: Box<crate::program_quad_profile_network_extended::ProgramParams>,
    },
    TerrainCorridor {
        params: crate::program_site_modeling::TerrainCorridor,
    },
    TerrainEarthwork {
        params: crate::program_site_modeling::TerrainEarthwork,
    },
    RetainingWall {
        params: crate::program_site_modeling::RetainingWall,
    },
    TerrainGrade {
        params: crate::program_site_modeling::TerrainGrade,
    },
    TerrainFootprint {
        params: crate::program_site_modeling::TerrainFootprint,
    },
    TerrainNetwork {
        params: crate::program_site_modeling::TerrainNetwork,
    },
    TerrainStrip {
        params: crate::program_detail::TerrainStrip,
    },
    SurfaceProfilePaths {
        params: Box<crate::program_surface_profile_paths::ProgramParams>,
    },
    SurfaceProfilePathsFinished {
        params: Box<crate::program_surface_profile_paths_finished::ProgramParams>,
    },
    SurfaceProfileNetwork {
        graph: Target,
        params: Box<crate::program_surface_profile_network::ProgramParams>,
    },
    QuadProfileNetworkCurved {
        graph: Target,
        params: Box<crate::program_quad_profile_network_curved::ProgramParams>,
    },
    BevelQuadRoute {
        params: crate::program_quad_bevel_route::ProgramParams,
    },
    BevelQuadChainsConnected {
        params: crate::program_controlled_bevel::Corner,
    },
    BevelQuadChainTerminated {
        params: crate::program_connected_bevel::ProgramTerminated,
    },
    BevelQuadChainControlled {
        params: crate::program_controlled_bevel::ProgramControlled,
    },
    BevelQuadCorner {
        params: crate::program_controlled_bevel::Corner,
    },
    InsetPerforatedSurfaceRegion {
        holes: Vec<crate::program_perforated_region_extrude::Hole>,
        params: Box<crate::program_perforated_surface_inset::Params>,
    },
    InsetSurfaceRegion {
        params: crate::program_curved_modeling::Inset,
    },
    InsetCurvedRegion {
        params: crate::program_subdivision::CurvedInset,
    },
    QuadRegionInset {
        params: crate::program_subdivision::RegionInset,
    },
    QuadInsetBand {
        params: crate::program_subdivision::Band,
    },
    SolvedPartialQuadStripRemove {
        params: Box<crate::program_subdivision::SolvedPartialStrip>,
    },
    SolvedQuadStripInsert {
        params: crate::program_support_rows::Insert,
    },
    ProfileQuadRow {
        params: Box<crate::program_support_rows::Profile>,
    },
    EdgePathSweep {
        params: Box<crate::program_edge_path_sweep::Params>,
    },
    SolvedPartialQuadStripInsert {
        params: crate::program_subdivision::SolvedInsert,
    },
    PartialQuadStripInsert {
        params: Box<crate::program_subdivision::PartialStrip>,
    },
    PartialQuadStripRemove {
        params: Box<crate::program_subdivision::PartialStrip>,
    },
    QuadStripRemove {
        max_surface_error: Scalar,
    },
    SurfaceOffsetBand {
        params: crate::program_facial::ProgramBand,
    },
    IrregularQuadFill {
        params: Box<crate::program_facial::Fill>,
    },
    AdaptiveQuadBridge {
        second: Target,
        params: Box<crate::program_quad_connections::Bridge>,
    },
    ProfileJunctionPatch {
        params: Box<mesh_model::profile_junction_patch::Params<Scalar>>,
    },
    DimensionalProfileJunction {
        params: Box<mesh_model::dimensional_profile_junction::Params<Scalar>>,
    },
    BoundaryBlendingRows {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<mesh_model::boundary_blending_rows::Params<Scalar>>,
    },
    BoundaryRowControl {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<mesh_model::boundary_row_control::Params<Scalar>>,
    },
    TangentJunctionPatch {
        params: Box<mesh_model::tangent_junction_patch::Params<Scalar>>,
    },
    GeneratedPolePatch {
        params: Box<mesh_model::generated_pole_patch::Params<Scalar>>,
    },
    ControlledShoulderTransition {
        second: Target,
        #[serde(default)]
        replace_faces: Option<Target>,
        params: Box<mesh_model::controlled_shoulder_transition::Params<Scalar>>,
    },
    GuidedIrregularQuadFill {
        params: Box<crate::program_quad_connections::Fill>,
    },
    RemeshDensity {
        #[serde(default)]
        pins: Option<Target>,
        params: crate::program_facial::ProgramDensity,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    VolumeArap {
        #[serde(default)]
        pins: Option<Target>,
        handles: Vec<crate::program_anatomy::ProgramHandle>,
        params: crate::program_facial::ProgramVolume,
    },
    SurfaceTrace {
        params: crate::program_anatomy::ProgramTrace,
    },
    CurveSculpt {
        #[serde(default)]
        pins: Option<Target>,
        #[serde(default)]
        masks: Vec<crate::program_character::ProgramMask>,
        params: Box<crate::program_anatomy::ProgramCurve>,
    },
    ArapDeform {
        #[serde(default)]
        pins: Option<Target>,
        handles: Vec<crate::program_anatomy::ProgramHandle>,
        params: crate::program_anatomy::Arap,
    },
    SubdivisionDirectionalHandles {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_form_control::Directional<Target, Scalar>>,
    },
    SubdivisionJointFit {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_constrained_form::JointFit<Target, Scalar>>,
    },
    SubdivisionConstrainedFair {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_constrained_form::ConstrainedFair<Target, Scalar>>,
    },
    SubdivisionCurveBrush {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_constrained_form::CurveBrush<Target, Scalar>>,
    },
    SubdivisionContourSpacing {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_constrained_form::ContourSpacing<Target, Scalar>>,
    },
    SubdivisionFrameFit {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_form_control::FrameFit<Target, Scalar>>,
    },
    SubdivisionViewContourFit {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_form_control::ViewContourFit<Target, Scalar>>,
    },
    SubdivisionSurfaceHandles {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_surface_control::Handles<Target, Scalar>>,
    },
    SubdivisionContourFit {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_surface_control::Contour<Target, Scalar>>,
    },
    SubdivisionPatchFit {
        #[serde(default)]
        pins: Option<Target>,
        params: Box<crate::program_surface_control::Patch<Target, Scalar>>,
    },
    SubdivisionPatchFair {
        #[serde(default)]
        pins: Option<Target>,
        params: crate::program_subdivision::Fair,
    },
    SubdivisionCreaseFair {
        #[serde(default)]
        pins: Option<Target>,
        params: crate::program_subdivision::Fair,
    },
    SolvedQuadJunction {
        params: Box<crate::program_anatomy::SolvedJunction>,
    },
    QuadJunction {
        params: Box<crate::program_anatomy::Junction>,
    },
    RetopoStrip {
        params: crate::program_organic::Strip,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    RetopoBridge {
        second: Target,
        params: Box<crate::program_organic::Bridge>,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    RetopoPatch {
        params: Box<crate::program_attached_loft::PatchParams>,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    RemeshTriangles {
        #[serde(default)]
        pins: Option<Target>,
        params: crate::program_organic::Remesh,
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    CharacterShape {
        #[serde(default)]
        seeds: Option<Target>,
        #[serde(default)]
        pins: Option<Target>,
        #[serde(default)]
        masks: Vec<crate::program_character::ProgramMask>,
        params: Box<crate::program_character::Params>,
    },
    QuadPoleRoute {
        params: PoleRouteParams,
    },
    QuadPoleRelocate {
        rotation: u32,
        max_distance: Scalar,
    },
    QuadRotateEdge {
        rotation: u32,
    },
    RetopoExtrudeQuad {
        points: [[Scalar; 3]; 2],
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
    },
    RetopoRelax {
        reference: Box<mesh_model::character_topology::ReferenceSurface>,
        factor: Scalar,
        iterations: u32,
    },
    TaperedProfileBevel {
        reference_face: Target,
        widths: Vec<crate::program_shoulders::ProgramBevelWidth>,
        profile: Vec<[Scalar; 2]>,
    },
    QuadTransitionBridge {
        second: Target,
        first_anchor: [Scalar; 3],
        second_anchor: [Scalar; 3],
        anchor_tolerance: Scalar,
    },
    QuadResampleBoundary {
        seed: Target,
        pins: Target,
        count: u32,
    },
    OffsetSurfaceEdgeLoop {
        side_faces: Target,
        distance: Scalar,
        miter_limit: Scalar,
    },
    VariableProfileBevel {
        reference_face: Target,
        widths: Vec<crate::program_shoulders::ProgramBevelWidth>,
        profile: Vec<[Scalar; 2]>,
    },
    DirectionalQuadShell {
        params: crate::program_directional_shell::Params,
    },
    QuadShell {
        thickness: Scalar,
        placement: mesh_model::variable_shell::ShellPlacement,
        weights: Vec<crate::program_variable_shell::ProgramThicknessWeight>,
    },
    SurfaceMatchedBridge {
        second: Target,
        params: crate::program_shoulders::BridgeParams,
    },
    SurfaceMatchedFill {
        params: Box<crate::program_shoulders::FillParams>,
    },
    BranchSurface {
        second: Target,
        third: Target,
        params: Box<crate::program_shoulders::BranchParams>,
    },
    AttachedChainLoft {
        second: Target,
        params: crate::program_attached_chain_loft::Params,
    },
    AttachedLoft {
        second: Target,
        params: crate::program_attached_loft::Params,
    },
    NonplanarQuadFill {
        params: Box<crate::program_attached_loft::PatchParams>,
    },
    VariableShell {
        thickness: Scalar,
        placement: mesh_model::variable_shell::ShellPlacement,
        weights: Vec<crate::program_variable_shell::ProgramThicknessWeight>,
    },
    AngledProfileBevel {
        reference_face: Target,
        width: Scalar,
        profile: Vec<[Scalar; 2]>,
    },
    CustomProfileBevel {
        reference_face: Target,
        width: Scalar,
        profile: Vec<[Scalar; 2]>,
    },
    GuidedQuadFill {
        corners: Box<[[Scalar; 3]; 4]>,
        anchor_tolerance: Scalar,
        bulge: [Scalar; 3],
        tangents: Box<[[Scalar; 3]; 4]>,
        material: u32,
    },
    ExtrudeAlongCurve {
        params: crate::program_attached_curve::Params,
    },
    OffsetEdgeChain {
        distance: Scalar,
        miter_limit: Scalar,
        endpoints: crate::program_boundary::EndpointTreatment,
    },
    OffsetInternalEdgeLoop {
        side_faces: Target,
        distance: Scalar,
        miter_limit: Scalar,
    },
    ResampleBoundary {
        seed: Target,
        pins: Target,
        count: u32,
    },
    CurvedBridge {
        second: Target,
        first_anchor: [Scalar; 3],
        second_anchor: [Scalar; 3],
        anchor_tolerance: Scalar,
        controls: Box<[[Scalar; 3]; 2]>,
        segments: u32,
        bulge_scale: Scalar,
        twist_radians: Scalar,
    },
    SurfaceWireframe {
        width: Scalar,
        thickness: Scalar,
    },

    OffsetEdgeLoop {
        distance: Scalar,
        miter_limit: Scalar,
    },
    Wireframe {
        width: Scalar,
        thickness: Scalar,
    },
    RoundedBevelVertices {
        width: Scalar,
        segments: u32,
    },
    Spherize {
        center: [Scalar; 3],
        radii: [Scalar; 3],
        strength: Scalar,
    },

    ShrinkFatten {
        distance: Scalar,
        normal_mode: mesh_model::shrink_fatten::NormalMode,
    },
    CircularizeLoop {
        center: [Scalar; 3],
        normal: [Scalar; 3],
        axis: [Scalar; 3],
        radii: [Scalar; 2],
        strength: Scalar,
    },
    FitPatchBoundary {
        points: Vec<[Scalar; 3]>,
        landmarks: Vec<CurveLandmark>,
        pins: Option<Target>,
        strength: Scalar,
        iterations: u32,
        tolerance: Scalar,
    },
    FitLoopCurve {
        points: Vec<[Scalar; 3]>,
        landmarks: Vec<CurveLandmark>,
        strength: Scalar,
    },
    FitEdgeChain {
        points: Vec<[Scalar; 3]>,
        landmarks: Vec<CurveLandmark>,
        strength: Scalar,
        #[serde(default)]
        deformation: Option<ChainDeformationTarget>,
    },
    SpaceLoop {
        pins: Option<Target>,
        strength: Scalar,
    },
    SpinExtrude {
        center: [Scalar; 3],
        axis: [Scalar; 3],
        angle_degrees: Scalar,
        axial_distance: Scalar,
        segments: u32,
    },
    TriangulateFaces {},
    TrianglesToQuads {},
    VertexSlide {
        direction: [Scalar; 3],
        min_dot: f32,
        factor: Scalar,
    },
    RipEdges {
        side_faces: Target,
        offset: [Scalar; 3],
    },
    RipVertices {
        side_faces: Target,
        offset: [Scalar; 3],
    },
    DissolveVertices {},
    DissolveEdgesRegion {},
    DissolveFaces {},
    KnifeSurfacePath {
        points: Vec<[Scalar; 3]>,
    },
    CutSurfaceLoop {
        points: Vec<[Scalar; 3]>,
    },
    KnifePath {
        points: Vec<[Scalar; 3]>,
    },
    KnifeVertexPath {
        points: Vec<[Scalar; 3]>,
    },
    ConnectVertexPath {
        vertices: Vec<Target>,
    },
    SubdivideFaces {
        segments: u32,
    },
    SubdivideSurfaceFaces {
        segments: u32,
    },
    InsetFacesIndividual {
        distance: Scalar,
    },
    ExtrudeFacesIndividual {
        distance: Scalar,
        scale: Scalar,
    },
    SplitSurfaceEdges {
        fractions: Vec<Scalar>,
    },
    SplitEdges {
        fractions: Vec<Scalar>,
    },
    MergeVertices {
        target: crate::program_mesh_edit::MergeTarget,
    },
    CollapseEdgeTo {
        target: crate::program_mesh_edit::MergeTarget,
        max_displacement: Scalar,
    },
    RotateTriangleEdge {
        max_deviation: Scalar,
        max_normal_angle_degrees: Scalar,
    },
    BevelVertices {
        width: Scalar,
        segments: u32,
    },
    ExtrudeEdges {
        offset: [Scalar; 3],
        segments: u32,
    },
    ExtrudeNormalRegion {
        params: crate::program_mesh_edit::ExtrudeNormalRegion,
    },
    ExtrudeCurvedRegion {
        params: crate::program_mesh_edit::ExtrudeCurvedRegion,
    },
    ExtrudePerforatedRegion {
        holes: Vec<crate::program_perforated_region_extrude::Hole>,
        params: Box<crate::program_mesh_edit::ExtrudeCurvedRegion>,
    },
    ExtrudeRegionTransform {
        params: crate::program_mesh_edit::ExtrudeRegionTransform,
    },
    Game {
        edit: Box<crate::program_game::Edit>,
    },
    FaceFeature {
        feature: Box<MechanicalFeature>,
        anchor: [Scalar; 3],
        tangent: [Scalar; 3],
        offset: [Scalar; 3],
        material: u32,
    },
    PrismaticFillet {
        width: Scalar,
        segments: u32,
    },
    FilletEdges {
        radius: Scalar,
        segments: u32,
    },
    InsetRegion {
        distance: Scalar,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::RegionAttributePolicy::is_legacy"
        )]
        attribute_policy: mesh_model::RegionAttributePolicy,
    },
    ExtrudeRegion {
        distance: Scalar,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::RegionAttributePolicy::is_legacy"
        )]
        attribute_policy: mesh_model::RegionAttributePolicy,
    },
    FilletNetwork {
        radius: Scalar,
        segments: u32,
    },
    ProfileOffsetMiter {
        distance: Scalar,
    },
    ProfileOffsetJoined {
        params: crate::program_planar_offset::ProfileOffsetJoinedParams,
    },
    ProfileOffsetBand {
        params: crate::program_planar_offset::ProfileOffsetBandParams,
    },
    ProfileOffset {
        distance: Scalar,
    },
    ProfileExtrudeDraft {
        params: crate::program_profile_solid::ProfileExtrudeDraftParams,
    },
    ProfileExtrudeStepped {
        params: crate::program_profile_solid::ProfileExtrudeSteppedParams,
    },
    ProfileHollow {
        params: crate::program_profile_solid::ProfileHollowParams,
    },
    HollowExtrude {
        height: Scalar,
        wall: Scalar,
        floor: Scalar,
    },
    ClosedSweep {
        path: Vec<[Scalar; 3]>,
        initial_up: [Scalar; 3],
        twist_degrees: Scalar,
    },
    ChamferNetwork {
        width: Scalar,
    },
    Deform {
        deformation: Deformation,
    },
    Mirror {
        origin: [Scalar; 3],
        normal: [Scalar; 3],
        keep_original: bool,
    },
    PlaneTrim {
        params: Box<crate::program_plane_trim::Params>,
    },
    PartingCut {
        params: Box<crate::program_parting_cut::Params>,
    },
    ExtrudeSection {
        params: Box<crate::program_section_extrude::Params>,
    },
    StitchBoundaryLoops {
        moving: Target,
        params: Box<crate::program_stitch_boundary_loops::Params>,
    },
    CapBoundaryRegion {
        holes: Vec<crate::program_cap_boundary_region::Hole>,
        params: Box<mesh_model::cap_boundary_region::Params>,
    },
    MirrorWeld {
        seam: Target,
        params: Box<crate::program_mirror_weld::Params>,
    },
    CopyFaceRegion {
        offset: [Scalar; 3],
    },
    LinearArray {
        offset: [Scalar; 3],
        count: u32,
    },
    RadialArray {
        axis_origin: [Scalar; 3],
        axis_direction: [Scalar; 3],
        step_degrees: Scalar,
        count: u32,
    },
    ClosedPathFeature {
        params: Box<crate::program_features::ClosedPathFeature>,
    },
    EdgeFlange {
        edge: Box<Target>,
        params: Box<crate::program_features::EdgeFlange>,
    },
    FeaturePattern {
        params: Box<crate::program_features::FeaturePattern>,
    },
    RaisedProfile {
        params: Box<crate::program_pockets::RaisedProfile>,
    },
    PocketFinish {
        params: Box<crate::program_pockets::PocketFinish>,
    },
    PathFeature {
        params: Box<crate::program_pockets::PathFeature>,
    },
    ProfilePocket {
        params: Box<crate::program_pockets::ProfilePocket>,
    },
    IntegratedPanelSeat {
        params: Box<crate::program_pockets::IntegratedPanelSeat>,
    },
    PanelSeat {
        params: Box<crate::program_detail::PanelSeat>,
    },
    FittedPanel {
        target_selection: String,
        params: Box<crate::program_detail::FittedPanel>,
    },
    ShellFinish {
        params: crate::program_detail::ShellFinish,
    },
    ShellHoledSheet {
        params: crate::program_detail::ShellFinish,
    },
    SurfaceAttach {
        target_selection: String,
        params: Box<crate::program_detail::SurfaceAttach>,
    },
    CurveRepeat {
        params: Box<crate::program_detail::CurveRepeat>,
    },
    PathRepeatResource {
        path: String,
        params: Box<crate::program_resources::CurveRepeatResource>,
    },
    PathDeformResource {
        path: String,
        params: Box<crate::program_paths::PathDeformResource>,
    },
    CurveRepeatResource {
        curve: String,
        params: Box<crate::program_resources::CurveRepeatResource>,
    },
    Subdivide {},
    SubdivideSemiSharp {
        decay: Scalar,
    },
    OpeningRim {
        hole: String,
        width: Scalar,
        segments: u32,
        profile: mesh_model::opening_rim::Profile,
    },
    ShapedOpeningRim {
        hole: String,
        width: Scalar,
        segments: u32,
        profile: mesh_model::opening_rim::Profile,
        corners: mesh_model::opening_rim::Corners,
    },
    EditedOpeningRim {
        hole: String,
        width: Scalar,
        segments: u32,
        profile: mesh_model::opening_rim::Profile,
        corners: mesh_model::opening_rim::Corners,
    },
    PrismaticBevel {
        width: Scalar,
        segments: u32,
        #[serde(
            default,
            skip_serializing_if = "mesh_model::BevelAttributePolicy::is_legacy"
        )]
        attribute_policy: mesh_model::BevelAttributePolicy,
    },
    ConnectedBevel {
        width: Scalar,
    },
    RoundedBevel {
        width: Scalar,
        segments: u32,
    },
    LocalBevel {
        width: Scalar,
        segments: u32,
    },
    SurfaceRegion {
        inset: Scalar,
        depth: Scalar,
    },
    SurfaceCut {
        path: Vec<[Scalar; 3]>,
        direction: [Scalar; 3],
        max_distance: Scalar,
    },
    ConformSurface {
        target_selection: String,
        projection: ConformProjection,
        max_distance: Scalar,
        offset: Scalar,
        miss: mesh_model::conform::MissPolicy,
        normal_policy: mesh_model::conform::NormalPolicy,
        ambiguity: mesh_model::conform::AmbiguityPolicy,
    },
    Conform {
        target_selection: String,
        projection: ConformProjection,
        max_distance: Scalar,
        offset: Scalar,
        miss: mesh_model::conform::MissPolicy,
    },
    LoopCut {
        factor: Scalar,
    },
    EdgeSlide {
        direction: [Scalar; 3],
        min_dot: f32,
        factor: Scalar,
    },
    CurvedLoopCutReprofile {
        factor: Scalar,
    },
    CurvedEdgeSlide {
        direction: [Scalar; 3],
        min_dot: f32,
        factor: Scalar,
    },
    DissolveEdges {},
    BevelProfile {
        width: Scalar,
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
        path: Vec<[Scalar; 3]>,
        initial_up: [Scalar; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_tangent: Option<[Scalar; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_tangent: Option<[Scalar; 3]>,
        twist_degrees: Scalar,
    },
    Revolve {
        axis_origin: [Scalar; 3],
        axis_direction: [Scalar; 3],
        angle_degrees: Scalar,
        segments: u32,
    },
    ExtrudeProfile {
        height: Scalar,
    },
    Inset {
        distance: Scalar,
    },
    Extrude {
        offset: [Scalar; 3],
    },
    Bevel {
        width: Scalar,
    },
    BevelEdges {
        width: Scalar,
    },
    SetMaterial {
        material: u32,
    },
    SetEdgeAttributes {
        seam: bool,
        crease: Scalar,
    },
    SetCornerUvs {
        uvs: Vec<[f32; 2]>,
    },
    Transform {
        matrix: Box<[[Scalar; 3]; 3]>,
        offset: [Scalar; 3],
    },
    DeleteFaces {},
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProfileShape {
    Superellipse {
        center: [Scalar; 2],
        width: Scalar,
        height: Scalar,
        exponent: Scalar,
        segments: u32,
    },
    RoundedRectangle {
        center: [Scalar; 2],
        size: [Scalar; 2],
        radius: Scalar,
        segments: u32,
    },
    Slot {
        center: [Scalar; 2],
        length: Scalar,
        width: Scalar,
        segments: u32,
    },
    RegularPolygon {
        center: [Scalar; 2],
        radius: Scalar,
        sides: u32,
        rotation_degrees: Scalar,
    },
    Rectangle {
        center: [Scalar; 2],
        size: [Scalar; 2],
    },
    Circle {
        center: [Scalar; 2],
        radius: Scalar,
        segments: u32,
    },
    Polygon {
        points: Vec<[Scalar; 2]>,
    },
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProfileHole {
    pub name: String,
    pub shape: ProfileShape,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LoftSection {
    pub outer: ProfileShape,
    pub holes: Vec<ProfileHole>,
    pub origin: [Scalar; 3],
    pub axis_u: [Scalar; 3],
    pub axis_v: [Scalar; 3],
    #[serde(default)]
    pub seam_offsets: Vec<u32>,
}
impl LoftSection {
    fn compile(&self, p: &Program) -> Result<mesh_model::LoftSection> {
        if self.holes.len() > 16 {
            return Err(failure(None, "loft section exceeds 16 hole budget"));
        }
        Ok(mesh_model::LoftSection {
            profile: mesh_model::Profile {
                outer: self.outer.compile(p)?,
                holes: self
                    .holes
                    .iter()
                    .map(|h| {
                        Ok(mesh_model::ProfileHole {
                            name: h.name.clone(),
                            shape: h.shape.compile(p)?,
                        })
                    })
                    .collect::<Result<_>>()?,
            },
            origin: values(&self.origin, p)?,
            axis_u: values(&self.axis_u, p)?,
            axis_v: values(&self.axis_v, p)?,
            seam_offsets: self.seam_offsets.clone(),
        })
    }
}
/// Axial mechanical features with bounded parameter references.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MechanicalFeature {
    Counterbore {
        bore_radius: Scalar,
        head_radius: Scalar,
        depth: Scalar,
        head_depth: Scalar,
        segments: u32,
    },
    Countersink {
        bore_radius: Scalar,
        head_radius: Scalar,
        depth: Scalar,
        sink_depth: Scalar,
        segments: u32,
    },
    HollowBoss {
        outer_radius: Scalar,
        bore_radius: Scalar,
        height: Scalar,
        floor: Scalar,
        segments: u32,
    },
}
impl MechanicalFeature {
    fn compile(&self, p: &Program) -> Result<mesh_model::mechanical::MechanicalFeature> {
        use mesh_model::mechanical::MechanicalFeature as M;
        let feature = match self {
            Self::Counterbore {
                bore_radius,
                head_radius,
                depth,
                head_depth,
                segments,
            } => M::Counterbore {
                bore_radius: bore_radius.evaluate(p)?,
                head_radius: head_radius.evaluate(p)?,
                depth: depth.evaluate(p)?,
                head_depth: head_depth.evaluate(p)?,
                segments: *segments,
            },
            Self::Countersink {
                bore_radius,
                head_radius,
                depth,
                sink_depth,
                segments,
            } => M::Countersink {
                bore_radius: bore_radius.evaluate(p)?,
                head_radius: head_radius.evaluate(p)?,
                depth: depth.evaluate(p)?,
                sink_depth: sink_depth.evaluate(p)?,
                segments: *segments,
            },
            Self::HollowBoss {
                outer_radius,
                bore_radius,
                height,
                floor,
                segments,
            } => M::HollowBoss {
                outer_radius: outer_radius.evaluate(p)?,
                bore_radius: bore_radius.evaluate(p)?,
                height: height.evaluate(p)?,
                floor: floor.evaluate(p)?,
                segments: *segments,
            },
        };
        model(mesh_model::mechanical::validate_feature(&feature))?;
        Ok(feature)
    }
}
// Constructor input compilation is separate from execution: native program
// validation checks expressions without rebuilding scratch Boolean operands.
enum Constructor {
    Mechanical(Operation),
    Primitive(Primitive),
    Loft {
        sections: Vec<mesh_model::LoftSection>,
        material: u32,
    },
    Boolean {
        mode: BooleanKind,
        primitive: Primitive,
        matrix: [[f32; 3]; 3],
        offset: [f32; 3],
        material: u32,
    },
}
impl Constructor {
    fn operation(self) -> Result<Operation> {
        Ok(match self {
            Self::Mechanical(operation) => operation,
            Self::Primitive(p) => Operation::Primitive(p),
            Self::Loft { sections, material } => Operation::Loft { sections, material },
            Self::Boolean {
                mode,
                primitive,
                matrix,
                offset,
                material,
            } => {
                let plan = model(mesh_model::plan(
                    &PolyMesh::default(),
                    &Operation::Primitive(primitive),
                ))?;
                let mut operand = model(mesh_model::evaluate_reference(&plan))?;
                let transform = Operation::Transform {
                    vertices: operand.vertices.keys().copied().collect(),
                    matrix,
                    offset,
                };
                operand = model(mesh_model::evaluate_reference(&model(mesh_model::plan(
                    &operand, &transform,
                ))?))?;
                for face in operand.faces.values_mut() {
                    face.material = material;
                }
                Operation::Boolean {
                    kind: mode,
                    operand: Box::new(operand),
                }
            }
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ConformProjection {
    Nearest,
    Directional { direction: [Scalar; 3] },
}
impl ConformProjection {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::conform::Projection> {
        Ok(match self {
            Self::Nearest => mesh_model::conform::Projection::Nearest,
            Self::Directional { direction } => mesh_model::conform::Projection::Directional {
                direction: values(direction, p)?,
            },
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Deformation {
    Lattice {
        min: [Scalar; 3],
        max: [Scalar; 3],
        resolution: [u32; 3],
        control_points: Vec<[Scalar; 3]>,
        outside: mesh_model::deform::LatticeOutside,
    },
    Bend {
        origin: [Scalar; 3],
        length: Scalar,
        angle_degrees: Scalar,
    },
    Twist {
        origin: [Scalar; 3],
        length: Scalar,
        angle_degrees: Scalar,
    },
    Taper {
        origin: [Scalar; 3],
        length: Scalar,
        factor: Scalar,
    },
}
impl Deformation {
    fn compile(&self, p: &Program) -> Result<mesh_model::deform::Deformation> {
        use mesh_model::deform::Deformation as D;
        Ok(match self {
            Self::Lattice {
                min,
                max,
                resolution,
                control_points,
                outside,
            } => D::Lattice {
                min: values(min, p)?,
                max: values(max, p)?,
                resolution: *resolution,
                control_points: control_points
                    .iter()
                    .map(|v| values(v, p))
                    .collect::<Result<_>>()?,
                outside: *outside,
            },
            Self::Bend {
                origin,
                length,
                angle_degrees,
            } => D::Bend {
                origin: values(origin, p)?,
                length: length.evaluate(p)?,
                angle_degrees: angle_degrees.evaluate(p)?,
            },
            Self::Twist {
                origin,
                length,
                angle_degrees,
            } => D::Twist {
                origin: values(origin, p)?,
                length: length.evaluate(p)?,
                angle_degrees: angle_degrees.evaluate(p)?,
            },
            Self::Taper {
                origin,
                length,
                factor,
            } => D::Taper {
                origin: values(origin, p)?,
                length: length.evaluate(p)?,
                factor: factor.evaluate(p)?,
            },
        })
    }
}
impl ProfileShape {
    pub(crate) fn compile(&self, p: &Program) -> Result<mesh_model::profile::ProfileShape> {
        use mesh_model::profile::ProfileShape as Shape;
        Ok(match self {
            Self::Superellipse {
                center,
                width,
                height,
                exponent,
                segments,
            } => Shape::Superellipse {
                center: [center[0].evaluate_f64(p)?, center[1].evaluate_f64(p)?],
                width: width.evaluate_f64(p)?,
                height: height.evaluate_f64(p)?,
                exponent: exponent.evaluate_f64(p)?,
                segments: *segments,
            },
            Self::RoundedRectangle {
                center,
                size,
                radius,
                segments,
            } => Shape::RoundedRectangle {
                center: values(center, p)?,
                size: values(size, p)?,
                radius: radius.evaluate(p)?,
                segments: *segments,
            },
            Self::Slot {
                center,
                length,
                width,
                segments,
            } => Shape::Slot {
                center: values(center, p)?,
                length: length.evaluate(p)?,
                width: width.evaluate(p)?,
                segments: *segments,
            },
            Self::RegularPolygon {
                center,
                radius,
                sides,
                rotation_degrees,
            } => Shape::RegularPolygon {
                center: values(center, p)?,
                radius: radius.evaluate(p)?,
                sides: *sides,
                rotation_degrees: rotation_degrees.evaluate(p)?,
            },
            Self::Rectangle { center, size } => Shape::Rectangle {
                center: values(center, p)?,
                size: values(size, p)?,
            },
            Self::Circle {
                center,
                radius,
                segments,
            } => Shape::Circle {
                center: values(center, p)?,
                radius: radius.evaluate(p)?,
                segments: *segments,
            },
            Self::Polygon { points } => {
                if !(3..=64).contains(&points.len()) {
                    return Err(failure(None, "profile polygons require 3..64 points"));
                }
                Shape::Polygon {
                    points: points.iter().map(|v| values(v, p)).collect::<Result<_>>()?,
                }
            }
        })
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub source: Source,
    pub entity_kind: EntityKind,
    pub min_count: usize,
    pub max_count: usize,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Source {
    Named {
        name: String,
    },
    BoundaryEdges {
        target: Box<Target>,
    },
    AdjacentFaces {
        target: Box<Target>,
        hops: u8,
    },
    Edges {
        target: Box<Target>,
    },
    Vertices {
        target: Box<Target>,
    },
    Union {
        targets: Vec<Target>,
    },
    Intersection {
        targets: Vec<Target>,
    },
    Difference {
        target: Box<Target>,
        exclude: Box<Target>,
    },
    Component {
        name: String,
    },
    Output {
        step: String,
        role: String,
    },
    Query {
        query: Query,
    },
    /// All edges on the selected logical polygons, deduplicated by stable ID.
    FaceEdges {
        query: Query,
    },
    /// All vertices on the selected logical polygons, deduplicated by stable ID.
    FaceVertices {
        query: Query,
    },
}

pub(super) fn failure(step: Option<&str>, condition: impl Into<String>) -> DocumentError {
    DocumentError::Program {
        step: step.map(str::to_owned),
        condition: condition.into(),
        candidates: vec![],
        candidate_count: 0,
        source: None,
    }
}
pub(super) fn step_failure(step: &str, source: DocumentError) -> DocumentError {
    if matches!(source, DocumentError::Program { .. }) {
        return source;
    }
    DocumentError::Program {
        step: Some(step.into()),
        condition: "step_execution_failed".into(),
        candidates: vec![],
        candidate_count: 0,
        source: Some(Box::new(source)),
    }
}
fn name_valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
impl Scalar {
    pub fn literal(value: f64) -> Self {
        Self::Literal(value)
    }

    pub fn param(name: impl Into<String>) -> Self {
        Self::Parameter(ParameterRef {
            parameter: name.into(),
            scale: 1.0,
            offset: 0.0,
        })
    }

    #[allow(clippy::should_implement_trait)]
    pub fn add(left: Scalar, right: Scalar) -> Self {
        Self::Expr(ScalarExpr::Add {
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    #[allow(clippy::should_implement_trait)]
    pub fn sub(left: Scalar, right: Scalar) -> Self {
        Self::Expr(ScalarExpr::Sub {
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    #[allow(clippy::should_implement_trait)]
    pub fn mul(left: Scalar, right: Scalar) -> Self {
        Self::Expr(ScalarExpr::Mul {
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    #[allow(clippy::should_implement_trait)]
    pub fn div(numerator: Scalar, denominator: Scalar) -> Self {
        Self::Expr(ScalarExpr::Div {
            numerator: Box::new(numerator),
            denominator: Box::new(denominator),
        })
    }

    #[allow(clippy::should_implement_trait)]
    pub fn neg(value: Scalar) -> Self {
        Self::Expr(ScalarExpr::Neg {
            value: Box::new(value),
        })
    }

    pub fn min(left: Scalar, right: Scalar) -> Self {
        Self::Expr(ScalarExpr::Min {
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    pub fn max(left: Scalar, right: Scalar) -> Self {
        Self::Expr(ScalarExpr::Max {
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    pub fn clamp(value: Scalar, min: Scalar, max: Scalar) -> Self {
        Self::Expr(ScalarExpr::Clamp {
            value: Box::new(value),
            min: Box::new(min),
            max: Box::new(max),
        })
    }

    /// Validates expression AST depth (`<= MAX_EXPR_DEPTH`) and node budget (`<= MAX_EXPR_NODES`).
    pub fn validate_ast(&self) -> Result<usize> {
        let mut nodes = 0usize;
        self.validate_ast_inner(1, &mut nodes)?;
        Ok(nodes)
    }

    fn validate_ast_inner(&self, depth: usize, nodes: &mut usize) -> Result<()> {
        if depth > MAX_EXPR_DEPTH {
            return Err(failure(
                None,
                format!("scalar expression exceeds maximum depth {MAX_EXPR_DEPTH}"),
            ));
        }
        *nodes += 1;
        if *nodes > MAX_EXPR_NODES {
            return Err(failure(
                None,
                format!("scalar expression exceeds maximum node budget {MAX_EXPR_NODES}"),
            ));
        }
        match self {
            Scalar::Literal(v) => {
                if !v.is_finite() {
                    return Err(failure(None, "scalar literal must be finite"));
                }
            }
            Scalar::Parameter(r) => {
                if !r.scale.is_finite() || !r.offset.is_finite() {
                    return Err(failure(
                        None,
                        "parameter reference scale and offset must be finite",
                    ));
                }
            }
            Scalar::Expr(expr) => match expr {
                ScalarExpr::Add { left, right }
                | ScalarExpr::Sub { left, right }
                | ScalarExpr::Mul { left, right }
                | ScalarExpr::Min { left, right }
                | ScalarExpr::Max { left, right } => {
                    left.validate_ast_inner(depth + 1, nodes)?;
                    right.validate_ast_inner(depth + 1, nodes)?;
                }
                ScalarExpr::Div {
                    numerator,
                    denominator,
                } => {
                    numerator.validate_ast_inner(depth + 1, nodes)?;
                    denominator.validate_ast_inner(depth + 1, nodes)?;
                }
                ScalarExpr::Neg { value } => {
                    value.validate_ast_inner(depth + 1, nodes)?;
                }
                ScalarExpr::Clamp { value, min, max } => {
                    value.validate_ast_inner(depth + 1, nodes)?;
                    min.validate_ast_inner(depth + 1, nodes)?;
                    max.validate_ast_inner(depth + 1, nodes)?;
                }
            },
        }
        Ok(())
    }

    /// Collects all referenced parameter names in deterministic sorted order.
    pub fn dependencies(&self) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        self.collect_dependencies(&mut out);
        out
    }

    fn collect_dependencies(&self, out: &mut BTreeSet<String>) {
        match self {
            Scalar::Literal(_) => {}
            Scalar::Parameter(r) => {
                out.insert(r.parameter.clone());
            }
            Scalar::Expr(expr) => match expr {
                ScalarExpr::Add { left, right }
                | ScalarExpr::Sub { left, right }
                | ScalarExpr::Mul { left, right }
                | ScalarExpr::Min { left, right }
                | ScalarExpr::Max { left, right } => {
                    left.collect_dependencies(out);
                    right.collect_dependencies(out);
                }
                ScalarExpr::Div {
                    numerator,
                    denominator,
                } => {
                    numerator.collect_dependencies(out);
                    denominator.collect_dependencies(out);
                }
                ScalarExpr::Neg { value } => value.collect_dependencies(out),
                ScalarExpr::Clamp { value, min, max } => {
                    value.collect_dependencies(out);
                    min.collect_dependencies(out);
                    max.collect_dependencies(out);
                }
            },
        }
    }

    fn eval_with_lookup<F>(&self, lookup: &F) -> Result<f64>
    where
        F: Fn(&str) -> Result<f64>,
    {
        self.validate_ast()?;
        self.eval_inner(lookup)
    }

    fn eval_inner<F>(&self, lookup: &F) -> Result<f64>
    where
        F: Fn(&str) -> Result<f64>,
    {
        let value = match self {
            Scalar::Literal(v) => *v,
            Scalar::Parameter(r) => lookup(&r.parameter)? * r.scale + r.offset,
            Scalar::Expr(expr) => match expr {
                ScalarExpr::Add { left, right } => {
                    left.eval_inner(lookup)? + right.eval_inner(lookup)?
                }
                ScalarExpr::Sub { left, right } => {
                    left.eval_inner(lookup)? - right.eval_inner(lookup)?
                }
                ScalarExpr::Mul { left, right } => {
                    left.eval_inner(lookup)? * right.eval_inner(lookup)?
                }
                ScalarExpr::Div {
                    numerator,
                    denominator,
                } => {
                    let num = numerator.eval_inner(lookup)?;
                    let den = denominator.eval_inner(lookup)?;
                    if !den.is_finite() || den.abs() <= 1e-12 {
                        return Err(failure(None, "division by zero in scalar expression"));
                    }
                    num / den
                }
                ScalarExpr::Neg { value } => -value.eval_inner(lookup)?,
                ScalarExpr::Min { left, right } => {
                    left.eval_inner(lookup)?.min(right.eval_inner(lookup)?)
                }
                ScalarExpr::Max { left, right } => {
                    left.eval_inner(lookup)?.max(right.eval_inner(lookup)?)
                }
                ScalarExpr::Clamp { value, min, max } => {
                    let v = value.eval_inner(lookup)?;
                    let lo = min.eval_inner(lookup)?;
                    let hi = max.eval_inner(lookup)?;
                    if lo > hi {
                        return Err(failure(None, "clamp expression requires min <= max"));
                    }
                    v.clamp(lo, hi)
                }
            },
        };
        if !value.is_finite() {
            return Err(failure(None, "parameter expression is nonfinite"));
        }
        Ok(value)
    }

    /// Evaluates this scalar expression against an explicit parameter value map.
    pub fn eval(&self, params: &BTreeMap<String, f64>) -> Result<f64> {
        self.eval_with_lookup(&|name| {
            let v = params
                .get(name)
                .copied()
                .ok_or_else(|| failure(None, format!("unknown parameter: {name}")))?;
            if !v.is_finite() {
                return Err(failure(None, format!("parameter {name} is nonfinite")));
            }
            Ok(v)
        })
    }

    fn resolve_value(&self, p: &Program) -> Result<f64> {
        self.eval_with_lookup(&|name| {
            p.parameters
                .get(name)
                .map(|param| param.value)
                .ok_or_else(|| failure(None, format!("unknown parameter: {name}")))
        })
    }
    pub(crate) fn evaluate_f64(&self, p: &Program) -> Result<f64> {
        let v = self.resolve_value(p)?;
        if !v.is_finite() {
            return Err(failure(None, "parameter expression is nonfinite"));
        }
        Ok(v)
    }
    pub(crate) fn evaluate(&self, p: &Program) -> Result<f32> {
        let v = self.resolve_value(p)?;
        let f = v as f32;
        if !v.is_finite() || !f.is_finite() || (v != 0.0 && f == 0.0) {
            return Err(failure(
                None,
                "parameter expression is nonfinite or outside f32 range",
            ));
        }
        Ok(f)
    }
}
pub(crate) fn values<const N: usize>(v: &[Scalar; N], p: &Program) -> Result<[f32; N]> {
    let mut result = [0.; N];
    for i in 0..N {
        result[i] = v[i].evaluate(p)?;
    }
    Ok(result)
}
impl Edit {
    fn reference_face_target(&self) -> Option<&Target> {
        match self {
            Self::CustomProfileBevel { reference_face, .. }
            | Self::AngledProfileBevel { reference_face, .. }
            | Self::VariableProfileBevel { reference_face, .. }
            | Self::TaperedProfileBevel { reference_face, .. } => Some(reference_face),
            _ => None,
        }
    }
    fn seed_target(&self) -> Option<&Target> {
        match self {
            Self::ResampleBoundary { seed, .. } | Self::QuadResampleBoundary { seed, .. } => {
                Some(seed)
            }
            _ => None,
        }
    }
    fn bridge_target(&self) -> Option<&Target> {
        match self {
            Self::ControlledShoulderTransition { second, .. }
            | Self::AdaptiveQuadBridge { second, .. }
            | Self::RetopoBridge { second, .. }
            | Self::QuadTransitionBridge { second, .. }
            | Self::CurvedBridge { second, .. }
            | Self::AttachedLoft { second, .. }
            | Self::AttachedChainLoft { second, .. }
            | Self::SurfaceMatchedBridge { second, .. }
            | Self::BranchSurface { second, .. } => Some(second),
            _ => None,
        }
    }
    fn third_target(&self) -> Option<&Target> {
        match self {
            Self::BranchSurface { third, .. } => Some(third),
            _ => None,
        }
    }
    fn pin_target(&self) -> Option<&Target> {
        match self {
            Self::BoundaryBlendingRows { pins, .. }
            | Self::BoundaryRowControl { pins, .. }
            | Self::SpaceLoop { pins, .. }
            | Self::RemeshTriangles { pins, .. }
            | Self::FitPatchBoundary { pins, .. }
            | Self::SubdivisionDirectionalHandles { pins, .. }
            | Self::SubdivisionJointFit { pins, .. }
            | Self::SubdivisionConstrainedFair { pins, .. }
            | Self::SubdivisionCurveBrush { pins, .. }
            | Self::SubdivisionContourSpacing { pins, .. }
            | Self::SubdivisionFrameFit { pins, .. }
            | Self::SubdivisionViewContourFit { pins, .. }
            | Self::SubdivisionSurfaceHandles { pins, .. }
            | Self::SubdivisionContourFit { pins, .. }
            | Self::SubdivisionPatchFit { pins, .. }
            | Self::SubdivisionCreaseFair { pins, .. }
            | Self::SubdivisionPatchFair { pins, .. } => pins.as_ref(),
            Self::ResampleBoundary { pins, .. } | Self::QuadResampleBoundary { pins, .. } => {
                Some(pins)
            }
            _ => None,
        }
    }
    fn rip_target(&self) -> Option<&Target> {
        match self {
            Self::OffsetSurfaceEdgeLoop { side_faces, .. }
            | Self::OffsetInternalEdgeLoop { side_faces, .. }
            | Self::RipEdges { side_faces, .. }
            | Self::RipVertices { side_faces, .. } => Some(side_faces),
            _ => None,
        }
    }
    fn merge_target(&self) -> Option<&Target> {
        match self {
            Self::MergeVertices {
                target: crate::program_mesh_edit::MergeTarget::Vertex { target },
            }
            | Self::CollapseEdgeTo {
                target: crate::program_mesh_edit::MergeTarget::Vertex { target },
                ..
            } => Some(target),
            _ => None,
        }
    }
    fn exit_target(&self) -> Option<&Target> {
        match self {
            Self::FeaturePattern { params } => params.exit(),
            Self::ProfilePocket { params } => params.exit(),
            Self::IntegratedPanelSeat { params } => Some(&params.exit),
            _ => None,
        }
    }
    pub(crate) fn compile(&self, p: &Program) -> Result<SelectionOperation> {
        Ok(match self {
            Self::QuadPatchReplace { params } => SelectionOperation::QuadPatchReplace {
                params: Box::new(params.compile(p)?),
            },
            Self::InsertQuadChainStations { params } => {
                SelectionOperation::InsertQuadChainStations {
                    params: params.compile(p)?,
                }
            }
            Self::QuadDetailGraph { params } => SelectionOperation::QuadDetailGraph {
                params: crate::program_quad_detail_graph::compile(params, p)?,
            },
            Self::QuadProfileGraph { params, .. } => SelectionOperation::QuadProfileGraph {
                graph: String::new(),
                params: crate::program_quad_profile_graph::compile(params, p)?,
            },
            Self::QuadProfileNetworkBlended { params, .. } => {
                SelectionOperation::QuadProfileNetworkBlended {
                    graph: String::new(),
                    params: crate::program_quad_profile_network_blended::compile(params, p)?,
                }
            }
            Self::QuadProfileNetworkExtended { params, .. } => {
                SelectionOperation::QuadProfileNetworkExtended {
                    graph: String::new(),
                    params: crate::program_quad_profile_network_extended::compile(params, p)?,
                }
            }
            Self::TerrainCorridor { params } => SelectionOperation::TerrainCorridor {
                params: params.compile(p)?,
            },
            Self::TerrainEarthwork { params } => SelectionOperation::TerrainEarthwork {
                params: params.compile(p)?,
            },
            Self::RetainingWall { params } => SelectionOperation::RetainingWall {
                params: params.compile(p)?,
            },
            Self::TerrainGrade { params } => SelectionOperation::TerrainGrade {
                params: params.compile(p)?,
            },
            Self::TerrainFootprint { params } => SelectionOperation::TerrainFootprint {
                params: params.compile(p)?,
            },
            Self::TerrainNetwork { params } => SelectionOperation::TerrainNetwork {
                params: params.compile(p)?,
            },
            Self::TerrainStrip { params } => SelectionOperation::TerrainStrip {
                params: params.compile(p)?,
            },
            Self::SurfaceProfilePaths { params } => SelectionOperation::SurfaceProfilePaths {
                params: Box::new(crate::program_surface_profile_paths::compile(params, p)?),
            },
            Self::SurfaceProfilePathsFinished { params } => {
                SelectionOperation::SurfaceProfilePathsFinished {
                    params: Box::new(crate::program_surface_profile_paths_finished::compile(
                        params, p,
                    )?),
                }
            }
            Self::SurfaceProfileNetwork { params, .. } => {
                SelectionOperation::SurfaceProfileNetwork {
                    graph: String::new(),
                    params: crate::program_surface_profile_network::compile(params, p)?,
                }
            }
            Self::QuadProfileNetworkCurved { params, .. } => {
                SelectionOperation::QuadProfileNetworkCurved {
                    graph: String::new(),
                    params: crate::program_quad_profile_network_curved::compile(params, p)?,
                }
            }
            Self::QuadProfileNetworkRefined { params, .. } => {
                SelectionOperation::QuadProfileNetworkRefined {
                    graph: String::new(),
                    params: crate::program_quad_profile_network_refined::compile(params, p)?,
                }
            }
            Self::QuadProfileNetwork { params, .. } => SelectionOperation::QuadProfileNetwork {
                graph: String::new(),
                params: crate::program_quad_profile_network::compile(params, p)?,
            },
            Self::BevelQuadRoute { params } => SelectionOperation::BevelQuadRoute {
                params: params.compile(p)?,
            },
            Self::BevelQuadChainsConnected { params } => {
                SelectionOperation::BevelQuadChainsConnected {
                    params: params.compile(p)?,
                }
            }
            Self::BevelQuadChainTerminated { params } => {
                SelectionOperation::BevelQuadChainTerminated {
                    params: params.compile(p)?,
                }
            }
            Self::BevelQuadChainControlled { params } => {
                SelectionOperation::BevelQuadChainControlled {
                    params: params.compile(p)?,
                }
            }
            Self::BevelQuadCorner { params } => SelectionOperation::BevelQuadCorner {
                params: params.compile(p)?,
            },
            Self::BevelQuadChain { params } => SelectionOperation::BevelQuadChain {
                params: params.compile(p)?,
            },
            Self::InsetPerforatedSurfaceRegion { params, .. } => {
                SelectionOperation::InsetPerforatedSurfaceRegion {
                    holes: vec![],
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::InsetSurfaceRegion { params } => SelectionOperation::InsetSurfaceRegion {
                params: params.compile(p)?,
            },
            Self::InsetCurvedRegion { params } => SelectionOperation::InsetCurvedRegion {
                params: params.compile(p)?,
            },
            Self::QuadRegionInset { params } => SelectionOperation::QuadRegionInset {
                params: params.compile(p)?,
            },
            Self::QuadInsetBand { params } => SelectionOperation::QuadInsetBand {
                params: params.compile(p)?,
            },
            Self::SolvedPartialQuadStripRemove { params } => {
                SelectionOperation::SolvedPartialQuadStripRemove {
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::SolvedQuadStripInsert { params } => SelectionOperation::SolvedQuadStripInsert {
                params: params.compile(p)?,
            },
            Self::ProfileQuadRow { params } => SelectionOperation::ProfileQuadRow {
                params: Box::new(params.compile(p)?),
            },
            Self::EdgePathSweep { params } => SelectionOperation::EdgePathSweep {
                params: Box::new(params.compile(p)?),
            },
            Self::SolvedPartialQuadStripInsert { params } => {
                SelectionOperation::SolvedPartialQuadStripInsert {
                    params: params.compile(p)?,
                }
            }
            Self::PartialQuadStripInsert { params } => SelectionOperation::PartialQuadStripInsert {
                params: Box::new(params.compile_insert(p)?),
            },
            Self::PartialQuadStripRemove { params } => SelectionOperation::PartialQuadStripRemove {
                params: Box::new(params.compile(p)?),
            },
            Self::QuadStripRemove { max_surface_error } => SelectionOperation::QuadStripRemove {
                params: mesh_model::quad_strip_remove::Params {
                    max_surface_error: max_surface_error.evaluate_f64(p)?,
                },
            },
            Self::SurfaceOffsetBand { params } => SelectionOperation::SurfaceOffsetBand {
                params: params.compile(p)?,
            },
            Self::IrregularQuadFill { params } => SelectionOperation::IrregularQuadFill {
                params: Box::new(params.compile(p)?),
            },
            Self::AdaptiveQuadBridge { params, .. } => SelectionOperation::AdaptiveQuadBridge {
                second: String::new(),
                params: Box::new(params.compile(p)?),
            },
            Self::ProfileJunctionPatch { params } => SelectionOperation::ProfileJunctionPatch {
                params: Box::new(crate::program_profile_junction::compile(params, p)?),
            },
            Self::DimensionalProfileJunction { params } => {
                SelectionOperation::DimensionalProfileJunction {
                    params: Box::new(crate::program_dimensional_junction::compile_junction(
                        params, p,
                    )?),
                }
            }
            Self::BoundaryBlendingRows { params, .. } => SelectionOperation::BoundaryBlendingRows {
                pins: None,
                params: Box::new(crate::program_dimensional_junction::compile_rows(
                    params, p,
                )?),
            },
            Self::BoundaryRowControl { params, .. } => SelectionOperation::BoundaryRowControl {
                pins: None,
                params: Box::new(crate::program_boundary_row_control::compile(params, p)?),
            },
            Self::TangentJunctionPatch { params } => SelectionOperation::TangentJunctionPatch {
                params: Box::new(crate::program_surface_topology::compile_junction(
                    params, p,
                )?),
            },
            Self::GeneratedPolePatch { params } => SelectionOperation::GeneratedPolePatch {
                params: Box::new(crate::program_surface_topology::compile_pole(params, p)?),
            },
            Self::ControlledShoulderTransition {
                params,
                replace_faces,
                ..
            } => SelectionOperation::ControlledShoulderTransition {
                second: String::new(),
                replace_faces: replace_faces.as_ref().map(|_| String::new()),
                params: Box::new(crate::program_surface_topology::compile_shoulder(
                    params, p,
                )?),
            },
            Self::GuidedIrregularQuadFill { params } => {
                SelectionOperation::GuidedIrregularQuadFill {
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::RemeshDensity {
                pins,
                params,
                reference,
            } => SelectionOperation::RemeshDensity {
                pins: pins.as_ref().map(|_| String::new()),
                params: params.compile(p)?,
                reference: reference.clone(),
            },
            Self::VolumeArap {
                pins,
                handles,
                params,
            } => SelectionOperation::VolumeArap {
                pins: pins.as_ref().map(|_| String::new()),
                handles: handles
                    .iter()
                    .map(|h| h.compile(p))
                    .collect::<Result<_>>()?,
                params: params.compile(p)?,
            },
            Self::SurfaceTrace { params } => SelectionOperation::SurfaceTrace {
                params: params.compile(p)?,
            },
            Self::CurveSculpt {
                pins,
                masks,
                params,
            } => SelectionOperation::CurveSculpt {
                pins: pins.as_ref().map(|_| String::new()),
                masks: masks
                    .iter()
                    .map(|m| {
                        Ok(crate::program_character::SelectionMask {
                            selection: String::new(),
                            weight: m.weight.evaluate(p)?,
                        })
                    })
                    .collect::<Result<_>>()?,
                params: Box::new(params.compile(p)?),
            },
            Self::ArapDeform {
                pins,
                handles,
                params,
            } => SelectionOperation::ArapDeform {
                pins: pins.as_ref().map(|_| String::new()),
                handles: handles
                    .iter()
                    .map(|h| h.compile(p))
                    .collect::<Result<_>>()?,
                params: params.compile(p)?,
            },
            Self::SubdivisionDirectionalHandles { params, .. } => {
                SelectionOperation::SubdivisionDirectionalHandles {
                    pins: None,
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::SubdivisionJointFit { params, .. } => SelectionOperation::SubdivisionJointFit {
                pins: None,
                params: Box::new(params.compile(p)?),
            },
            Self::SubdivisionConstrainedFair { params, .. } => {
                SelectionOperation::SubdivisionConstrainedFair {
                    pins: None,
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::SubdivisionCurveBrush { params, .. } => {
                SelectionOperation::SubdivisionCurveBrush {
                    pins: None,
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::SubdivisionContourSpacing { params, .. } => {
                SelectionOperation::SubdivisionContourSpacing {
                    pins: None,
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::SubdivisionFrameFit { params, .. } => SelectionOperation::SubdivisionFrameFit {
                pins: None,
                params: Box::new(params.compile(p)?),
            },
            Self::SubdivisionViewContourFit { params, .. } => {
                SelectionOperation::SubdivisionViewContourFit {
                    pins: None,
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::SubdivisionSurfaceHandles { params, .. } => {
                SelectionOperation::SubdivisionSurfaceHandles {
                    pins: None,
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::SubdivisionContourFit { params, .. } => {
                SelectionOperation::SubdivisionContourFit {
                    pins: None,
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::SubdivisionPatchFit { params, .. } => SelectionOperation::SubdivisionPatchFit {
                pins: None,
                params: Box::new(params.compile(p)?),
            },
            Self::SubdivisionPatchFair { params, .. } => SelectionOperation::SubdivisionPatchFair {
                pins: None,
                params: params.compile(p)?,
            },
            Self::SubdivisionCreaseFair { params, .. } => {
                SelectionOperation::SubdivisionCreaseFair {
                    pins: None,
                    params: params.compile(p)?,
                }
            }
            Self::SolvedQuadJunction { params } => SelectionOperation::SolvedQuadJunction {
                params: Box::new(params.compile(p)?),
            },
            Self::QuadJunction { params } => SelectionOperation::QuadJunction {
                params: Box::new(params.compile(p)?),
            },
            Self::RetopoStrip { params, reference } => SelectionOperation::RetopoStrip {
                params: params.compile(p)?,
                reference: reference.clone(),
            },
            Self::RetopoBridge {
                params, reference, ..
            } => SelectionOperation::RetopoBridge {
                second: String::new(),
                params: Box::new(params.compile(p)?),
                reference: reference.clone(),
            },
            Self::RetopoPatch { params, reference } => SelectionOperation::RetopoPatch {
                params: Box::new(params.compile(p)?),
                reference: reference.clone(),
            },
            Self::RemeshTriangles {
                pins,
                params,
                reference,
            } => SelectionOperation::RemeshTriangles {
                pins: pins.as_ref().map(|_| String::new()),
                params: params.compile(p)?,
                reference: reference.clone(),
            },
            Self::CharacterShape {
                seeds,
                pins,
                masks,
                params,
            } => SelectionOperation::CharacterShape {
                seeds: seeds.as_ref().map(|_| String::new()),
                pins: pins.as_ref().map(|_| String::new()),
                masks: masks
                    .iter()
                    .map(|m| {
                        Ok(crate::program_character::SelectionMask {
                            selection: String::new(),
                            weight: m.weight.evaluate(p)?,
                        })
                    })
                    .collect::<Result<_>>()?,
                params: Box::new(params.compile(p)?),
            },
            Self::QuadPoleRoute { params } => SelectionOperation::QuadPoleRoute {
                params: mesh_model::quad_pole_route::Params {
                    steps: params
                        .steps
                        .iter()
                        .map(|s| {
                            Ok(mesh_model::quad_pole_route::Step {
                                endpoints: [
                                    values(&s.endpoints[0], p)?,
                                    values(&s.endpoints[1], p)?,
                                ],
                                rotation: s.rotation,
                            })
                        })
                        .collect::<Result<_>>()?,
                    anchor_tolerance: params.anchor_tolerance.evaluate(p)?,
                    max_distance: params.max_distance.evaluate(p)?,
                },
            },
            Self::QuadPoleRelocate {
                rotation,
                max_distance,
            } => SelectionOperation::QuadPoleRelocate {
                rotation: *rotation,
                max_distance: max_distance.evaluate(p)?,
            },
            Self::QuadRotateEdge { rotation } => SelectionOperation::QuadRotateEdge {
                rotation: *rotation,
            },
            Self::RetopoExtrudeQuad { points, reference } => {
                SelectionOperation::RetopoExtrudeQuad {
                    points: [values(&points[0], p)?, values(&points[1], p)?],
                    reference: reference.clone(),
                }
            }
            Self::RetopoRelax {
                reference,
                factor,
                iterations,
            } => SelectionOperation::RetopoRelax {
                reference: reference.clone(),
                factor: factor.evaluate(p)?,
                iterations: *iterations,
            },
            Self::TaperedProfileBevel {
                widths, profile, ..
            } => SelectionOperation::TaperedProfileBevel {
                reference_face: String::new(),
                widths: widths
                    .iter()
                    .map(|w| {
                        Ok(crate::program_shoulders::SelectionBevelWidth {
                            selection: String::new(),
                            width: w.width.evaluate(p)?,
                        })
                    })
                    .collect::<Result<_>>()?,
                profile: profile
                    .iter()
                    .map(|v| values(v, p))
                    .collect::<Result<_>>()?,
            },
            Self::VariableProfileBevel {
                widths, profile, ..
            } => SelectionOperation::VariableProfileBevel {
                reference_face: String::new(),
                widths: widths
                    .iter()
                    .map(|w| {
                        Ok(crate::program_shoulders::SelectionBevelWidth {
                            selection: String::new(),
                            width: w.width.evaluate(p)?,
                        })
                    })
                    .collect::<Result<_>>()?,
                profile: profile
                    .iter()
                    .map(|v| values(v, p))
                    .collect::<Result<_>>()?,
            },
            Self::QuadTransitionBridge {
                first_anchor,
                second_anchor,
                anchor_tolerance,
                ..
            } => SelectionOperation::QuadTransitionBridge {
                second: String::new(),
                first_anchor: values(first_anchor, p)?,
                second_anchor: values(second_anchor, p)?,
                anchor_tolerance: anchor_tolerance.evaluate(p)?,
            },
            Self::QuadResampleBoundary { count, .. } => SelectionOperation::QuadResampleBoundary {
                seed: String::new(),
                pins: String::new(),
                count: *count,
            },
            Self::OffsetSurfaceEdgeLoop {
                distance,
                miter_limit,
                ..
            } => SelectionOperation::OffsetSurfaceEdgeLoop {
                side_faces: String::new(),
                distance: distance.evaluate(p)?,
                miter_limit: miter_limit.evaluate(p)?,
            },
            Self::DirectionalQuadShell { params } => SelectionOperation::DirectionalQuadShell {
                params: params.compile(p)?,
            },
            Self::QuadShell {
                thickness,
                placement,
                weights,
            } => SelectionOperation::QuadShell {
                thickness: thickness.evaluate(p)?,
                placement: *placement,
                weights: weights
                    .iter()
                    .map(|w| {
                        Ok(crate::program_variable_shell::SelectionThicknessWeight {
                            selection: String::new(),
                            weight: w.weight.evaluate(p)?,
                        })
                    })
                    .collect::<Result<_>>()?,
            },
            Self::SurfaceMatchedBridge { params, .. } => SelectionOperation::SurfaceMatchedBridge {
                second: String::new(),
                params: params.compile(p)?,
            },
            Self::SurfaceMatchedFill { params } => SelectionOperation::SurfaceMatchedFill {
                params: params.compile(p)?,
            },
            Self::BranchSurface { params, .. } => SelectionOperation::BranchSurface {
                second: String::new(),
                third: String::new(),
                params: params.compile(p)?,
            },
            Self::AttachedChainLoft { params, .. } => SelectionOperation::AttachedChainLoft {
                second: String::new(),
                params: params.compile(p)?,
            },
            Self::AttachedLoft { params, .. } => SelectionOperation::AttachedLoft {
                second: String::new(),
                params: params.compile(p)?,
            },
            Self::NonplanarQuadFill { params } => SelectionOperation::NonplanarQuadFill {
                params: params.compile(p)?,
            },
            Self::VariableShell {
                thickness,
                placement,
                weights,
            } => SelectionOperation::VariableShell {
                thickness: thickness.evaluate(p)?,
                placement: *placement,
                weights: weights
                    .iter()
                    .map(|weight| {
                        Ok(crate::program_variable_shell::SelectionThicknessWeight {
                            selection: String::new(),
                            weight: weight.weight.evaluate(p)?,
                        })
                    })
                    .collect::<Result<_>>()?,
            },
            Self::AngledProfileBevel { width, profile, .. } => {
                SelectionOperation::AngledProfileBevel {
                    reference_face: String::new(),
                    width: width.evaluate(p)?,
                    profile: profile
                        .iter()
                        .map(|point| values(point, p))
                        .collect::<Result<_>>()?,
                }
            }
            Self::CustomProfileBevel { width, profile, .. } => {
                SelectionOperation::CustomProfileBevel {
                    reference_face: String::new(),
                    width: width.evaluate(p)?,
                    profile: profile
                        .iter()
                        .map(|point| values(point, p))
                        .collect::<Result<_>>()?,
                }
            }
            Self::GuidedQuadFill {
                corners,
                anchor_tolerance,
                bulge,
                tangents,
                material,
            } => SelectionOperation::GuidedQuadFill {
                corners: [
                    values(&corners[0], p)?,
                    values(&corners[1], p)?,
                    values(&corners[2], p)?,
                    values(&corners[3], p)?,
                ],
                anchor_tolerance: anchor_tolerance.evaluate(p)?,
                bulge: values(bulge, p)?,
                tangents: [
                    values(&tangents[0], p)?,
                    values(&tangents[1], p)?,
                    values(&tangents[2], p)?,
                    values(&tangents[3], p)?,
                ],
                material: *material,
            },
            Self::ExtrudeAlongCurve { params } => SelectionOperation::ExtrudeAlongCurve {
                params: params.compile(p)?,
            },
            Self::OffsetEdgeChain {
                distance,
                miter_limit,
                endpoints,
            } => SelectionOperation::OffsetEdgeChain {
                distance: distance.evaluate(p)?,
                miter_limit: miter_limit.evaluate(p)?,
                endpoints: endpoints.compile(p)?,
            },
            Self::OffsetInternalEdgeLoop {
                distance,
                miter_limit,
                ..
            } => SelectionOperation::OffsetInternalEdgeLoop {
                side_faces: String::new(),
                distance: distance.evaluate(p)?,
                miter_limit: miter_limit.evaluate(p)?,
            },
            Self::ResampleBoundary { count, .. } => SelectionOperation::ResampleBoundary {
                seed: String::new(),
                pins: String::new(),
                count: *count,
            },
            Self::CurvedBridge {
                first_anchor,
                second_anchor,
                anchor_tolerance,
                controls,
                segments,
                bulge_scale,
                twist_radians,
                ..
            } => SelectionOperation::CurvedBridge {
                second: String::new(),
                first_anchor: values(first_anchor, p)?,
                second_anchor: values(second_anchor, p)?,
                anchor_tolerance: anchor_tolerance.evaluate(p)?,
                controls: [values(&controls[0], p)?, values(&controls[1], p)?],
                segments: *segments,
                bulge_scale: bulge_scale.evaluate(p)?,
                twist_radians: twist_radians.evaluate(p)?,
            },
            Self::SurfaceWireframe { width, thickness } => SelectionOperation::SurfaceWireframe {
                width: width.evaluate(p)?,
                thickness: thickness.evaluate(p)?,
            },
            Self::OffsetEdgeLoop {
                distance,
                miter_limit,
            } => SelectionOperation::OffsetEdgeLoop {
                distance: distance.evaluate(p)?,
                miter_limit: miter_limit.evaluate(p)?,
            },
            Self::Wireframe { width, thickness } => SelectionOperation::Wireframe {
                width: width.evaluate(p)?,
                thickness: thickness.evaluate(p)?,
            },
            Self::RoundedBevelVertices { width, segments } => {
                SelectionOperation::RoundedBevelVertices {
                    width: width.evaluate(p)?,
                    segments: *segments,
                }
            }
            Self::Spherize {
                center,
                radii,
                strength,
            } => SelectionOperation::Spherize {
                center: values(center, p)?,
                radii: values(radii, p)?,
                strength: strength.evaluate(p)?,
            },
            Self::ShrinkFatten {
                distance,
                normal_mode,
            } => SelectionOperation::ShrinkFatten {
                distance: distance.evaluate(p)?,
                normal_mode: *normal_mode,
            },
            Self::CircularizeLoop {
                center,
                normal,
                axis,
                radii,
                strength,
            } => SelectionOperation::CircularizeLoop {
                center: values(center, p)?,
                normal: values(normal, p)?,
                axis: values(axis, p)?,
                radii: values(radii, p)?,
                strength: strength.evaluate(p)?,
            },
            Self::FitPatchBoundary {
                points,
                landmarks,
                strength,
                iterations,
                tolerance,
                ..
            } => SelectionOperation::FitPatchBoundary {
                points: points
                    .iter()
                    .map(|v| values(v, p))
                    .collect::<Result<Vec<_>>>()?,
                landmarks: landmarks
                    .iter()
                    .map(|v| {
                        Ok(mesh_model::loop_shaping::CurveLandmark {
                            source: values(&v.source, p)?,
                            point_index: v.point_index,
                            pinned: v.pinned,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?,
                pins: None,
                strength: strength.evaluate(p)?,
                params: mesh_model::arap_deform::Params {
                    iterations: *iterations,
                    tolerance: tolerance.evaluate(p)?,
                },
            },
            Self::FitLoopCurve {
                points,
                landmarks,
                strength,
            } => SelectionOperation::FitLoopCurve {
                points: points
                    .iter()
                    .map(|v| values(v, p))
                    .collect::<Result<Vec<_>>>()?,
                landmarks: landmarks
                    .iter()
                    .map(|v| {
                        Ok(mesh_model::loop_shaping::CurveLandmark {
                            source: values(&v.source, p)?,
                            point_index: v.point_index,
                            pinned: v.pinned,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?,
                strength: strength.evaluate(p)?,
            },
            Self::FitEdgeChain {
                points,
                landmarks,
                strength,
                deformation,
            } => SelectionOperation::FitEdgeChain {
                points: points
                    .iter()
                    .map(|v| values(v, p))
                    .collect::<Result<Vec<_>>>()?,
                landmarks: landmarks
                    .iter()
                    .map(|v| {
                        Ok(mesh_model::loop_shaping::CurveLandmark {
                            source: values(&v.source, p)?,
                            point_index: v.point_index,
                            pinned: v.pinned,
                        })
                    })
                    .collect::<Result<Vec<_>>>()?,
                strength: strength.evaluate(p)?,
                deformation: deformation
                    .as_ref()
                    .map(|d| {
                        Ok::<_, DocumentError>(crate::ChainDeformationSelection {
                            vertices: String::new(),
                            params: mesh_model::arap_deform::Params {
                                iterations: d.iterations,
                                tolerance: d.tolerance.evaluate(p)?,
                            },
                        })
                    })
                    .transpose()?,
            },
            Self::SpaceLoop { strength, .. } => SelectionOperation::SpaceLoop {
                pins: None,
                strength: strength.evaluate(p)?,
            },
            Self::SpinExtrude {
                center,
                axis,
                angle_degrees,
                axial_distance,
                segments,
            } => SelectionOperation::SpinExtrude {
                center: values(center, p)?,
                axis: values(axis, p)?,
                angle_degrees: angle_degrees.evaluate(p)?,
                axial_distance: axial_distance.evaluate(p)?,
                segments: *segments,
            },
            Self::TriangulateFaces {} => SelectionOperation::TriangulateFaces {},
            Self::TrianglesToQuads {} => SelectionOperation::TrianglesToQuads {},
            Self::VertexSlide {
                direction,
                min_dot,
                factor,
            } => SelectionOperation::VertexSlide {
                direction: values(direction, p)?,
                min_dot: *min_dot,
                factor: factor.evaluate(p)?,
            },
            Self::RipEdges { offset, .. } => SelectionOperation::RipEdges {
                side_faces: String::new(),
                offset: values(offset, p)?,
            },
            Self::RipVertices { offset, .. } => SelectionOperation::RipVertices {
                side_faces: String::new(),
                offset: values(offset, p)?,
            },
            Self::DissolveVertices {} => SelectionOperation::DissolveVertices {},
            Self::DissolveEdgesRegion {} => SelectionOperation::DissolveEdgesRegion {},
            Self::DissolveFaces {} => SelectionOperation::DissolveFaces {},
            Self::KnifeSurfacePath { points } => SelectionOperation::KnifeSurfacePath {
                points: points.iter().map(|v| values(v, p)).collect::<Result<_>>()?,
            },
            Self::CutSurfaceLoop { points } => SelectionOperation::CutSurfaceLoop {
                points: points.iter().map(|v| values(v, p)).collect::<Result<_>>()?,
            },
            Self::KnifePath { points } => SelectionOperation::KnifePath {
                points: points.iter().map(|v| values(v, p)).collect::<Result<_>>()?,
            },
            Self::KnifeVertexPath { points } => SelectionOperation::KnifeVertexPath {
                points: points.iter().map(|v| values(v, p)).collect::<Result<_>>()?,
            },
            Self::ConnectVertexPath { .. } => SelectionOperation::ConnectVertexPath {
                vertices: Vec::new(),
            },
            Self::SubdivideFaces { segments } => SelectionOperation::SubdivideFaces {
                segments: *segments,
            },
            Self::SubdivideSurfaceFaces { segments } => SelectionOperation::SubdivideSurfaceFaces {
                segments: *segments,
            },
            Self::InsetFacesIndividual { distance } => SelectionOperation::InsetFacesIndividual {
                distance: distance.evaluate(p)?,
            },
            Self::ExtrudeFacesIndividual { distance, scale } => {
                SelectionOperation::ExtrudeFacesIndividual {
                    distance: distance.evaluate(p)?,
                    scale: scale.evaluate(p)?,
                }
            }
            Self::SplitSurfaceEdges { fractions } => SelectionOperation::SplitSurfaceEdges {
                fractions: fractions
                    .iter()
                    .map(|v| v.evaluate(p))
                    .collect::<Result<_>>()?,
            },
            Self::SplitEdges { fractions } => SelectionOperation::SplitEdges {
                fractions: fractions
                    .iter()
                    .map(|v| v.evaluate(p))
                    .collect::<Result<_>>()?,
            },
            Self::BevelVertices { width, segments } => SelectionOperation::BevelVertices {
                width: width.evaluate(p)?,
                segments: *segments,
            },
            Self::ExtrudeEdges { offset, segments } => SelectionOperation::ExtrudeEdges {
                offset: values(offset, p)?,
                segments: *segments,
            },
            Self::ExtrudeNormalRegion { params } => SelectionOperation::ExtrudeNormalRegion {
                params: params.compile(p)?,
            },
            Self::ExtrudePerforatedRegion { params, .. } => {
                SelectionOperation::ExtrudePerforatedRegion {
                    holes: vec![],
                    params: Box::new(params.compile(p)?),
                }
            }
            Self::ExtrudeCurvedRegion { params } => SelectionOperation::ExtrudeCurvedRegion {
                params: params.compile(p)?,
            },
            Self::ExtrudeRegionTransform { params } => SelectionOperation::ExtrudeRegionTransform {
                params: params.compile(p)?,
            },
            Self::CollapseEdgeTo {
                target,
                max_displacement,
            } => SelectionOperation::CollapseEdgeTo {
                target: match target {
                    crate::program_mesh_edit::MergeTarget::Vertex { .. } => {
                        crate::mesh_edit::MergeTarget::Vertex {
                            selection: String::new(),
                        }
                    }
                    crate::program_mesh_edit::MergeTarget::Position { position } => {
                        crate::mesh_edit::MergeTarget::Position {
                            position: values(position, p)?,
                        }
                    }
                },
                max_displacement: max_displacement.evaluate(p)?,
            },
            Self::RotateTriangleEdge {
                max_deviation,
                max_normal_angle_degrees,
            } => SelectionOperation::RotateTriangleEdge {
                max_deviation: max_deviation.evaluate(p)?,
                max_normal_angle_degrees: max_normal_angle_degrees.evaluate(p)?,
            },
            Self::MergeVertices { target } => SelectionOperation::MergeVertices {
                target: match target {
                    crate::program_mesh_edit::MergeTarget::Vertex { .. } => {
                        crate::mesh_edit::MergeTarget::Vertex {
                            selection: String::new(),
                        }
                    }
                    crate::program_mesh_edit::MergeTarget::Position { position } => {
                        crate::mesh_edit::MergeTarget::Position {
                            position: values(position, p)?,
                        }
                    }
                },
            },
            Self::Game { edit } => SelectionOperation::Game {
                edit: edit.compile(p)?,
            },
            Self::FaceFeature {
                feature,
                anchor,
                tangent,
                offset,
                material,
            } => SelectionOperation::FaceFeature {
                feature: feature.compile(p)?,
                anchor: values(anchor, p)?,
                tangent: values(tangent, p)?,
                offset: values(offset, p)?,
                material: *material,
            },
            Self::PrismaticFillet { width, segments } => SelectionOperation::PrismaticFillet {
                width: width.evaluate(p)?,
                segments: *segments,
            },
            Self::FilletEdges { radius, segments } => SelectionOperation::FilletEdges {
                radius: radius.evaluate(p)?,
                segments: *segments,
            },
            Self::ProfileOffsetJoined { params } => SelectionOperation::ProfileOffsetJoined {
                params: params.compile(p)?,
            },
            Self::ProfileOffsetBand { params } => SelectionOperation::ProfileOffsetBand {
                params: params.compile(p)?,
            },
            Self::ProfileOffsetMiter { distance } => SelectionOperation::ProfileOffsetMiter {
                distance: distance.evaluate(p)?,
            },
            Self::ProfileOffset { distance } => SelectionOperation::ProfileOffset {
                distance: distance.evaluate(p)?,
            },
            Self::ProfileExtrudeDraft { params } => SelectionOperation::ProfileExtrudeDraft {
                params: params.compile(p)?,
            },
            Self::ProfileExtrudeStepped { params } => SelectionOperation::ProfileExtrudeStepped {
                params: params.compile(p)?,
            },
            Self::ProfileHollow { params } => SelectionOperation::ProfileHollow {
                params: params.compile(p)?,
            },
            Self::HollowExtrude {
                height,
                wall,
                floor,
            } => SelectionOperation::HollowExtrude {
                height: height.evaluate(p)?,
                wall: wall.evaluate(p)?,
                floor: floor.evaluate(p)?,
            },
            Self::ClosedSweep {
                path,
                initial_up,
                twist_degrees,
            } => SelectionOperation::ClosedSweep {
                path: path
                    .iter()
                    .map(|pnt| values(pnt, p))
                    .collect::<Result<_>>()?,
                initial_up: values(initial_up, p)?,
                twist_degrees: twist_degrees.evaluate(p)?,
            },
            Self::InsetRegion {
                distance,
                attribute_policy,
            } => SelectionOperation::InsetRegion {
                distance: distance.evaluate(p)?,
                attribute_policy: *attribute_policy,
            },
            Self::ExtrudeRegion {
                distance,
                attribute_policy,
            } => SelectionOperation::ExtrudeRegion {
                distance: distance.evaluate(p)?,
                attribute_policy: *attribute_policy,
            },
            Self::FilletNetwork { radius, segments } => SelectionOperation::FilletNetwork {
                radius: radius.evaluate(p)?,
                segments: *segments,
            },
            Self::ChamferNetwork { width } => SelectionOperation::ChamferNetwork {
                width: width.evaluate(p)?,
            },
            Self::Deform { deformation } => SelectionOperation::Deform {
                deformation: deformation.compile(p)?,
            },
            Self::Mirror {
                origin,
                normal,
                keep_original,
            } => SelectionOperation::Mirror {
                origin: values(origin, p)?,
                normal: values(normal, p)?,
                keep_original: *keep_original,
            },
            Self::ExtrudeSection { params } => SelectionOperation::ExtrudeSection {
                params: Box::new(crate::program_section_extrude::compile(params, p)?),
            },
            Self::PartingCut { params } => SelectionOperation::PartingCut {
                params: Box::new(crate::program_parting_cut::compile(params, p)?),
            },
            Self::PlaneTrim { params } => SelectionOperation::PlaneTrim {
                params: Box::new(crate::program_plane_trim::compile(params, p)?),
            },
            Self::StitchBoundaryLoops { params, .. } => SelectionOperation::StitchBoundaryLoops {
                moving: String::new(),
                params: Box::new(params.compile(p)?),
            },
            Self::CapBoundaryRegion { params, .. } => SelectionOperation::CapBoundaryRegion {
                holes: vec![],
                params: params.clone(),
            },
            Self::MirrorWeld { params, .. } => SelectionOperation::MirrorWeld {
                seam: String::new(),
                params: Box::new(params.compile(p)?),
            },
            Self::CopyFaceRegion { offset } => SelectionOperation::CopyFaceRegion {
                offset: values(offset, p)?,
            },
            Self::LinearArray { offset, count } => SelectionOperation::LinearArray {
                offset: values(offset, p)?,
                count: *count,
            },
            Self::RadialArray {
                axis_origin,
                axis_direction,
                step_degrees,
                count,
            } => SelectionOperation::RadialArray {
                axis_origin: values(axis_origin, p)?,
                axis_direction: values(axis_direction, p)?,
                step_degrees: step_degrees.evaluate(p)?,
                count: *count,
            },
            Self::ShellHoledSheet { params } => SelectionOperation::ShellHoledSheet {
                params: params.compile(p)?,
            },
            Self::ShellFinish { params } => SelectionOperation::ShellFinish {
                params: params.compile(p)?,
            },
            Self::SurfaceAttach {
                target_selection,
                params,
            } => SelectionOperation::SurfaceAttach {
                target_selection: target_selection.clone(),
                params: params.compile(p)?,
            },
            Self::PathRepeatResource { .. }
            | Self::PathDeformResource { .. }
            | Self::CurveRepeatResource { .. } => {
                return Err(failure(None, "resource edit requires a local program step"));
            }
            Self::CurveRepeat { params } => SelectionOperation::CurveRepeat {
                params: params.compile(p)?,
            },
            Self::Subdivide {} => SelectionOperation::Subdivide {},
            Self::SubdivideSemiSharp { decay } => SelectionOperation::SubdivideSemiSharp {
                decay: decay.evaluate(p)?,
            },
            Self::OpeningRim {
                hole,
                width,
                segments,
                profile,
            } => SelectionOperation::OpeningRim {
                hole: hole.clone(),
                width: width.evaluate(p)?,
                segments: *segments,
                profile: *profile,
            },
            Self::ShapedOpeningRim {
                hole,
                width,
                segments,
                profile,
                corners,
            } => SelectionOperation::ShapedOpeningRim {
                hole: hole.clone(),
                width: width.evaluate(p)?,
                segments: *segments,
                profile: *profile,
                corners: *corners,
            },
            Self::EditedOpeningRim {
                hole,
                width,
                segments,
                profile,
                corners,
            } => SelectionOperation::EditedOpeningRim {
                hole: hole.clone(),
                width: width.evaluate(p)?,
                segments: *segments,
                profile: *profile,
                corners: *corners,
            },
            Self::PrismaticBevel {
                width,
                segments,
                attribute_policy,
            } => SelectionOperation::PrismaticBevel {
                width: width.evaluate(p)?,
                segments: *segments,
                attribute_policy: *attribute_policy,
            },

            Self::ConnectedBevel { width } => SelectionOperation::ConnectedBevel {
                width: width.evaluate(p)?,
            },
            Self::RoundedBevel { width, segments } => SelectionOperation::RoundedBevel {
                width: width.evaluate(p)?,
                segments: *segments,
            },
            Self::LocalBevel { width, segments } => SelectionOperation::LocalBevel {
                width: width.evaluate(p)?,
                segments: *segments,
            },
            Self::ClosedPathFeature { params } => SelectionOperation::ClosedPathFeature {
                params: params.compile(p)?,
            },
            Self::EdgeFlange { params, .. } => SelectionOperation::EdgeFlange {
                edge_selection: String::new(),
                params: params.compile(p)?,
            },
            Self::FeaturePattern { params } => SelectionOperation::FeaturePattern {
                params: params.compile(p)?,
            },
            Self::RaisedProfile { params } => SelectionOperation::RaisedProfile {
                params: params.compile(p)?,
            },
            Self::PocketFinish { params } => SelectionOperation::PocketFinish {
                params: params.compile(p)?,
            },
            Self::PathFeature { params } => SelectionOperation::PathFeature {
                params: params.compile(p)?,
            },
            Self::ProfilePocket { params } => SelectionOperation::ProfilePocket {
                params: params.compile(p)?,
            },
            Self::IntegratedPanelSeat { params } => SelectionOperation::IntegratedPanelSeat {
                params: params.compile(p)?,
            },
            Self::PanelSeat { params } => SelectionOperation::PanelSeat {
                params: params.compile(p)?,
            },
            Self::FittedPanel {
                target_selection,
                params,
            } => SelectionOperation::FittedPanel {
                target_selection: target_selection.clone(),
                params: params.compile(p)?,
            },
            Self::SurfaceRegion { inset, depth } => SelectionOperation::SurfaceRegion {
                inset: inset.evaluate(p)?,
                depth: depth.evaluate(p)?,
            },
            Self::SurfaceCut {
                path,
                direction,
                max_distance,
            } => SelectionOperation::SurfaceCut {
                path: path.iter().map(|x| values(x, p)).collect::<Result<_>>()?,
                direction: values(direction, p)?,
                max_distance: max_distance.evaluate(p)?,
            },
            Self::ConformSurface {
                target_selection,
                projection,
                max_distance,
                offset,
                miss,
                normal_policy,
                ambiguity,
            } => SelectionOperation::ConformSurface {
                target_selection: target_selection.clone(),
                projection: projection.compile(p)?,
                max_distance: max_distance.evaluate(p)?,
                offset: offset.evaluate(p)?,
                miss: *miss,
                normal_policy: *normal_policy,
                ambiguity: *ambiguity,
            },
            Self::Conform {
                target_selection,
                projection,
                max_distance,
                offset,
                miss,
            } => SelectionOperation::Conform {
                target_selection: target_selection.clone(),
                projection: projection.compile(p)?,
                max_distance: max_distance.evaluate(p)?,
                offset: offset.evaluate(p)?,
                miss: *miss,
            },
            Self::LoopCut { factor } => SelectionOperation::LoopCut {
                factor: factor.evaluate(p)?,
            },
            Self::EdgeSlide {
                direction,
                min_dot,
                factor,
            } => SelectionOperation::EdgeSlide {
                direction: values(direction, p)?,
                min_dot: *min_dot,
                factor: factor.evaluate(p)?,
            },
            Self::CurvedLoopCutReprofile { factor } => SelectionOperation::CurvedLoopCutReprofile {
                factor: factor.evaluate(p)?,
            },
            Self::CurvedEdgeSlide {
                direction,
                min_dot,
                factor,
            } => SelectionOperation::CurvedEdgeSlide {
                direction: values(direction, p)?,
                min_dot: *min_dot,
                factor: factor.evaluate(p)?,
            },
            Self::DissolveEdges {} => SelectionOperation::DissolveEdges {},
            Self::BevelProfile {
                width,
                segments,
                attribute_policy,
            } => SelectionOperation::BevelProfile {
                width: width.evaluate(p)?,
                segments: *segments,
                attribute_policy: *attribute_policy,
            },
            Self::SetQuadDiagonal { diagonal } => SelectionOperation::SetQuadDiagonal {
                diagonal: *diagonal,
            },
            Self::SetFaceShading { shading } => {
                SelectionOperation::SetFaceShading { shading: *shading }
            }
            Self::Sweep {
                path,
                initial_up,
                start_tangent,
                end_tangent,
                twist_degrees,
            } => {
                if !mesh_model::sweep::PATH_STATIONS.contains(&path.len()) {
                    return Err(failure(None, "sweep requires 2..64 path points"));
                }
                SelectionOperation::Sweep {
                    path: path
                        .iter()
                        .map(|point| values(point, p))
                        .collect::<Result<_>>()?,
                    initial_up: values(initial_up, p)?,
                    start_tangent: start_tangent.as_ref().map(|v| values(v, p)).transpose()?,
                    end_tangent: end_tangent.as_ref().map(|v| values(v, p)).transpose()?,
                    twist_degrees: twist_degrees.evaluate(p)?,
                }
            }
            Self::Revolve {
                axis_origin,
                axis_direction,
                angle_degrees,
                segments,
            } => SelectionOperation::Revolve {
                axis_origin: values(axis_origin, p)?,
                axis_direction: values(axis_direction, p)?,
                angle_degrees: angle_degrees.evaluate(p)?,
                segments: *segments,
            },
            Self::ExtrudeProfile { height } => SelectionOperation::ExtrudeProfile {
                height: height.evaluate(p)?,
            },
            Self::Inset { distance } => SelectionOperation::Inset {
                distance: distance.evaluate(p)?,
            },
            Self::Extrude { offset } => SelectionOperation::Extrude {
                offset: values(offset, p)?,
            },
            Self::Bevel { width } => SelectionOperation::Bevel {
                width: width.evaluate(p)?,
            },
            Self::BevelEdges { width } => SelectionOperation::BevelEdges {
                width: width.evaluate(p)?,
            },
            Self::SetMaterial { material } => SelectionOperation::SetMaterial {
                material: *material,
            },
            Self::SetEdgeAttributes { seam, crease } => SelectionOperation::SetEdgeAttributes {
                seam: *seam,
                crease: crease.evaluate(p)?,
            },
            Self::SetCornerUvs { uvs } => SelectionOperation::SetCornerUvs { uvs: uvs.clone() },
            Self::Transform { matrix, offset } => SelectionOperation::Transform {
                matrix: [
                    values(&matrix[0], p)?,
                    values(&matrix[1], p)?,
                    values(&matrix[2], p)?,
                ],
                offset: values(offset, p)?,
            },
            Self::DeleteFaces {} => SelectionOperation::DeleteFaces {},
        })
    }
}
impl Program {
    /// Atomically appends a new step to an active parametric [`Program`] without baking it,
    /// validating the resulting program before mutating `self`.
    pub fn append_step_live(&mut self, step: Step) -> Result<()> {
        if self.steps.len() >= MAX_STEPS {
            return Err(failure(
                Some(&step.name),
                format!("program already at maximum {MAX_STEPS} steps"),
            ));
        }
        let mut candidate = self.clone();
        candidate.steps.push(step);
        candidate.validate()?;
        self.steps = candidate.steps;
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if self.version != VERSION
            || self.steps.is_empty()
            || self.steps.len() > MAX_STEPS
            || self.parameters.len() > MAX_PARAMETERS
        {
            return Err(failure(
                None,
                "unsupported program version or step/parameter budget",
            ));
        }
        for (name, p) in &self.parameters {
            if !name_valid(name)
                || !p.value.is_finite()
                || !p.min.is_finite()
                || !p.max.is_finite()
                || p.min > p.max
                || p.value < p.min
                || p.value > p.max
            {
                return Err(failure(
                    None,
                    format!("invalid parameter or bounds: {name}"),
                ));
            }
        }
        let total_steps = self.steps.len()
            + self
                .steps
                .iter()
                .map(|s| match &s.action {
                    Action::Body { steps, .. } => steps.len(),
                    _ => 0,
                })
                .sum::<usize>();
        if total_steps > MAX_STEPS {
            return Err(failure(
                None,
                "program including body steps exceeds128 steps",
            ));
        }
        let field_work = crate::program_sampled_surface::program_work(self)?;
        if field_work > mesh_model::sampled_surface::MAX_EVALUATIONS {
            return Err(failure(
                None,
                "program sampled surfaces exceed 2000000 node evaluations",
            ));
        }
        let mut body_names = BTreeSet::new();
        let mut resource_names = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut component_names = BTreeSet::new();
        for step in &self.steps {
            let mesh_names: BTreeSet<String> = names
                .difference(&body_names)
                .filter(|n| !resource_names.contains(*n))
                .cloned()
                .collect();
            let result = (|| {
                if !name_valid(&step.name) || names.contains(&step.name) {
                    return Err(failure(Some(&step.name), "duplicate or invalid step name"));
                }
                match &step.action {
                    Action::ResampleProfile { .. } | Action::DefineOpenSection { .. } => {
                        crate::program_surface_resources::validate_definition(self, &step.name)?;
                        resource_names.insert(step.name.clone());
                    }
                    Action::DefineClothoid { .. }
                    | Action::DefineCatenary { .. }
                    | Action::DefineArc { .. }
                    | Action::DefineHelix { .. }
                    | Action::DefinePath { .. }
                    | Action::SampleCurvePath { .. }
                    | Action::DerivePath { .. }
                    | Action::JoinPaths { .. } => {
                        crate::program_paths::validate_definition(self, &step.name)?;
                        resource_names.insert(step.name.clone());
                    }
                    Action::DefineCurve { spans } => {
                        crate::program_resources::validate_curve(spans, self)?;
                        resource_names.insert(step.name.clone());
                    }
                    Action::DefineClosedCurve { .. } | Action::DeriveCurve { .. } => {
                        crate::program_resources::validate_definition(self, &step.name)?;
                        resource_names.insert(step.name.clone());
                    }
                    Action::DefineProfile { outer, holes } => {
                        crate::program_resources::validate_profile(outer, holes, self)?;
                        resource_names.insert(step.name.clone());
                    }
                    Action::DefineComponent { selection } => {
                        selection.validate(Some(&mesh_names))?;
                    }
                    Action::Body { steps, outputs } => {
                        if steps.iter().any(|s| {
                            matches!(
                                s.action,
                                Action::Body { .. }
                                    | Action::BooleanBody { .. }
                                    | Action::AttributedBooleanBody { .. }
                            )
                        }) {
                            return Err(failure(
                                None,
                                "body definitions cannot nest bodies or reference outer bodies",
                            ));
                        }
                        Program {
                            version: self.version,
                            parameters: self.parameters.clone(),
                            steps: steps.clone(),
                        }
                        .validate()?;
                        if outputs.len() > 32 {
                            return Err(failure(None, "body exceeds32 named face groups"));
                        }
                        let local_names = steps
                            .iter()
                            .filter(|s| !crate::program_resources::is_definition(&s.action))
                            .map(|s| s.name.clone())
                            .collect();
                        for (name, target) in outputs {
                            if !name_valid(name) || target.entity_kind != EntityKind::Face {
                                return Err(failure(
                                    None,
                                    "body groups require valid names and face targets",
                                ));
                            }
                            target.validate(&local_names)?;
                        }
                        if body_names.len() >= 16 {
                            return Err(failure(None, "program exceeds16 named bodies"));
                        }
                        body_names.insert(step.name.clone());
                    }
                    Action::BooleanBody {
                        body,
                        matrix,
                        offset,
                        ..
                    }
                    | Action::AttributedBooleanBody {
                        body,
                        matrix,
                        offset,
                        ..
                    } => {
                        if !body_names.contains(body) {
                            return Err(failure(
                                None,
                                "Boolean body must name an earlier body definition",
                            ));
                        }
                        for row in matrix.iter() {
                            values(row, self)?;
                        }
                        values(offset, self)?;
                    }
                    Action::Edit { target, operation } => {
                        let mut dependencies = vec![target];
                        crate::program_site_modeling::validate_targets(operation, target)?;
                        if matches!(operation, Edit::CopyFaceRegion { .. })
                            && (target.entity_kind != EntityKind::Face
                                || target.min_count < 1
                                || target.max_count > 1024)
                        {
                            return Err(failure(
                                Some(&step.name),
                                "copy_face_region requires count-checked 1..1024 face targets",
                            ));
                        }
                        if matches!(operation, Edit::TerrainStrip { .. })
                            && (target.entity_kind != EntityKind::Face
                                || target.min_count < 1
                                || target.max_count > 2048)
                        {
                            return Err(failure(
                                Some(&step.name),
                                "terrain strips require count-checked 1..2048 face targets",
                            ));
                        }
                        crate::program_boundary_row_control::validate_targets(operation, target)?;
                        crate::program_dimensional_junction::validate_targets(operation, target)?;
                        crate::program_profile_junction::validate_targets(operation, target)?;
                        crate::program_surface_topology::validate_targets(operation, target)?;
                        if let Edit::ControlledShoulderTransition {
                            replace_faces: Some(patch),
                            ..
                        } = operation
                        {
                            patch.validate(&mesh_names)?;
                            dependencies.push(patch);
                        }
                        crate::program_quad_connections::validate_targets(operation, target)?;
                        crate::program_curved_modeling::validate_targets(operation, target)?;
                        crate::program_connected_bevel::validate_targets(operation, target)?;
                        crate::program_quad_bevel_route::validate_targets(operation, target)?;
                        crate::program_quad_detail_graph::validate_targets(operation, target)?;
                        crate::program_quad_profile_graph::validate_targets(operation, target)?;
                        crate::program_quad_profile_network::validate_targets(operation, target)?;
                        crate::program_quad_profile_network_blended::validate_targets(
                            operation, target,
                        )?;
                        crate::program_quad_profile_network_extended::validate_targets(
                            operation, target,
                        )?;
                        crate::program_surface_profile_paths::validate_targets(operation, target)?;
                        crate::program_surface_profile_paths_finished::validate_targets(
                            operation, target,
                        )?;
                        crate::program_surface_profile_network::validate_targets(
                            operation, target,
                        )?;
                        crate::program_quad_profile_network_curved::validate_targets(
                            operation, target,
                        )?;
                        crate::program_quad_profile_network_refined::validate_targets(
                            operation, target,
                        )?;
                        if let Edit::FitEdgeChain { deformation, .. } = operation {
                            if target.entity_kind != EntityKind::Edge
                                || target.min_count < 2
                                || target.max_count > 256
                            {
                                return Err(failure(
                                    None,
                                    "chain fitting requires 2..256 count-checked edges",
                                ));
                            }
                            if let Some(d) = deformation {
                                if d.vertices.entity_kind != EntityKind::Vertex
                                    || d.vertices.min_count < 3
                                    || d.vertices.max_count > 4096
                                {
                                    return Err(failure(
                                        None,
                                        "chain deformation requires 3..4096 count-checked vertices",
                                    ));
                                }
                                d.vertices.validate(&mesh_names)?;
                                dependencies.push(&d.vertices);
                            }
                        }

                        if matches!(operation, Edit::FitPatchBoundary { .. })
                            && (target.entity_kind != EntityKind::Face
                                || target.min_count < 1
                                || target.max_count > 256)
                        {
                            return Err(failure(
                                None,
                                "patch fitting requires 1..256 count-checked faces",
                            ));
                        }
                        for secondary in crate::program_anatomy::dependencies(operation, target)?
                            .into_iter()
                            .chain(crate::program_facial::dependencies(operation, target)?)
                            .chain(crate::program_connected_bevel::dependencies(operation)?)
                            .chain(crate::program_quad_bevel_route::dependencies(operation)?)
                            .chain(crate::program_quad_detail_graph::dependencies(operation)?)
                            .chain(crate::program_quad_profile_graph::dependencies(operation)?)
                            .chain(crate::program_quad_profile_network_blended::dependencies(
                                operation,
                            )?)
                            .chain(crate::program_quad_profile_network_extended::dependencies(
                                operation,
                            )?)
                            .chain(crate::program_surface_profile_network::dependencies(
                                operation,
                            )?)
                            .chain(crate::program_quad_profile_network_curved::dependencies(
                                operation,
                            )?)
                            .chain(crate::program_quad_profile_network_refined::dependencies(
                                operation,
                            )?)
                            .chain(crate::program_quad_profile_network::dependencies(
                                operation,
                            )?)
                            .chain(crate::program_controlled_bevel::dependencies(
                                operation, target,
                            )?)
                            .chain(crate::program_subdivision::dependencies(operation, target)?)
                            .chain(crate::program_edge_path_sweep::dependencies(
                                operation, target,
                            )?)
                            .chain(crate::program_mirror_weld::dependencies(operation, target)?)
                            .chain(crate::program_cap_boundary_region::dependencies(
                                operation, target,
                            )?)
                            .chain(crate::program_stitch_boundary_loops::dependencies(
                                operation, target,
                            )?)
                            .chain(crate::program_plane_trim::dependencies(operation, target)?)
                            .chain(crate::program_parting_cut::dependencies(operation, target)?)
                            .chain(crate::program_perforated_region_extrude::dependencies(
                                operation, target,
                            )?)
                            .chain(crate::program_section_extrude::dependencies(
                                operation, target,
                            )?)
                            .chain(crate::program_shell_holed_sheet::dependencies(
                                operation, target,
                            )?)
                            .chain(crate::program_surface_control::dependencies(
                                operation, target,
                            )?)
                            .chain(crate::program_constrained_form::dependencies(
                                operation, target,
                            )?)
                            .chain(crate::program_form_control::dependencies(
                                operation, target,
                            )?)
                        {
                            secondary.validate(&mesh_names)?;
                            dependencies.push(secondary);
                        }
                        if matches!(
                            operation,
                            Edit::RetopoStrip { .. }
                                | Edit::RetopoBridge { .. }
                                | Edit::RetopoPatch { .. }
                        ) && target.entity_kind != EntityKind::Edge
                        {
                            return Err(failure(
                                None,
                                "retopology construction requires count-checked boundary edges",
                            ));
                        }
                        if matches!(operation, Edit::RemeshTriangles { .. })
                            && (target.entity_kind != EntityKind::Face || target.max_count > 512)
                        {
                            return Err(failure(
                                None,
                                "triangle remeshing requires 1..512 count-checked faces",
                            ));
                        }
                        if let Edit::CharacterShape {
                            seeds, pins, masks, ..
                        } = operation
                        {
                            if target.entity_kind != EntityKind::Vertex || masks.len() > 256 {
                                return Err(failure(
                                    None,
                                    "character shape requires vertex target and at most 256 mask groups",
                                ));
                            }
                            for secondary in seeds
                                .iter()
                                .chain(pins.iter())
                                .chain(masks.iter().map(|m| &m.target))
                            {
                                if secondary.entity_kind != EntityKind::Vertex
                                    || secondary.max_count > 4096
                                {
                                    return Err(failure(
                                        None,
                                        "character secondary targets require 1..4096 vertices",
                                    ));
                                }
                                secondary.validate(&mesh_names)?;
                                dependencies.push(secondary);
                            }
                        }
                        if matches!(
                            operation,
                            Edit::QuadPoleRoute { .. }
                                | Edit::QuadPoleRelocate { .. }
                                | Edit::QuadRotateEdge { .. }
                                | Edit::RetopoExtrudeQuad { .. }
                        ) && (target.entity_kind != EntityKind::Edge
                            || target.min_count != 1
                            || target.max_count != 1)
                        {
                            return Err(failure(
                                None,
                                "quad rotation/extrusion requires exactly one count-checked edge",
                            ));
                        }
                        if matches!(operation, Edit::RetopoRelax { .. })
                            && target.entity_kind != EntityKind::Vertex
                        {
                            return Err(failure(
                                None,
                                "retopology relaxation requires vertex target",
                            ));
                        }
                        if let Edit::VariableShell { weights, .. }
                        | Edit::QuadShell { weights, .. } = operation
                        {
                            if weights.len() > 256 {
                                return Err(failure(
                                    None,
                                    "variable shell accepts at most 256 weight groups",
                                ));
                            }
                            for weight in weights {
                                if weight.target.entity_kind != EntityKind::Vertex
                                    || weight.target.min_count < 1
                                    || weight.target.max_count > 16384
                                {
                                    return Err(failure(
                                        None,
                                        "shell weights require count-checked vertex targets with 1..16384 vertices",
                                    ));
                                }
                                weight.target.validate(&mesh_names)?;
                                dependencies.push(&weight.target);
                            }
                        }
                        if let Edit::VariableProfileBevel { widths, .. }
                        | Edit::TaperedProfileBevel { widths, .. } = operation
                        {
                            if widths.is_empty() || widths.len() > 65 {
                                return Err(failure(
                                    None,
                                    "variable bevel requires 1..65 width groups",
                                ));
                            }
                            for w in widths {
                                if w.target.entity_kind != EntityKind::Vertex
                                    || w.target.min_count < 1
                                    || w.target.max_count > 65
                                {
                                    return Err(failure(
                                        None,
                                        "bevel widths require count-checked vertex targets with 1..65 vertices",
                                    ));
                                }
                                w.target.validate(&mesh_names)?;
                                dependencies.push(&w.target);
                            }
                        }
                        if let Some(third) = operation.third_target() {
                            if third.entity_kind != EntityKind::Edge
                                || third.min_count < 4
                                || third.max_count > 64
                            {
                                return Err(failure(
                                    None,
                                    "branch third loop requires 4..64 count-checked edges",
                                ));
                            }
                            third.validate(&mesh_names)?;
                            dependencies.push(third);
                        }
                        if let Some(reference_face) = operation.reference_face_target() {
                            if reference_face.entity_kind != EntityKind::Face
                                || reference_face.min_count != 1
                                || reference_face.max_count != 1
                            {
                                return Err(failure(
                                    None,
                                    "profile bevel reference requires exactly one count-checked face",
                                ));
                            }
                            reference_face.validate(&mesh_names)?;
                            dependencies.push(reference_face);
                        }
                        if let Some(seed) = operation.seed_target() {
                            if seed.entity_kind != EntityKind::Vertex
                                || seed.min_count != 1
                                || seed.max_count != 1
                            {
                                return Err(failure(
                                    None,
                                    "resample seed requires exactly one count-checked vertex",
                                ));
                            }
                            seed.validate(&mesh_names)?;
                            dependencies.push(seed);
                        }
                        if let Edit::AttachedChainLoft { .. } = operation
                            && (target.entity_kind != EntityKind::Edge
                                || target.min_count < 1
                                || target.max_count > 64)
                        {
                            return Err(failure(
                                None,
                                "attached chain loft requires count-checked 1..64 edge targets",
                            ));
                        }
                        if let Some(second) = operation.bridge_target() {
                            let minimum = if matches!(operation, Edit::AttachedChainLoft { .. }) {
                                1
                            } else {
                                3
                            };
                            if second.entity_kind != EntityKind::Edge
                                || second.min_count < minimum
                                || second.max_count > 64
                            {
                                return Err(failure(
                                    None,
                                    "bridge/loft second target requires count-checked edges within operation bounds",
                                ));
                            }
                            second.validate(&mesh_names)?;
                            dependencies.push(second);
                        }
                        if let Some(pins) = operation.pin_target() {
                            let max_pins = if matches!(operation, Edit::FitPatchBoundary { .. }) {
                                4096
                            } else {
                                256
                            };
                            if pins.entity_kind != EntityKind::Vertex
                                || pins.min_count < 1
                                || pins.max_count > max_pins
                            {
                                return Err(failure(
                                    None,
                                    format!(
                                        "pins requires a count-checked vertex target with 1..{max_pins} vertices"
                                    ),
                                ));
                            }
                            pins.validate(&mesh_names)?;
                            dependencies.push(pins);
                        }
                        if let Edit::ConnectVertexPath { vertices } = operation {
                            if target.entity_kind != EntityKind::Face
                                || target.min_count < 1
                                || target.max_count > 128
                                || !(2..=65).contains(&vertices.len())
                            {
                                return Err(failure(
                                    None,
                                    "connect_vertex_path requires 1..128 count-checked faces and 2..65 ordered vertex targets",
                                ));
                            }
                            for vertex in vertices {
                                if vertex.entity_kind != EntityKind::Vertex
                                    || vertex.min_count != 1
                                    || vertex.max_count != 1
                                {
                                    return Err(failure(
                                        None,
                                        "connect_vertex_path requires each ordered target to count-check exactly one vertex",
                                    ));
                                }
                                vertex.validate(&mesh_names)?;
                                dependencies.push(vertex);
                            }
                        }
                        if let Some(side) = operation.rip_target() {
                            if side.entity_kind != EntityKind::Face || side.min_count < 1 {
                                return Err(failure(
                                    None,
                                    "side_faces requires a nonempty count-checked face target",
                                ));
                            }
                            side.validate(&mesh_names)?;
                            dependencies.push(side);
                        }

                        if matches!(
                            operation,
                            Edit::CollapseEdgeTo { .. } | Edit::RotateTriangleEdge { .. }
                        ) && (target.entity_kind != EntityKind::Edge
                            || target.min_count != 1
                            || target.max_count != 1)
                        {
                            return Err(failure(
                                None,
                                "targeted topology cleanup requires exactly one count-checked edge",
                            ));
                        }
                        if let Some(merge_target) = operation.merge_target() {
                            dependencies.push(merge_target);
                            if merge_target.entity_kind != EntityKind::Vertex
                                || merge_target.min_count != 1
                                || merge_target.max_count != 1
                            {
                                return Err(failure(
                                    None,
                                    "merge target requires exactly one vertex target",
                                ));
                            }
                            merge_target.validate(&mesh_names)?;
                        }
                        if let Some(exit) = operation.exit_target() {
                            dependencies.push(exit);
                        }
                        if let Edit::EdgeFlange { edge, .. } = operation {
                            dependencies.push(edge);
                        }
                        for dependency in dependencies {
                            match &dependency.source {
                                Source::Component { name } if !component_names.contains(name) => {
                                    return Err(failure(
                                        None,
                                        "component target must name an earlier component definition",
                                    ));
                                }
                                Source::Output { step, .. } if component_names.contains(step) => {
                                    return Err(failure(
                                        None,
                                        "component definitions do not produce static output roles",
                                    ));
                                }
                                _ => {}
                            }
                        }
                        target.validate(&mesh_names)?;
                        if let Some(exit) = operation.exit_target() {
                            if exit.entity_kind != EntityKind::Face
                                || exit.min_count != 1
                                || exit.max_count != 1
                            {
                                return Err(failure(
                                    None,
                                    "pocket exit requires exactly one face target",
                                ));
                            }
                            exit.validate(&mesh_names)?;
                        }
                        if let Edit::EdgeFlange { edge, .. } = operation {
                            if edge.entity_kind != EntityKind::Edge
                                || edge.min_count != 1
                                || edge.max_count != 1
                            {
                                return Err(failure(
                                    None,
                                    "edge flange requires exactly one edge target",
                                ));
                            }
                            edge.validate(&mesh_names)?;
                        }
                        crate::program_resources::compile_edit(operation, self, &step.name)?;
                    }
                    _ => {
                        step.constructor(self)?;
                    }
                }
                Ok(())
            })();
            result.map_err(|e| attach_step(&step.name, e))?;
            if matches!(step.action, Action::DefineComponent { .. }) {
                component_names.insert(step.name.clone());
            }
            names.insert(step.name.clone());
        }
        Ok(())
    }
    pub fn set_parameters(&mut self, updates: &BTreeMap<String, f64>) -> Result<()> {
        if updates.is_empty() {
            return Err(failure(None, "empty parameter update"));
        }
        let mut candidate = self.clone();
        for (name, value) in updates {
            candidate
                .parameters
                .get_mut(name)
                .ok_or_else(|| failure(None, format!("unknown parameter: {name}")))?
                .value = *value;
        }
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }
}
fn attach_step(name: &str, e: DocumentError) -> DocumentError {
    match e {
        DocumentError::Program {
            condition,
            candidates,
            candidate_count,
            source,
            ..
        } => DocumentError::Program {
            step: Some(name.into()),
            condition,
            candidates,
            candidate_count,
            source,
        },
        other => step_failure(name, other),
    }
}
impl Target {
    pub(crate) fn validate(&self, previous: &BTreeSet<String>) -> Result<()> {
        if self.min_count == 0 || self.min_count > self.max_count || self.max_count > 100_000 {
            return Err(failure(
                None,
                "target count must satisfy 1 <= min <= max <= 100000",
            ));
        }
        crate::targets::validate_structure(self)?;
        match &self.source {
            Source::Named { .. } => {
                return Err(failure(
                    None,
                    "named stored selections are not regeneration dependencies",
                ));
            }
            Source::BoundaryEdges { target }
            | Source::AdjacentFaces { target, .. }
            | Source::Edges { target }
            | Source::Vertices { target } => target.validate(previous)?,
            Source::Union { targets } | Source::Intersection { targets } => {
                for target in targets {
                    target.validate(previous)?;
                }
            }
            Source::Difference { target, exclude } => {
                target.validate(previous)?;
                exclude.validate(previous)?;
            }
            Source::Component { name } => {
                if !previous.contains(name) || self.entity_kind != EntityKind::Face {
                    return Err(failure(
                        None,
                        "component dependency requires an earlier definition and face target",
                    ));
                }
            }
            Source::Output { step, role } => {
                if !previous.contains(step) || !valid_name(role) || role.starts_with('.') {
                    return Err(failure(
                        None,
                        "output dependency must name an earlier step and a valid role",
                    ));
                }
            }
            Source::Query { query }
            | Source::FaceEdges { query }
            | Source::FaceVertices { query } => {
                if matches!(
                    query,
                    Query::ConnectedFaces { .. } | Query::EdgeLoop { .. } | Query::EdgeRing { .. }
                ) {
                    return Err(failure(
                        None,
                        "persistent-ID seed queries are not valid regeneration dependencies",
                    ));
                }
            }
        }
        Ok(())
    }
    pub(crate) fn resolve(&self, c: &Content, step: &str) -> Result<Selection> {
        crate::targets::validate_structure(self)?;
        self.resolve_inner(c, step)
    }
    pub(crate) fn resolve_inner(&self, c: &Content, step: &str) -> Result<Selection> {
        let mut entities = match &self.source {
            Source::Named { name } => {
                let normalized = name.strip_prefix('$').unwrap_or(name);
                let matches = usize::from(c.selections.contains_key(normalized))
                    + usize::from(c.outputs.contains_key(normalized))
                    + usize::from(c.components.contains_key(normalized));
                if matches > 1 {
                    return Err(failure(Some(step), "ambiguous named target"));
                }
                crate::resolve(c, name)?.entities
            }
            Source::BoundaryEdges { .. }
            | Source::AdjacentFaces { .. }
            | Source::Edges { .. }
            | Source::Vertices { .. }
            | Source::Union { .. }
            | Source::Intersection { .. }
            | Source::Difference { .. } => crate::targets::resolve_source(c, &self.source, step)?,
            Source::Component { name } => {
                c.components
                    .get(name)
                    .ok_or_else(|| {
                        failure(Some(step), format!("missing component dependency: {name}"))
                    })?
                    .resolve(c, name)?
                    .entities
            }
            Source::Output {
                step: producer,
                role,
            } => c
                .outputs
                .get(&format!("{producer}.{role}"))
                .ok_or_else(|| {
                    failure(
                        Some(step),
                        format!("missing output dependency: {producer}.{role}"),
                    )
                })?
                .entities
                .clone(),
            Source::Query { query }
            | Source::FaceEdges { query }
            | Source::FaceVertices { query } => {
                let result = model(mesh_model::queries::evaluate(&c.mesh, query))?;
                match &self.source {
                    Source::FaceEdges { .. } | Source::FaceVertices { .. } => {
                        if result.kind != mesh_model::queries::SelectionKind::Faces {
                            return Err(failure(
                                Some(step),
                                "face expansion requires a face query",
                            ));
                        }
                        if matches!(&self.source, Source::FaceVertices { .. }) {
                            result
                                .faces
                                .iter()
                                .flat_map(|id| c.mesh.faces[id].vertices.iter().copied())
                                .collect::<BTreeSet<_>>()
                                .into_iter()
                                .map(EntityRef::Vertex)
                                .collect()
                        } else {
                            let mut pairs = BTreeSet::new();
                            for id in result.faces {
                                for ring in model(c.mesh.faces[&id].rings())? {
                                    for i in 0..ring.len() {
                                        let mut pair = [ring[i], ring[(i + 1) % ring.len()]];
                                        pair.sort();
                                        pairs.insert(pair);
                                    }
                                }
                            }
                            c.mesh
                                .edges
                                .iter()
                                .filter_map(|(id, e)| {
                                    let mut pair = e.vertices;
                                    pair.sort();
                                    pairs.contains(&pair).then_some(EntityRef::Edge(*id))
                                })
                                .collect()
                        }
                    }
                    _ => match result.kind {
                        mesh_model::queries::SelectionKind::Faces => {
                            result.faces.into_iter().map(EntityRef::Face).collect()
                        }
                        mesh_model::queries::SelectionKind::Edges => {
                            result.edges.into_iter().map(EntityRef::Edge).collect()
                        }
                        mesh_model::queries::SelectionKind::Vertices => {
                            result.vertices.into_iter().map(EntityRef::Vertex).collect()
                        }
                    },
                }
            }
        };
        let correct_kind = entities.iter().all(|r| {
            matches!(
                (self.entity_kind, r),
                (EntityKind::Face, EntityRef::Face(_))
                    | (EntityKind::Edge, EntityRef::Edge(_))
                    | (EntityKind::Vertex, EntityRef::Vertex(_))
            )
        });
        if !correct_kind || entities.len() < self.min_count || entities.len() > self.max_count {
            let count = entities.len();
            entities.truncate(64);
            return Err(DocumentError::Program {
                step: Some(step.into()),
                condition: format!(
                    "target mismatch: expected {:?}, {}..={} entities",
                    self.entity_kind, self.min_count, self.max_count
                ),
                candidates: entities,
                candidate_count: count,
                source: None,
            });
        }
        let selection = Selection { entities };
        check_selection(&c.mesh, &selection)?;
        Ok(selection)
    }
}
impl Step {
    fn compile_profile(
        &self,
        outer: &ProfileShape,
        holes: &[ProfileHole],
        p: &Program,
    ) -> Result<mesh_model::Profile> {
        if holes.len() > 16 {
            return Err(failure(Some(&self.name), "profile exceeds 16 hole budget"));
        }
        Ok(mesh_model::Profile {
            outer: outer.compile(p)?,
            holes: holes
                .iter()
                .map(|h| {
                    Ok(mesh_model::ProfileHole {
                        name: h.name.clone(),
                        shape: h.shape.compile(p)?,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }
    fn constructor(&self, p: &Program) -> Result<Constructor> {
        if let Some(operation) =
            crate::program_surface_resources::consumer(p, &self.name, &self.action)?
        {
            return Ok(Constructor::Mechanical(operation));
        }
        match &self.action {
            Action::PlaneCappedProfile { params } => {
                model(params.check_structure())?;
                let points = |points: &[[Scalar; 2]]| {
                    points
                        .iter()
                        .map(|v| Ok([v[0].evaluate_f64(p)?, v[1].evaluate_f64(p)?]))
                        .collect::<Result<Vec<_>>>()
                };
                let plane = |v: &[Scalar; 3]| -> Result<[f64; 3]> {
                    Ok([
                        v[0].evaluate_f64(p)?,
                        v[1].evaluate_f64(p)?,
                        v[2].evaluate_f64(p)?,
                    ])
                };
                let resolved = mesh_model::plane_capped_profile::Params {
                    outer: points(&params.outer)?,
                    holes: params
                        .holes
                        .iter()
                        .map(|h| {
                            Ok(mesh_model::plane_capped_profile::Hole {
                                name: h.name.clone(),
                                points: points(&h.points)?,
                            })
                        })
                        .collect::<Result<Vec<_>>>()?,
                    lower: plane(&params.lower)?,
                    upper: plane(&params.upper)?,
                    coordinate_bound: params.coordinate_bound.evaluate_f64(p)?,
                    max_rounding_error: params.max_rounding_error.evaluate_f64(p)?,
                    material: params.material,
                    cap_triangulation: params.cap_triangulation,
                };
                Ok(Constructor::Mechanical(Operation::IndexedSurface {
                    params: Box::new(model(resolved.lower())?),
                }))
            }
            Action::SeparableHeightGrid { params } => {
                model(params.check_structure())?;
                let resolve = |values: &[Scalar]| {
                    values
                        .iter()
                        .map(|v| v.evaluate_f64(p))
                        .collect::<Result<Vec<_>>>()
                };
                let resolved = mesh_model::separable_height_grid::Params {
                    x: resolve(&params.x)?,
                    y: resolve(&params.y)?,
                    f: resolve(&params.f)?,
                    g: resolve(&params.g)?,
                    base: params.base.evaluate_f64(p)?,
                    bottom: params.bottom.evaluate_f64(p)?,
                    coordinate_bound: params.coordinate_bound.evaluate_f64(p)?,
                    max_rounding_error: params.max_rounding_error.evaluate_f64(p)?,
                    material: params.material,
                };
                Ok(Constructor::Mechanical(Operation::IndexedSurface {
                    params: Box::new(model(resolved.lower())?),
                }))
            }
            Action::IndexedSurface { params } => {
                model(params.check_structure())?;
                let positions = params
                    .positions
                    .iter()
                    .map(|q| {
                        Ok([
                            q[0].evaluate_f64(p)?,
                            q[1].evaluate_f64(p)?,
                            q[2].evaluate_f64(p)?,
                        ])
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(Constructor::Mechanical(Operation::IndexedSurface {
                    params: Box::new(mesh_model::indexed_surface::Params {
                        positions,
                        faces: params.faces.clone(),
                        face_groups: params.face_groups.clone(),
                        vertex_groups: params.vertex_groups.clone(),
                        coordinate_bound: params.coordinate_bound.evaluate_f64(p)?,
                        max_rounding_error: params.max_rounding_error.evaluate_f64(p)?,
                        material: params.material,
                    }),
                }))
            }
            Action::SampledSurface { params } => {
                Ok(Constructor::Mechanical(Operation::SampledSurface {
                    params: Box::new(crate::program_sampled_surface::compile(params, p)?),
                }))
            }
            Action::ClosedSweepResources {
                curve,
                profile,
                initial_up,
                twist_turns,
                material,
            } => Ok(Constructor::Mechanical(
                crate::program_resources::closed_sweep(
                    p,
                    &self.name,
                    curve,
                    profile,
                    initial_up,
                    *twist_turns,
                    *material,
                )?,
            )),
            Action::LoftResources { sections, material } => Ok(Constructor::Loft {
                sections: crate::program_resources::loft(p, &self.name, sections)?,
                material: *material,
            }),
            Action::SweepPathResources {
                path,
                profile,
                up,
                endpoint_frames,
                station_frames,
                start_tangent,
                end_tangent,
                capped,
                material,
            } => Ok(Constructor::Mechanical(crate::program_paths::sweep(
                self.name.as_str(),
                p,
                path,
                profile,
                up,
                *endpoint_frames,
                *station_frames,
                start_tangent.as_ref(),
                end_tangent.as_ref(),
                *capped,
                *material,
            )?)),
            Action::SweepResources {
                side_v_policy,
                curve,
                profile,
                spans,
                up,
                capped,
                material,
            } => Ok(Constructor::Mechanical(Operation::MultiSweep {
                params: crate::program_resources::sweep(
                    p,
                    &self.name,
                    curve,
                    profile,
                    spans,
                    up,
                    *capped,
                    *material,
                    *side_v_policy,
                )?,
            })),
            Action::AppendProfileResource { profile } => {
                Ok(Constructor::Mechanical(Operation::AppendProfile {
                    profile: crate::program_resources::resolve_profile(p, &self.name, profile)?,
                }))
            }
            Action::RetopoDrawQuad {
                points,
                reference,
                material,
            } => Ok(Constructor::Mechanical(Operation::RetopoDrawQuad {
                points: [
                    values(&points[0], p)?,
                    values(&points[1], p)?,
                    values(&points[2], p)?,
                    values(&points[3], p)?,
                ],
                reference: reference.clone(),
                material: *material,
            })),
            Action::AppendProfile { outer, holes } => {
                Ok(Constructor::Mechanical(Operation::AppendProfile {
                    profile: self.compile_profile(outer, holes, p)?,
                }))
            }
            Action::WallPath { params } => Ok(Constructor::Mechanical(Operation::WallPath {
                params: params.compile(p)?,
            })),
            Action::BuildingRoof { params } => {
                Ok(Constructor::Mechanical(Operation::BuildingRoof {
                    params: params.compile(p)?,
                }))
            }
            Action::StairFlights { params } => {
                Ok(Constructor::Mechanical(Operation::StairFlights {
                    params: params.compile(p)?,
                }))
            }
            Action::BranchGraph { params } => Ok(Constructor::Mechanical(Operation::BranchGraph {
                params: params.compile(p)?,
            })),
            Action::ShapedLeaf { params } => Ok(Constructor::Mechanical(Operation::ShapedLeaf {
                params: params.compile(p)?,
            })),
            Action::PlantRosette { params } => {
                Ok(Constructor::Mechanical(Operation::PlantRosette {
                    params: params.compile(p)?,
                }))
            }
            Action::BranchNetwork { params } => {
                Ok(Constructor::Mechanical(Operation::BranchNetwork {
                    params: params.compile(p)?,
                }))
            }
            Action::LeafBlade { params } => Ok(Constructor::Mechanical(Operation::LeafBlade {
                params: params.compile(p)?,
            })),
            Action::Frond { params } => Ok(Constructor::Mechanical(Operation::Frond {
                params: params.compile(p)?,
            })),
            Action::RootFlare { params } => Ok(Constructor::Mechanical(Operation::RootFlare {
                params: params.compile(p)?,
            })),
            Action::Stairs { params } => Ok(Constructor::Mechanical(Operation::Stairs {
                params: params.compile(p)?,
            })),
            Action::MultiSweep { params } => Ok(Constructor::Mechanical(Operation::MultiSweep {
                params: params.compile(p)?,
            })),
            Action::GameConnect { connect } => Ok(Constructor::Mechanical(Operation::Game(
                connect.compile(p)?,
            ))),
            Action::GameSurface {
                surface,
                origin,
                material,
            } => Ok(Constructor::Mechanical(Operation::Game(
                mesh_model::game::GameOperation::Create {
                    surface: surface.compile(p)?,
                    origin: values(origin, p)?,
                    material: *material,
                },
            ))),
            Action::PlaneCut {
                origin,
                normal,
                keep,
                cap,
                cap_material,
                separation,
            } => Ok(Constructor::Mechanical(Operation::PlaneCut {
                origin: values(origin, p)?,
                normal: values(normal, p)?,
                keep: *keep,
                cap: *cap,
                cap_material: *cap_material,
                separation: separation.evaluate(p)?,
            })),
            Action::MechanicalFeature {
                feature,
                origin,
                axis,
                material,
            } => Ok(Constructor::Mechanical(Operation::MechanicalFeature {
                feature: feature.compile(p)?,
                origin: values(origin, p)?,
                axis: *axis,
                material: *material,
            })),
            Action::Loft { sections, material } => {
                if !(2..=32).contains(&sections.len()) {
                    return Err(failure(Some(&self.name), "loft requires 2..32 sections"));
                }
                Ok(Constructor::Loft {
                    sections: sections
                        .iter()
                        .map(|s| s.compile(p))
                        .collect::<Result<_>>()?,
                    material: *material,
                })
            }
            Action::Boolean {
                mode,
                operand,
                matrix,
                offset,
                material,
            } => {
                // Nested edit/loft/boolean actions are rejected by primitive().
                let primitive = Step {
                    name: self.name.clone(),
                    action: *operand.clone(),
                }
                .primitive(p)?;
                Ok(Constructor::Boolean {
                    mode: *mode,
                    primitive,
                    matrix: [
                        values(&matrix[0], p)?,
                        values(&matrix[1], p)?,
                        values(&matrix[2], p)?,
                    ],
                    offset: values(offset, p)?,
                    material: *material,
                })
            }
            _ => Ok(Constructor::Primitive(self.primitive(p)?)),
        }
    }
    fn primitive(&self, p: &Program) -> Result<Primitive> {
        Ok(match &self.action {
            Action::Sphere {
                radius,
                segments,
                rings,
            } => Primitive::Sphere {
                radius: radius.evaluate(p)?,
                segments: *segments,
                rings: *rings,
            },
            Action::Cone {
                radius,
                height,
                segments,
            } => Primitive::Cone {
                radius: radius.evaluate(p)?,
                height: height.evaluate(p)?,
                segments: *segments,
            },
            Action::Frustum {
                bottom_radius,
                top_radius,
                height,
                segments,
            } => Primitive::Frustum {
                bottom_radius: bottom_radius.evaluate(p)?,
                top_radius: top_radius.evaluate(p)?,
                height: height.evaluate(p)?,
                segments: *segments,
            },
            Action::Torus {
                major_radius,
                minor_radius,
                segments,
                minor_segments,
            } => Primitive::Torus {
                major_radius: major_radius.evaluate(p)?,
                minor_radius: minor_radius.evaluate(p)?,
                segments: *segments,
                minor_segments: *minor_segments,
            },
            Action::Capsule {
                radius,
                cylinder_height,
                segments,
                hemisphere_rings,
            } => Primitive::Capsule {
                radius: radius.evaluate(p)?,
                cylinder_height: cylinder_height.evaluate(p)?,
                segments: *segments,
                hemisphere_rings: *hemisphere_rings,
            },
            Action::Profile { outer, holes } => Primitive::Profile {
                profile: self.compile_profile(outer, holes, p)?,
            },
            Action::Box { size } => Primitive::Box {
                size: values(size, p)?,
            },
            Action::Plane { size } => Primitive::Plane {
                size: values(size, p)?,
            },
            Action::Cylinder {
                radius,
                height,
                segments,
            } => Primitive::Cylinder {
                radius: radius.evaluate(p)?,
                height: height.evaluate(p)?,
                segments: *segments,
            },
            Action::RetopoDrawQuad { .. }
            | Action::PlaneCappedProfile { .. }
            | Action::SeparableHeightGrid { .. }
            | Action::IndexedSurface { .. }
            | Action::SampledSurface { .. }
            | Action::AppendProfile { .. }
            | Action::GameConnect { .. }
            | Action::GameSurface { .. }
            | Action::Stairs { .. }
            | Action::WallPath { .. }
            | Action::BranchGraph { .. }
            | Action::ShapedLeaf { .. }
            | Action::PlantRosette { .. }
            | Action::BranchNetwork { .. }
            | Action::LeafBlade { .. }
            | Action::Frond { .. }
            | Action::RootFlare { .. }
            | Action::BuildingRoof { .. }
            | Action::StairFlights { .. }
            | Action::MultiSweep { .. }
            | Action::ResampleProfile { .. }
            | Action::DefineOpenSection { .. }
            | Action::ProfileTransitionResources { .. }
            | Action::PathLoftResources { .. }
            | Action::TwoRailSweepResources { .. }
            | Action::OpenSectionSweepResources { .. }
            | Action::VariableOpenSweepResources { .. }
            | Action::DefineClothoid { .. }
            | Action::DefineCatenary { .. }
            | Action::DefineArc { .. }
            | Action::DefineHelix { .. }
            | Action::DefinePath { .. }
            | Action::SampleCurvePath { .. }
            | Action::DerivePath { .. }
            | Action::JoinPaths { .. }
            | Action::DefineClosedCurve { .. }
            | Action::DeriveCurve { .. }
            | Action::ClosedSweepResources { .. }
            | Action::LoftResources { .. }
            | Action::DefineCurve { .. }
            | Action::DefineProfile { .. }
            | Action::SweepPathResources { .. }
            | Action::SweepResources { .. }
            | Action::AppendProfileResource { .. }
            | Action::PlaneCut { .. }
            | Action::MechanicalFeature { .. }
            | Action::Body { .. }
            | Action::BooleanBody { .. }
            | Action::AttributedBooleanBody { .. }
            | Action::Edit { .. }
            | Action::DefineComponent { .. }
            | Action::Loft { .. }
            | Action::Boolean { .. } => {
                return Err(failure(Some(&self.name), "expected primitive step"));
            }
        })
    }
    pub(super) fn compile(
        &self,
        p: &Program,
        c: &mut Content,
        bodies: &BTreeMap<String, Content>,
    ) -> Result<Command> {
        if let Action::DefineComponent { selection } = &self.action {
            return Ok(Command::DefineComponent {
                name: self.name.clone(),
                selection: selection.clone(),
            });
        }
        let operation = match &self.action {
            Action::Body { .. } => {
                return Err(failure(
                    Some(&self.name),
                    "body definition must execute in an isolated document",
                ));
            }
            Action::BooleanBody {
                mode,
                body,
                matrix,
                offset,
                material,
            }
            | Action::AttributedBooleanBody {
                mode,
                body,
                matrix,
                offset,
                material,
            } => {
                let content = bodies
                    .get(body)
                    .ok_or_else(|| failure(Some(&self.name), "missing named body"))?;
                let mut operand = content.mesh.clone();
                // An isolated body's own steps use the configured executor. Operand placement
                // is explicit CPU preflight, matching the legacy Boolean operand contract.
                operand = model(mesh_model::evaluate_reference(&model(mesh_model::plan(
                    &operand,
                    &Operation::Transform {
                        vertices: operand.vertices.keys().copied().collect(),
                        matrix: [
                            values(&matrix[0], p)?,
                            values(&matrix[1], p)?,
                            values(&matrix[2], p)?,
                        ],
                        offset: values(offset, p)?,
                    },
                ))?))?;
                if let Some(material) = material {
                    for f in operand.faces.values_mut() {
                        f.material = *material;
                    }
                }
                let operand_roles = content
                    .outputs
                    .iter()
                    .filter_map(|(name, s)| {
                        let faces = s
                            .entities
                            .iter()
                            .filter_map(|e| {
                                if let EntityRef::Face(f) = e {
                                    Some(*f)
                                } else {
                                    None
                                }
                            })
                            .collect::<Vec<_>>();
                        if faces.is_empty() {
                            None
                        } else {
                            Some((name.clone(), faces))
                        }
                    })
                    .collect();
                if matches!(self.action, Action::AttributedBooleanBody { .. }) {
                    Operation::AttributedBooleanSolid {
                        kind: *mode,
                        operand: Box::new(operand),
                        operand_roles,
                    }
                } else {
                    Operation::BooleanSolid {
                        kind: *mode,
                        operand: Box::new(operand),
                        operand_roles,
                    }
                }
            }
            Action::Edit { target, operation } => {
                let selection = target
                    .resolve(c, &self.name)
                    .map_err(|e| attach_step(&self.name, e))?;
                // Private selection namespace never collides with a step's output prefix.
                let name = format!("target:{}", self.name);
                c.selections.insert(name.clone(), selection);
                let mut compiled =
                    crate::program_resources::compile_edit(operation, p, &self.name)?;
                crate::program_anatomy::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_surface_control::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_form_control::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_constrained_form::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_facial::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_controlled_bevel::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_connected_bevel::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_quad_bevel_route::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_quad_detail_graph::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_quad_profile_graph::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_edge_path_sweep::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_mirror_weld::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_cap_boundary_region::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_perforated_region_extrude::bind(
                    operation,
                    &mut compiled,
                    c,
                    &self.name,
                )?;
                crate::program_stitch_boundary_loops::bind(
                    operation,
                    &mut compiled,
                    c,
                    &self.name,
                )?;
                crate::program_quad_profile_network::bind(operation, &mut compiled, c, &self.name)?;
                crate::program_quad_profile_network_blended::bind(
                    operation,
                    &mut compiled,
                    c,
                    &self.name,
                )?;
                crate::program_quad_profile_network_extended::bind(
                    operation,
                    &mut compiled,
                    c,
                    &self.name,
                )?;
                crate::program_surface_profile_network::bind(
                    operation,
                    &mut compiled,
                    c,
                    &self.name,
                )?;
                crate::program_quad_profile_network_curved::bind(
                    operation,
                    &mut compiled,
                    c,
                    &self.name,
                )?;
                crate::program_quad_profile_network_refined::bind(
                    operation,
                    &mut compiled,
                    c,
                    &self.name,
                )?;
                if let (
                    Edit::CharacterShape {
                        seeds, pins, masks, ..
                    },
                    SelectionOperation::CharacterShape {
                        seeds: rs,
                        pins: rp,
                        masks: rm,
                        ..
                    },
                ) = (operation, &mut compiled)
                {
                    for (label, target, result) in [("seeds", seeds, rs), ("pins", pins, rp)] {
                        if let Some(target) = target {
                            let selected = target
                                .resolve(c, &self.name)
                                .map_err(|e| attach_step(&self.name, e))?;
                            let key = format!("character:{label}:{}", self.name);
                            c.selections.insert(key.clone(), selected);
                            *result = Some(key);
                        }
                    }
                    for (i, (mask, result)) in masks.iter().zip(rm).enumerate() {
                        let selected = mask
                            .target
                            .resolve(c, &self.name)
                            .map_err(|e| attach_step(&self.name, e))?;
                        let key = format!("character:mask:{}:{i}", self.name);
                        c.selections.insert(key.clone(), selected);
                        result.selection = key;
                    }
                }
                if let (
                    Edit::VariableShell { weights, .. } | Edit::QuadShell { weights, .. },
                    SelectionOperation::VariableShell {
                        weights: resolved, ..
                    }
                    | SelectionOperation::QuadShell {
                        weights: resolved, ..
                    },
                ) = (operation, &mut compiled)
                {
                    for (index, (weight, result)) in weights.iter().zip(resolved).enumerate() {
                        let selected = weight
                            .target
                            .resolve(c, &self.name)
                            .map_err(|e| attach_step(&self.name, e))?;
                        let selection_name = format!("shell_weight:{}:{index}", self.name);
                        c.selections.insert(selection_name.clone(), selected);
                        result.selection = selection_name;
                    }
                }
                if let (
                    Edit::VariableProfileBevel { widths, .. }
                    | Edit::TaperedProfileBevel { widths, .. },
                    SelectionOperation::TaperedProfileBevel {
                        widths: resolved, ..
                    }
                    | SelectionOperation::VariableProfileBevel {
                        widths: resolved, ..
                    },
                ) = (operation, &mut compiled)
                {
                    for (index, (width, result)) in widths.iter().zip(resolved).enumerate() {
                        let selected = width
                            .target
                            .resolve(c, &self.name)
                            .map_err(|e| attach_step(&self.name, e))?;
                        let selection_name = format!("bevel_width:{}:{index}", self.name);
                        c.selections.insert(selection_name.clone(), selected);
                        result.selection = selection_name;
                    }
                }
                if let Some(third) = operation.third_target() {
                    let selected = third
                        .resolve(c, &self.name)
                        .map_err(|e| attach_step(&self.name, e))?;
                    let third_name = format!("branch_third:{}", self.name);
                    c.selections.insert(third_name.clone(), selected);
                    if let SelectionOperation::BranchSurface { third, .. } = &mut compiled {
                        *third = third_name;
                    }
                }
                if let Some(reference_face) = operation.reference_face_target() {
                    let selected = reference_face
                        .resolve(c, &self.name)
                        .map_err(|e| attach_step(&self.name, e))?;
                    let reference_name = format!("bevel_reference:{}", self.name);
                    c.selections.insert(reference_name.clone(), selected);
                    if let SelectionOperation::CustomProfileBevel { reference_face, .. }
                    | SelectionOperation::AngledProfileBevel { reference_face, .. }
                    | SelectionOperation::TaperedProfileBevel { reference_face, .. }
                    | SelectionOperation::VariableProfileBevel { reference_face, .. } =
                        &mut compiled
                    {
                        *reference_face = reference_name;
                    }
                }
                if let Some(seed) = operation.seed_target() {
                    let selected = seed
                        .resolve(c, &self.name)
                        .map_err(|e| attach_step(&self.name, e))?;
                    let seed_name = format!("resample_seed:{}", self.name);
                    c.selections.insert(seed_name.clone(), selected);
                    if let SelectionOperation::ResampleBoundary { seed, .. }
                    | SelectionOperation::QuadResampleBoundary { seed, .. } = &mut compiled
                    {
                        *seed = seed_name;
                    }
                }
                if let (
                    Edit::ControlledShoulderTransition {
                        replace_faces: Some(patch),
                        ..
                    },
                    SelectionOperation::ControlledShoulderTransition { replace_faces, .. },
                ) = (operation, &mut compiled)
                {
                    let selected = patch
                        .resolve(c, &self.name)
                        .map_err(|e| attach_step(&self.name, e))?;
                    let name = format!("shoulder_patch:{}", self.name);
                    c.selections.insert(name.clone(), selected);
                    *replace_faces = Some(name);
                }
                if let Some(second) = operation.bridge_target() {
                    let selected = second
                        .resolve(c, &self.name)
                        .map_err(|e| attach_step(&self.name, e))?;
                    let second_name = format!("bridge_second:{}", self.name);
                    c.selections.insert(second_name.clone(), selected);
                    if let SelectionOperation::ControlledShoulderTransition { second, .. }
                    | SelectionOperation::AdaptiveQuadBridge { second, .. }
                    | SelectionOperation::RetopoBridge { second, .. }
                    | SelectionOperation::QuadTransitionBridge { second, .. }
                    | SelectionOperation::CurvedBridge { second, .. }
                    | SelectionOperation::AttachedLoft { second, .. }
                    | SelectionOperation::AttachedChainLoft { second, .. }
                    | SelectionOperation::SurfaceMatchedBridge { second, .. }
                    | SelectionOperation::BranchSurface { second, .. } = &mut compiled
                    {
                        *second = second_name;
                    }
                }
                if let Edit::FitEdgeChain {
                    deformation: Some(d),
                    ..
                } = operation
                {
                    let selected = d
                        .vertices
                        .resolve(c, &self.name)
                        .map_err(|e| attach_step(&self.name, e))?;
                    let name = format!("chain_region:{}", self.name);
                    c.selections.insert(name.clone(), selected);
                    if let SelectionOperation::FitEdgeChain {
                        deformation: Some(compiled),
                        ..
                    } = &mut compiled
                    {
                        compiled.vertices = name;
                    }
                }
                if let Some(pins) = operation.pin_target() {
                    let selected = pins
                        .resolve(c, &self.name)
                        .map_err(|e| attach_step(&self.name, e))?;
                    let pin_name = format!("space_pins:{}", self.name);
                    c.selections.insert(pin_name.clone(), selected);
                    match &mut compiled {
                        SelectionOperation::BoundaryBlendingRows { pins, .. }
                        | SelectionOperation::BoundaryRowControl { pins, .. }
                        | SelectionOperation::SpaceLoop { pins, .. }
                        | SelectionOperation::SubdivisionDirectionalHandles { pins, .. }
                        | SelectionOperation::SubdivisionJointFit { pins, .. }
                        | SelectionOperation::SubdivisionConstrainedFair { pins, .. }
                        | SelectionOperation::SubdivisionCurveBrush { pins, .. }
                        | SelectionOperation::SubdivisionContourSpacing { pins, .. }
                        | SelectionOperation::SubdivisionFrameFit { pins, .. }
                        | SelectionOperation::SubdivisionViewContourFit { pins, .. }
                        | SelectionOperation::SubdivisionSurfaceHandles { pins, .. }
                        | SelectionOperation::SubdivisionContourFit { pins, .. }
                        | SelectionOperation::SubdivisionPatchFit { pins, .. }
                        | SelectionOperation::SubdivisionCreaseFair { pins, .. }
                        | SelectionOperation::SubdivisionPatchFair { pins, .. }
                        | SelectionOperation::FitPatchBoundary { pins, .. }
                        | SelectionOperation::RemeshTriangles { pins, .. } => {
                            *pins = Some(pin_name)
                        }
                        SelectionOperation::ResampleBoundary { pins, .. }
                        | SelectionOperation::QuadResampleBoundary { pins, .. } => *pins = pin_name,
                        _ => unreachable!("pin target only exists on pin operations"),
                    }
                }
                if let Edit::ConnectVertexPath { vertices } = operation {
                    let mut names = Vec::with_capacity(vertices.len());
                    for (index, vertex) in vertices.iter().enumerate() {
                        let selected = vertex
                            .resolve(c, &self.name)
                            .map_err(|e| attach_step(&self.name, e))?;
                        let name = format!("vertex_path:{}:{index}", self.name);
                        c.selections.insert(name.clone(), selected);
                        names.push(name);
                    }
                    if let SelectionOperation::ConnectVertexPath { vertices } = &mut compiled {
                        *vertices = names;
                    }
                }
                if let Some(side) = operation.rip_target() {
                    let selected = side
                        .resolve(c, &self.name)
                        .map_err(|e| attach_step(&self.name, e))?;
                    let side_name = format!("rip_side:{}", self.name);
                    c.selections.insert(side_name.clone(), selected);
                    match &mut compiled {
                        SelectionOperation::OffsetSurfaceEdgeLoop { side_faces, .. }
                        | SelectionOperation::OffsetInternalEdgeLoop { side_faces, .. }
                        | SelectionOperation::RipEdges { side_faces, .. }
                        | SelectionOperation::RipVertices { side_faces, .. } => {
                            *side_faces = side_name
                        }
                        _ => unreachable!("side target only exists on side-face operations"),
                    }
                }

                if let Some(target) = operation.merge_target() {
                    let selected = target.resolve(c, &self.name)?;
                    let target_name = format!("merge_target:{}", self.name);
                    c.selections.insert(target_name.clone(), selected);
                    if let SelectionOperation::MergeVertices {
                        target: crate::mesh_edit::MergeTarget::Vertex { selection },
                    }
                    | SelectionOperation::CollapseEdgeTo {
                        target: crate::mesh_edit::MergeTarget::Vertex { selection },
                        ..
                    } = &mut compiled
                    {
                        *selection = target_name;
                    }
                }
                if let Edit::EdgeFlange { edge, .. } = operation {
                    let selected = edge.resolve(c, &self.name)?;
                    let edge_name = format!("edge:{}", self.name);
                    c.selections.insert(edge_name.clone(), selected);
                    if let SelectionOperation::EdgeFlange { edge_selection, .. } = &mut compiled {
                        *edge_selection = edge_name;
                    }
                }
                if let Some(exit) = operation.exit_target() {
                    let selected = exit.resolve(c, &self.name)?;
                    let refs = selected.entities.iter().collect::<Vec<_>>();
                    let [EntityRef::Face(face)] = refs.as_slice() else {
                        return Err(failure(
                            Some(&self.name),
                            "pocket exit requires exactly one face",
                        ));
                    };
                    match &mut compiled {
                        SelectionOperation::FeaturePattern { params } => {
                            if let mesh_model::feature_pattern::Feature::Pocket { params } =
                                &mut params.feature
                            {
                                params.termination =
                                    mesh_model::profile_pocket::Termination::Through {
                                        exit_face: *face,
                                    };
                            }
                        }
                        SelectionOperation::ProfilePocket { params } => {
                            params.termination = mesh_model::profile_pocket::Termination::Through {
                                exit_face: *face,
                            };
                        }
                        SelectionOperation::IntegratedPanelSeat { params } => {
                            params.exit_face = *face
                        }
                        _ => unreachable!("exit target only exists on planar cut operations"),
                    }
                }
                resolve_operation(c, &name, &compiled)?
            }
            _ => self.constructor(p)?.operation()?,
        };
        Ok(Command::Operation {
            operation,
            output_prefix: Some(self.name.clone()),
        })
    }
}

#[cfg(test)]
mod subdivision_scalar_tests {
    use super::*;

    fn program() -> Program {
        Program {
            version: VERSION,
            parameters: BTreeMap::new(),
            steps: vec![],
        }
    }

    #[test]
    fn strip_program_threshold_keeps_f64_precision_for_literals_and_parameters() {
        let mut text = String::new();
        for (radius, height) in [(1., 0.), (2., 0.25), (3., 0.)] {
            for [x, y] in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
                text.push_str(&format!("v {} {} {height}\n", x * radius, y * radius));
            }
        }
        for row in 0..2 {
            for i in 0..4 {
                let j = (i + 1) % 4;
                text.push_str(&format!(
                    "f {} {} {} {}\n",
                    row * 4 + i + 1,
                    (row + 1) * 4 + i + 1,
                    (row + 1) * 4 + j + 1,
                    row * 4 + j + 1
                ));
            }
        }
        let mesh =
            mesh_model::obj::import_obj(&text, &mesh_model::obj::ImportOptions::default(), 1)
                .unwrap()
                .mesh;
        let edges = mesh
            .edges
            .iter()
            .filter_map(|(&id, e)| {
                e.vertices
                    .iter()
                    .all(|v| mesh.vertices[v][2] == 0.25)
                    .then_some(id)
            })
            .collect::<Vec<_>>();
        // This strict threshold rounds UP to .25 in f32. A .25-high row must
        // still fail when the authored f64 literal or parameter is smaller.
        let threshold = 0.24999999999;
        assert_eq!(threshold as f32, 0.25);
        let mut program = program();
        program.parameters.insert(
            "error".into(),
            Parameter {
                value: threshold,
                min: 0.,
                max: 1.,
            },
        );
        for scalar in [
            Scalar::Literal(threshold),
            Scalar::Parameter(ParameterRef {
                parameter: "error".into(),
                scale: 1.,
                offset: 0.,
            }),
        ] {
            let edit = Edit::QuadStripRemove {
                max_surface_error: scalar,
            };
            let SelectionOperation::QuadStripRemove { params } = edit.compile(&program).unwrap()
            else {
                unreachable!()
            };
            assert_eq!(params.max_surface_error, threshold);
            assert!(mesh_model::quad_strip_remove::build(&mesh, &edges, &params).is_err());
        }
        let edit = Edit::QuadStripRemove {
            max_surface_error: Scalar::Literal(0.25),
        };
        let SelectionOperation::QuadStripRemove { params } = edit.compile(&program).unwrap() else {
            unreachable!()
        };
        assert!(mesh_model::quad_strip_remove::build(&mesh, &edges, &params).is_ok());
    }

    #[test]
    fn finite_f64_scalars_preserve_existing_f32_range_checks() {
        let program = program();
        for scalar in [
            Scalar::Literal(f64::MAX),
            Scalar::Literal(f64::MIN_POSITIVE),
        ] {
            assert!(scalar.evaluate_f64(&program).is_ok());
            assert!(scalar.evaluate(&program).is_err());
        }
        assert!(
            Scalar::Literal(f64::INFINITY)
                .evaluate_f64(&program)
                .is_err()
        );
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ChainDeformationTarget {
    pub vertices: Target,
    pub iterations: u32,
    pub tolerance: Scalar,
}
