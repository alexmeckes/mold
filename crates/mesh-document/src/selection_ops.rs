use crate::{
    ChainDeformationSelection, mesh_edit, program, program_anatomy, program_cap_boundary_region,
    program_character, program_connected_bevel, program_constrained_form, program_controlled_bevel,
    program_edge_path_sweep, program_facial, program_form_control,
    program_perforated_region_extrude, program_quad_bevel_route, program_quad_detail_graph,
    program_quad_profile_graph, program_quad_profile_network, program_quad_profile_network_blended,
    program_quad_profile_network_curved, program_quad_profile_network_extended,
    program_quad_profile_network_refined, program_shoulders, program_stitch_boundary_loops,
    program_surface_control, program_surface_profile_network, program_surface_profile_paths,
    program_surface_profile_paths_finished, program_variable_shell,
};
use mesh_model::{FaceShading, QuadDiagonal};
use serde::{Deserialize, Serialize};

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
