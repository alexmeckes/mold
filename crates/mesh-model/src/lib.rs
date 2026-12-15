#![forbid(unsafe_code)]
//! Logical polygon modeling and bounded GPU construction recipes.
pub mod adaptive_quad_bridge;
pub mod arap_deform;
pub mod attribute_preservation;
pub mod authored_curve;
pub mod authored_path;
pub mod authored_surface_profiles;
pub mod branch_graph;
pub mod branch_network;
pub mod branch_surface;
pub mod building_roof;
pub mod cap_boundary_region;
pub mod catenary;
pub mod character_detail;
pub mod character_remesh;
pub mod character_retopology;
pub mod character_shape;
pub mod character_skin;
pub mod character_topology;
pub mod character_weights;
pub mod closed_asset_pattern;
pub mod clothoid;
pub mod connected_quad_bevel;
pub mod copy_face_region;
pub mod curve_asset_pattern;
pub mod edge_path_sweep;
pub mod frond;
pub mod indexed_surface;
pub mod leaf_blade;
pub mod mirror_weld;
pub mod parting_cut;
pub mod path_deform;
pub mod perforated_region_extrude;
pub mod plane_capped_profile;
pub mod plane_trim;
pub mod profile_transition;
pub mod rail_surface;
pub mod sampled_surface;
pub mod section_extrude;
pub mod separable_height_grid;
pub mod stage_timing;
pub mod stitch_boundary_loops;
pub mod surface_asset_attachment;
pub use profile_transition::{
    PathLoftParams, PathLoftStation, TransitionHole, TransitionLoop, TransitionProfile,
    TransitionSection,
};
pub use rail_surface::{OpenSectionSweepParams, SurfaceTopology, TwoRailSweepParams};
pub mod variable_open_sweep;
pub use variable_open_sweep::{OpenSweepStation, VariableOpenSweepParams};
pub mod attached_chain_loft;
pub use attached_chain_loft::{AttachedChainLoftParams, OpenChainLoftSection};
pub mod plant_rosette;
pub mod quad_bevel_route;
pub mod quad_bevel_route_controls;
pub mod quad_detail_graph;
pub mod quad_profile_graph;
pub mod quad_profile_network;
pub mod retaining_wall;
pub mod root_flare;
pub mod shaped_leaf;
pub mod stair_flights;
pub mod stairs;
pub mod surface_profile_network;
pub mod surface_support;
pub mod terrain_corridor;
pub mod terrain_earthwork;
pub mod terrain_footprint;
pub mod terrain_grade;
pub mod terrain_network;
pub mod terrain_strip;
pub mod wall_path;
pub use quad_bevel_route_controls::{
    Ending as BevelQuadRouteEnding, Params as BevelQuadRouteParams,
};
pub mod boundary_blending_rows;
pub mod boundary_row_control;
pub mod controlled_quad_bevel;
pub mod controlled_shoulder_transition;
pub mod curve_sculpt;
pub mod dimensional_profile_junction;
pub mod directional_quad_shell;
mod fit_patch_boundary;
pub mod generated_pole_patch;
pub mod guided_irregular_quad_fill;
pub mod inset_curved_region;
pub mod inset_surface_region;
pub mod irregular_quad_fill;
pub mod partial_quad_strip_insert;
pub mod partial_quad_strip_remove;
pub mod perforated_surface_inset;
pub mod precise;
pub mod profile_junction_patch;
pub mod profile_quad_row;
pub mod quad_chain_bevel;
pub mod quad_chain_stations;
pub mod quad_corner_bevel;
pub mod quad_inset_band;
pub mod quad_junction;
pub mod quad_patch_replace;
pub mod quad_pole_route;
pub mod quad_region_inset;
pub mod quad_resample_boundary;
pub mod quad_shell;
pub mod quad_strip_remove;
mod quad_support_rows;
pub mod quad_transition_bridge;
pub mod solved_partial_quad_strip_insert;
pub mod solved_partial_quad_strip_remove;
pub mod solved_quad_junction;
pub mod solved_quad_strip_insert;
pub mod surface_matched_bridge;
pub mod surface_matched_fill;
pub mod surface_offset_band;
pub mod surface_support_loop;
pub mod surface_trace;
pub mod tangent_junction_patch;
pub mod terminated_quad_bevel;
pub mod variable_profile_bevel;
pub use surface_matched_bridge::SurfaceMatchedBridgeParameters;
pub use surface_matched_fill::SurfaceMatchedFillParameters;
pub mod angled_profile_bevel;
mod append_profile;
pub mod attached_loft;
pub mod nonplanar_quad_fill;
pub mod variable_shell;
pub use attached_loft::{Parameters as AttachedLoftParameters, Section as AttachedLoftSection};
pub use nonplanar_quad_fill::Parameters as NonplanarQuadFillParameters;
pub mod articulated;
pub mod assembly;
pub mod assembly_clearance;
pub mod attached_curve_extrude;
mod attribute_transfer;
pub mod boundary_extrude;
pub mod boundary_resample;
pub mod connect_vertex_path;
pub mod curved_bridge;
pub mod curved_region_extrude;
pub mod curved_triangle_rotate;
pub mod custom_profile_bevel;
pub mod dissolve;
pub mod edge_offset;
pub mod edge_split;
pub mod export_checks;
pub mod extrude_normal_region;
pub mod face_conversion;
pub mod face_subdivide;
pub mod guided_quad_fill;
pub mod individual_faces;
pub mod internal_edge_offset;
pub mod knife_path;
pub mod loop_shaping;
pub mod merge_vertices;
pub mod open_edge_offset;
pub mod region_extrude_transform;
pub mod rip;
pub mod rounded_vertex_bevel;
pub mod shrink_fatten;
pub mod spherize;
pub mod spin_extrude;
pub mod subassemblies;
pub mod surface_edge_split;
pub mod surface_knife;
pub mod surface_wireframe;
pub mod targeted_collapse;
pub mod vertex_bevel;
pub mod vertex_slide;
pub mod wireframe;
/// Attribute policy for newly generated isolated prismatic bevel strips.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BevelAttributePolicy {
    /// Preserve this operation's legacy optional-channel contract.
    #[default]
    Legacy,
    /// Preserve retained charts; create a strip chart and sample colors from
    /// the lower-ID side face's original edge endpoints, without cross-chart blending.
    GeneratedCharts,
}
impl BevelAttributePolicy {
    pub fn is_legacy(&self) -> bool {
        *self == Self::Legacy
    }
}
pub mod collision;
pub mod quality;
use serde::{Deserialize, Serialize};
pub mod bevel;
pub mod bevel_profile;
pub mod boolean;
pub mod closed_path_feature;
pub mod conform;
mod connected_bevel;
mod connected_bevel_junction;
pub mod curve_repeat;
pub mod deform;
mod detail_plan;
pub mod edge_flange;
pub mod feature_pattern;
mod fillet;
pub mod fitted_panel;
pub mod game;
pub mod integrated_panel;
mod lattice;
mod local_bevel;
pub mod loft;
pub mod mechanical;
pub mod multi_sweep;
pub mod opening_rim;
pub mod panel_seat;
pub mod path_feature;
pub mod planar_offset;
pub mod profile_solid;
pub use profile_solid::{
    ProfileExtrudeDraftParams, ProfileExtrudeSteppedParams, ProfileHollowParams, ProfileStation,
};
pub mod pocket_finish;
mod prismatic_bevel;
pub mod profile_pocket;
mod profile_tools;
pub use planar_offset::{ProfileOffsetBandParams, ProfileOffsetJoin, ProfileOffsetJoinedParams};
pub mod raised_profile;
mod rounded_bevel;
pub use profile_tools::offset_profile_loops;
pub mod region;
pub use region::RegionAttributePolicy;
pub mod diagnostics;
pub mod repetition;
pub mod shell_finish;
mod solid_orientation;
pub mod subdivision;
pub mod subdivision_constraint;
pub mod subdivision_contour_spacing;
pub mod subdivision_crease_fair;
pub mod subdivision_curve_brush;
pub mod subdivision_directional;
pub mod subdivision_fit;
pub mod subdivision_form;
pub mod subdivision_patch_fair;
pub mod subdivision_surface;
pub mod surface_attach;
pub mod surface_path;
pub mod surface_region;
pub use boolean::BooleanKind;
pub use loft::LoftSection;
pub mod constructors;
pub mod quad;
pub mod shading;
pub use quad::QuadDiagonal;
pub use shading::FaceShading;
pub mod obj;
pub mod profile;
pub mod profile_extrude;
pub mod quad_edit;
pub mod revolve;
pub mod sweep;
pub use profile::{Profile, ProfileHole, ProfileShape};
pub mod queries;
pub mod spatial;
mod topology_ids;
use std::collections::{BTreeMap, BTreeSet};
macro_rules! id {
    ($n:ident) => {
        #[derive(
            Clone,
            Copy,
            Debug,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            Serialize,
            Deserialize,
            schemars::JsonSchema,
        )]
        pub struct $n(pub u64);
        impl From<u64> for $n {
            fn from(value: u64) -> Self {
                Self(value)
            }
        }
    };
}
id!(VertexId);
id!(FaceId);
id!(EdgeId);
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolyFace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quad_diagonal: Option<QuadDiagonal>,
    #[serde(default, skip_serializing_if = "FaceShading::is_flat")]
    pub shading: FaceShading,
    pub vertices: Vec<VertexId>,
    pub corner_uvs: Vec<[f32; 2]>,
    pub material: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hole_starts: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hole_names: Vec<String>,
}
impl PolyFace {
    pub fn ring_ranges(&self) -> Result<Vec<std::ops::Range<usize>>, ModelError> {
        let n = self.vertices.len();
        if n > 1024
            || self.hole_starts.len() > 16
            || self.hole_names.len() != self.hole_starts.len()
        {
            return Err(unsupported("profile boundary budget or hole-name count"));
        }
        let mut names = BTreeSet::new();
        for name in &self.hole_names {
            if name.is_empty()
                || name.len() > 64
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                || !names.insert(name)
            {
                return Err(invalid(
                    "hole names must be unique ASCII alphanumeric/_.- strings of 1..64 bytes",
                ));
            }
        }
        let mut starts = vec![0];
        starts.extend(self.hole_starts.iter().map(|&s| s as usize));
        starts.push(n);
        let mut ranges = vec![];
        for pair in starts.windows(2) {
            if pair[1] <= pair[0] || pair[1] > n || !(3..=64).contains(&(pair[1] - pair[0])) {
                return Err(unsupported("each profile boundary requires 3..64 corners"));
            }
            ranges.push(pair[0]..pair[1]);
        }
        Ok(ranges)
    }
    pub fn rings(&self) -> Result<Vec<&[VertexId]>, ModelError> {
        Ok(self
            .ring_ranges()?
            .into_iter()
            .map(|r| &self.vertices[r])
            .collect())
    }
    pub fn boundary_corner_pairs(&self) -> Result<Vec<(usize, usize)>, ModelError> {
        let mut edges = vec![];
        for r in self.ring_ranges()? {
            for i in r.clone() {
                edges.push((i, if i + 1 == r.end { r.start } else { i + 1 }));
            }
        }
        Ok(edges)
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolyEdge {
    pub vertices: [VertexId; 2],
    pub seam: bool,
    pub crease: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolyMesh {
    #[serde(default, skip_serializing_if = "game::Attributes::is_empty")]
    pub game_attributes: game::Attributes,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub vertices: BTreeMap<VertexId, [f32; 3]>,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub faces: BTreeMap<FaceId, PolyFace>,
    #[serde(deserialize_with = "deserialize_id_map")]
    pub edges: BTreeMap<EdgeId, PolyEdge>,
    pub next_id: u64,
}
// Tagged command/operation enums buffer map keys as strings. Decode mesh maps
// explicitly so nested Boolean operands round-trip without relaxing scalar ID types.
fn deserialize_id_map<'de, D, K, V>(d: D) -> Result<BTreeMap<K, V>, D::Error>
where
    D: serde::Deserializer<'de>,
    K: From<u64> + Ord,
    V: Deserialize<'de>,
{
    let entries = BTreeMap::<String, V>::deserialize(d)?;
    let mut result = BTreeMap::new();
    for (key, value) in entries {
        let id = key.parse::<u64>().map_err(serde::de::Error::custom)?;
        if key != id.to_string() {
            return Err(serde::de::Error::custom(
                "mesh ID map keys must be canonical unsigned decimals",
            ));
        }
        result.insert(K::from(id), value);
    }
    Ok(result)
}
impl Default for PolyMesh {
    fn default() -> Self {
        Self {
            vertices: BTreeMap::new(),
            faces: BTreeMap::new(),
            edges: BTreeMap::new(),
            next_id: 1,
            game_attributes: Default::default(),
        }
    }
}
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("{0}")]
    Diagnostic(Box<diagnostics::Diagnostic>),
    #[error("geometric intersections: {diagnostics:?}")]
    Intersection {
        diagnostics: Vec<spatial::IntersectionDiagnostic>,
        /// IDs in diagnostics belong to this unpublished candidate. Callers
        /// retaining stable identities must reserve through this high-water mark.
        candidate_next_id: u64,
    },
    #[error("invalid model: {0}")]
    Invalid(String),
    #[error("unsupported operation: {0}")]
    Unsupported(String),
}
fn invalid(s: impl Into<String>) -> ModelError {
    ModelError::Invalid(s.into())
}
fn unsupported(s: impl Into<String>) -> ModelError {
    ModelError::Unsupported(s.into())
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Primitive {
    Sphere {
        radius: f32,
        segments: u32,
        rings: u32,
    },
    Cone {
        radius: f32,
        height: f32,
        segments: u32,
    },
    Frustum {
        bottom_radius: f32,
        top_radius: f32,
        height: f32,
        segments: u32,
    },
    Torus {
        major_radius: f32,
        minor_radius: f32,
        segments: u32,
        minor_segments: u32,
    },
    Capsule {
        radius: f32,
        cylinder_height: f32,
        segments: u32,
        hemisphere_rings: u32,
    },
    Profile {
        profile: Profile,
    },
    Plane {
        size: [f32; 2],
    },
    Box {
        size: [f32; 3],
    },
    Cylinder {
        radius: f32,
        height: f32,
        segments: u32,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(
    tag = "kind",
    content = "parameters",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Operation {
    IndexedSurface {
        params: Box<indexed_surface::Params>,
    },
    SampledSurface {
        params: Box<sampled_surface::Params>,
    },
    QuadPatchReplace {
        faces: Vec<FaceId>,
        params: Box<quad_patch_replace::QuadPatchReplaceParams>,
    },
    InsetSurfaceRegion {
        faces: Vec<FaceId>,
        params: inset_surface_region::Params,
    },
    InsetPerforatedSurfaceRegion {
        faces: Vec<FaceId>,
        holes: Vec<perforated_region_extrude::NamedHole>,
        params: Box<perforated_surface_inset::Params>,
    },
    BevelQuadChain {
        edges: Vec<EdgeId>,
        params: quad_chain_bevel::Params,
    },
    BevelQuadChainControlled {
        edges: Vec<EdgeId>,
        params: controlled_quad_bevel::Params,
    },
    QuadProfileNetwork {
        faces: Vec<FaceId>,
        edges: Vec<EdgeId>,
        params: quad_profile_network::Params,
    },
    QuadProfileNetworkBlended {
        faces: Vec<FaceId>,
        edges: Vec<EdgeId>,
        params: quad_profile_network::CurvedParams,
    },
    TerrainCorridor {
        faces: Vec<FaceId>,
        params: terrain_corridor::TerrainCorridorParams,
    },
    TerrainEarthwork {
        faces: Vec<FaceId>,
        params: terrain_earthwork::TerrainEarthworkParams,
    },
    RetainingWall {
        faces: Vec<FaceId>,
        params: retaining_wall::RetainingWallParams,
    },
    Stairs {
        params: stairs::StairsParams,
    },
    WallPath {
        params: wall_path::WallPathParams,
    },
    BranchGraph {
        params: branch_graph::BranchGraphParams,
    },
    ShapedLeaf {
        params: shaped_leaf::ShapedLeafParams,
    },
    PlantRosette {
        params: plant_rosette::PlantRosetteParams,
    },
    BranchNetwork {
        params: branch_network::BranchNetworkParams,
    },
    LeafBlade {
        params: leaf_blade::LeafBladeParams,
    },
    Frond {
        params: frond::FrondParams,
    },
    RootFlare {
        params: root_flare::RootFlareParams,
    },
    BuildingRoof {
        params: building_roof::BuildingRoofParams,
    },
    StairFlights {
        params: stair_flights::StairFlightsParams,
    },
    TerrainGrade {
        faces: Vec<FaceId>,
        params: terrain_grade::TerrainGradeParams,
    },
    TerrainFootprint {
        faces: Vec<FaceId>,
        params: terrain_footprint::TerrainFootprintParams,
    },
    TerrainNetwork {
        faces: Vec<FaceId>,
        params: terrain_network::TerrainNetworkParams,
    },
    TerrainStrip {
        faces: Vec<FaceId>,
        params: terrain_strip::TerrainStripParams,
    },
    SurfaceProfilePaths {
        faces: Vec<FaceId>,
        params: Box<authored_surface_profiles::Params>,
    },
    SurfaceProfilePathsFinished {
        faces: Vec<FaceId>,
        params: Box<authored_surface_profiles::FinishedParams>,
    },
    SurfaceProfileNetwork {
        faces: Vec<FaceId>,
        edges: Vec<EdgeId>,
        params: Box<surface_profile_network::Params>,
    },
    QuadProfileNetworkExtended {
        faces: Vec<FaceId>,
        edges: Vec<EdgeId>,
        params: quad_profile_network::ExtendedParams,
    },
    QuadProfileNetworkCurved {
        faces: Vec<FaceId>,
        edges: Vec<EdgeId>,
        params: quad_profile_network::CurvedParams,
    },
    QuadProfileNetworkRefined {
        faces: Vec<FaceId>,
        edges: Vec<EdgeId>,
        params: quad_profile_network::RefinedParams,
    },
    QuadProfileGraph {
        faces: Vec<FaceId>,
        edges: Vec<EdgeId>,
        params: quad_profile_graph::Params,
    },
    QuadDetailGraph {
        edges: Vec<EdgeId>,
        params: quad_detail_graph::Params,
    },
    BevelQuadRoute {
        edges: Vec<EdgeId>,
        params: quad_bevel_route::Params,
    },
    BevelQuadChainsConnected {
        edges: Vec<EdgeId>,
        params: connected_quad_bevel::Params,
    },
    InsertQuadChainStations {
        edges: Vec<EdgeId>,
        params: quad_chain_stations::Params,
    },
    BevelQuadChainTerminated {
        edges: Vec<EdgeId>,
        params: terminated_quad_bevel::Params,
    },
    BevelQuadCorner {
        edges: Vec<EdgeId>,
        params: quad_corner_bevel::Params,
    },
    InsetCurvedRegion {
        faces: Vec<FaceId>,
        params: inset_curved_region::Params,
    },
    QuadRegionInset {
        faces: Vec<FaceId>,
        params: quad_region_inset::Params,
    },
    QuadInsetBand {
        faces: Vec<FaceId>,
        params: quad_inset_band::QuadInsetBandParams,
    },
    SolvedPartialQuadStripRemove {
        faces: Vec<FaceId>,
        params: Box<solved_partial_quad_strip_remove::Params>,
    },
    SolvedQuadStripInsert {
        faces: Vec<FaceId>,
        params: solved_quad_strip_insert::Params,
    },
    ProfileQuadRow {
        edges: Vec<EdgeId>,
        params: Box<profile_quad_row::Params>,
    },
    SolvedPartialQuadStripInsert {
        faces: Vec<FaceId>,
        params: solved_partial_quad_strip_insert::Params,
    },
    PartialQuadStripInsert {
        faces: Vec<FaceId>,
        params: Box<partial_quad_strip_insert::Params>,
    },
    PartialQuadStripRemove {
        faces: Vec<FaceId>,
        params: Box<partial_quad_strip_remove::Params>,
    },
    QuadStripRemove {
        edges: Vec<EdgeId>,
        params: quad_strip_remove::Params,
    },

    SurfaceOffsetBand {
        faces: Vec<FaceId>,
        params: surface_offset_band::Params,
    },
    IrregularQuadFill {
        edges: Vec<EdgeId>,
        params: Box<irregular_quad_fill::IrregularQuadFillPatch>,
    },
    ProfileJunctionPatch {
        faces: Vec<FaceId>,
        params: Box<profile_junction_patch::Params>,
    },
    DimensionalProfileJunction {
        faces: Vec<FaceId>,
        params: Box<dimensional_profile_junction::Params>,
    },
    BoundaryBlendingRows {
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
        params: Box<boundary_blending_rows::Params>,
    },
    BoundaryRowControl {
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
        params: Box<boundary_row_control::Params>,
    },
    TangentJunctionPatch {
        faces: Vec<FaceId>,
        params: Box<tangent_junction_patch::Params>,
    },
    GeneratedPolePatch {
        faces: Vec<FaceId>,
        params: Box<generated_pole_patch::Params>,
    },
    ControlledShoulderTransition {
        first: Vec<EdgeId>,
        second: Vec<EdgeId>,
        #[serde(default)]
        replace_faces: Vec<FaceId>,
        params: Box<controlled_shoulder_transition::Params>,
    },
    GuidedIrregularQuadFill {
        edges: Vec<EdgeId>,
        params: Box<guided_irregular_quad_fill::Params>,
    },
    RemeshDensity {
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
        params: character_remesh::DensityRemeshParams,
        reference: Box<character_topology::ReferenceSurface>,
    },
    VolumeArap {
        vertices: Vec<VertexId>,
        pins: Vec<VertexId>,
        handles: Vec<arap_deform::Handle>,
        params: arap_deform::VolumeParams,
    },
    SurfaceTrace {
        faces: Vec<FaceId>,
        params: surface_trace::Params,
    },
    CurveSculpt {
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
        masks: Vec<character_shape::VertexMaskGroup>,
        params: Box<curve_sculpt::Params>,
    },
    ArapDeform {
        vertices: Vec<VertexId>,
        pins: Vec<VertexId>,
        handles: Vec<arap_deform::Handle>,
        params: arap_deform::Params,
    },
    SubdivisionDirectionalHandles {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<subdivision_directional::Params>,
    },
    SubdivisionJointFit {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<subdivision_constraint::JointFitParams>,
    },
    SubdivisionConstrainedFair {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<subdivision_constraint::FairParams>,
    },
    /// Bounded reference-guided fitting on the opt-in precise polygon path.
    SubdivisionSurfaceFit {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<precise::reconstruction::Params>,
    },
    SubdivisionCurveBrush {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<subdivision_curve_brush::Params>,
    },
    SubdivisionContourSpacing {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<subdivision_contour_spacing::Params>,
    },
    SubdivisionFrameFit {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<subdivision_form::FrameFitParams>,
    },
    SubdivisionViewContourFit {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<subdivision_form::ViewContourFitParams>,
    },
    SubdivisionSurfaceHandles {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        handles: Vec<subdivision_surface::Handle>,
        params: subdivision_surface::Params,
    },
    SubdivisionContourFit {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<subdivision_fit::ContourParams>,
    },
    SubdivisionPatchFit {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: Box<subdivision_fit::PatchParams>,
    },
    SubdivisionPatchFair {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: subdivision_patch_fair::Params,
    },
    SubdivisionCreaseFair {
        faces: Vec<FaceId>,
        #[serde(default)]
        pins: Vec<VertexId>,
        params: subdivision_crease_fair::Params,
    },
    SolvedQuadJunction {
        faces: Vec<FaceId>,
        params: Box<solved_quad_junction::Params>,
    },
    QuadJunction {
        faces: Vec<FaceId>,
        params: Box<quad_junction::QuadJunctionPatch>,
    },
    RetopoStrip {
        edges: Vec<EdgeId>,
        params: character_retopology::StripParameters,
        reference: Box<character_topology::ReferenceSurface>,
    },
    RetopoBridge {
        first: Vec<EdgeId>,
        second: Vec<EdgeId>,
        params: Box<character_retopology::BridgeParameters>,
        reference: Box<character_topology::ReferenceSurface>,
    },
    RetopoPatch {
        edges: Vec<EdgeId>,
        params: Box<NonplanarQuadFillParameters>,
        reference: Box<character_topology::ReferenceSurface>,
    },
    RemeshTriangles {
        faces: Vec<FaceId>,
        pins: Vec<VertexId>,
        params: character_remesh::RemeshParams,
        reference: Box<character_topology::ReferenceSurface>,
    },
    CharacterShape {
        vertices: Vec<VertexId>,
        seeds: Vec<VertexId>,
        pins: Vec<VertexId>,
        masks: Vec<character_shape::VertexMaskGroup>,
        params: Box<character_shape::CharacterShapeParams>,
    },
    QuadPoleRoute {
        edge: EdgeId,
        params: quad_pole_route::Params,
    },
    QuadPoleRelocate {
        edge: EdgeId,
        rotation: u32,
        max_distance: f32,
    },
    QuadRotateEdge {
        edge: EdgeId,
        rotation: u32,
    },
    RetopoDrawQuad {
        points: [[f32; 3]; 4],
        reference: Box<character_topology::ReferenceSurface>,
        material: u32,
    },
    RetopoExtrudeQuad {
        edge: EdgeId,
        points: [[f32; 3]; 2],
        reference: Box<character_topology::ReferenceSurface>,
    },
    RetopoRelax {
        vertices: Vec<VertexId>,
        reference: Box<character_topology::ReferenceSurface>,
        factor: f32,
        iterations: u32,
    },
    TaperedProfileBevel {
        edges: Vec<EdgeId>,
        reference_face: FaceId,
        params: variable_profile_bevel::VariableProfileBevelParams,
    },
    QuadTransitionBridge {
        first: Vec<EdgeId>,
        second: Vec<EdgeId>,
        first_anchor: [f32; 3],
        second_anchor: [f32; 3],
        anchor_tolerance: f32,
    },
    AdaptiveQuadBridge {
        first: Vec<EdgeId>,
        second: Vec<EdgeId>,
        params: Box<adaptive_quad_bridge::Params>,
    },
    QuadResampleBoundary {
        edges: Vec<EdgeId>,
        seed: VertexId,
        pins: Vec<VertexId>,
        count: u32,
    },
    OffsetSurfaceEdgeLoop {
        edges: Vec<EdgeId>,
        side_faces: Vec<FaceId>,
        distance: f32,
        miter_limit: f32,
    },
    VariableProfileBevel {
        edges: Vec<EdgeId>,
        reference_face: FaceId,
        params: variable_profile_bevel::VariableProfileBevelParams,
    },
    DirectionalQuadShell {
        faces: Vec<FaceId>,
        params: directional_quad_shell::DirectionalQuadShellParams,
    },
    QuadShell {
        faces: Vec<FaceId>,
        params: quad_shell::QuadShellParams,
    },
    SurfaceMatchedBridge {
        first: Vec<EdgeId>,
        second: Vec<EdgeId>,
        params: SurfaceMatchedBridgeParameters,
    },
    SurfaceMatchedFill {
        edges: Vec<EdgeId>,
        params: SurfaceMatchedFillParameters,
    },
    BranchSurface {
        first: Vec<EdgeId>,
        second: Vec<EdgeId>,
        third: Vec<EdgeId>,
        params: branch_surface::BranchSurfaceParams,
    },
    AttachedLoft {
        first: Vec<EdgeId>,
        second: Vec<EdgeId>,
        params: AttachedLoftParameters,
    },
    AttachedChainLoft {
        first: Vec<EdgeId>,
        second: Vec<EdgeId>,
        params: AttachedChainLoftParams,
    },
    NonplanarQuadFill {
        edges: Vec<EdgeId>,
        params: NonplanarQuadFillParameters,
    },
    VariableShell {
        faces: Vec<FaceId>,
        params: variable_shell::VariableShellParams,
    },
    AngledProfileBevel {
        edges: Vec<EdgeId>,
        reference_face: FaceId,
        width: f32,
        profile: Vec<[f32; 2]>,
    },
    CustomProfileBevel {
        edges: Vec<EdgeId>,
        reference_face: FaceId,
        width: f32,
        profile: Vec<[f32; 2]>,
    },
    GuidedQuadFill {
        edges: Vec<EdgeId>,
        corners: [[f32; 3]; 4],
        anchor_tolerance: f32,
        bulge: [f32; 3],
        tangents: [[f32; 3]; 4],
        material: u32,
    },
    ExtrudeAlongCurve {
        edges: Vec<EdgeId>,
        params: attached_curve_extrude::Params,
    },
    OffsetEdgeChain {
        edges: Vec<EdgeId>,
        distance: f32,
        miter_limit: f32,
        endpoints: open_edge_offset::EndpointTreatment,
    },
    OffsetInternalEdgeLoop {
        edges: Vec<EdgeId>,
        side_faces: Vec<FaceId>,
        distance: f32,
        miter_limit: f32,
    },
    ResampleBoundary {
        edges: Vec<EdgeId>,
        seed: VertexId,
        pins: Vec<VertexId>,
        count: u32,
    },
    CurvedBridge {
        first: Vec<EdgeId>,
        second: Vec<EdgeId>,
        first_anchor: [f32; 3],
        second_anchor: [f32; 3],
        anchor_tolerance: f32,
        controls: [[f32; 3]; 2],
        segments: u32,
        bulge_scale: f32,
        twist_radians: f32,
    },
    SurfaceWireframe {
        faces: Vec<FaceId>,
        width: f32,
        thickness: f32,
    },

    OffsetEdgeLoop {
        edges: Vec<EdgeId>,
        distance: f32,
        miter_limit: f32,
    },
    Wireframe {
        faces: Vec<FaceId>,
        width: f32,
        thickness: f32,
    },
    RoundedBevelVertices {
        vertices: Vec<VertexId>,
        width: f32,
        segments: u32,
    },
    Spherize {
        vertices: Vec<VertexId>,
        center: [f32; 3],
        radii: [f32; 3],
        strength: f32,
    },

    ShrinkFatten {
        vertices: Vec<VertexId>,
        distance: f32,
        normal_mode: shrink_fatten::NormalMode,
    },
    CircularizeLoop {
        edges: Vec<EdgeId>,
        center: [f32; 3],
        normal: [f32; 3],
        axis: [f32; 3],
        radii: [f32; 2],
        strength: f32,
    },
    FitPatchBoundary {
        faces: Vec<FaceId>,
        points: Vec<[f32; 3]>,
        landmarks: Vec<loop_shaping::CurveLandmark>,
        pins: Vec<VertexId>,
        strength: f32,
        params: arap_deform::Params,
    },
    FitLoopCurve {
        edges: Vec<EdgeId>,
        points: Vec<[f32; 3]>,
        landmarks: Vec<loop_shaping::CurveLandmark>,
        strength: f32,
    },
    FitEdgeChain {
        edges: Vec<EdgeId>,
        points: Vec<[f32; 3]>,
        landmarks: Vec<loop_shaping::CurveLandmark>,
        strength: f32,
        #[serde(default)]
        deformation: Option<loop_shaping::ChainDeformation>,
    },
    SpaceLoop {
        edges: Vec<EdgeId>,
        pins: Vec<VertexId>,
        strength: f32,
    },
    SpinExtrude {
        edges: Vec<EdgeId>,
        center: [f32; 3],
        axis: [f32; 3],
        angle_degrees: f32,
        axial_distance: f32,
        segments: u32,
    },
    TriangulateFaces {
        faces: Vec<FaceId>,
    },
    TrianglesToQuads {
        edges: Vec<EdgeId>,
    },
    VertexSlide {
        vertices: Vec<VertexId>,
        rails: Vec<[VertexId; 2]>,
        factor: f32,
    },
    RipEdges {
        edges: Vec<EdgeId>,
        side_faces: Vec<FaceId>,
        offset: [f32; 3],
    },
    RipVertices {
        vertices: Vec<VertexId>,
        side_faces: Vec<FaceId>,
        offset: [f32; 3],
    },
    DissolveVertices {
        vertices: Vec<VertexId>,
    },
    DissolveEdgesRegion {
        edges: Vec<EdgeId>,
    },
    DissolveFaces {
        faces: Vec<FaceId>,
    },
    KnifeSurfacePath {
        faces: Vec<FaceId>,
        points: Vec<[f32; 3]>,
    },
    CutSurfaceLoop {
        faces: Vec<FaceId>,
        points: Vec<[f32; 3]>,
    },
    KnifePath {
        faces: Vec<FaceId>,
        points: Vec<[f32; 3]>,
    },
    KnifeVertexPath {
        faces: Vec<FaceId>,
        points: Vec<[f32; 3]>,
    },
    ConnectVertexPath {
        faces: Vec<FaceId>,
        vertices: Vec<VertexId>,
    },
    SubdivideFaces {
        faces: Vec<FaceId>,
        segments: u32,
    },
    SubdivideSurfaceFaces {
        faces: Vec<FaceId>,
        segments: u32,
    },
    InsetFacesIndividual {
        faces: Vec<FaceId>,
        distance: f32,
    },
    ExtrudeFacesIndividual {
        faces: Vec<FaceId>,
        distance: f32,
        scale: f32,
    },
    SplitSurfaceEdges {
        edges: Vec<EdgeId>,
        fractions: Vec<f32>,
    },
    SplitEdges {
        edges: Vec<EdgeId>,
        fractions: Vec<f32>,
    },
    MergeVertices {
        vertices: Vec<VertexId>,
        target: merge_vertices::Target,
    },
    CollapseEdgeTo {
        edge: EdgeId,
        target: merge_vertices::Target,
        max_displacement: f32,
    },
    RotateTriangleEdge {
        edge: EdgeId,
        max_deviation: f32,
        max_normal_angle_degrees: f32,
    },
    BevelVertices {
        vertices: Vec<VertexId>,
        width: f32,
        segments: u32,
    },
    ExtrudeEdges {
        edges: Vec<EdgeId>,
        offset: [f32; 3],
        segments: u32,
    },
    ExtrudeNormalRegion {
        faces: Vec<FaceId>,
        params: extrude_normal_region::Params,
    },
    ExtrudePerforatedRegion {
        faces: Vec<FaceId>,
        holes: Vec<perforated_region_extrude::NamedHole>,
        params: Box<curved_region_extrude::Params>,
    },
    ExtrudeCurvedRegion {
        faces: Vec<FaceId>,
        params: curved_region_extrude::Params,
    },
    ExtrudeRegionTransform {
        faces: Vec<FaceId>,
        params: region_extrude_transform::Params,
    },
    Game(game::GameOperation),
    PlaneCut {
        origin: [f32; 3],
        normal: [f32; 3],
        keep: boolean::CutSide,
        cap: bool,
        cap_material: u32,
        #[serde(default)]
        separation: f32,
    },
    FilletEdges {
        edges: Vec<EdgeId>,
        radius: f32,
        segments: u32,
    },
    FaceFeature {
        face: FaceId,
        feature: mechanical::MechanicalFeature,
        anchor: [f32; 3],
        tangent: [f32; 3],
        offset: [f32; 3],
        material: u32,
    },
    FilletNetwork {
        edges: Vec<EdgeId>,
        radius: f32,
        segments: u32,
    },
    MechanicalFeature {
        feature: mechanical::MechanicalFeature,
        origin: [f32; 3],
        axis: mechanical::Axis,
        material: u32,
    },
    InsetRegion {
        faces: Vec<FaceId>,
        distance: f32,
        #[serde(default, skip_serializing_if = "RegionAttributePolicy::is_legacy")]
        attribute_policy: RegionAttributePolicy,
    },
    ExtrudeRegion {
        faces: Vec<FaceId>,
        distance: f32,
        #[serde(default, skip_serializing_if = "RegionAttributePolicy::is_legacy")]
        attribute_policy: RegionAttributePolicy,
    },
    AppendProfile {
        profile: Profile,
    },
    ProfileOffsetMiter {
        face: FaceId,
        distance: f32,
    },
    ProfileExtrudeDraft {
        face: FaceId,
        params: ProfileExtrudeDraftParams,
    },
    ProfileExtrudeStepped {
        face: FaceId,
        params: ProfileExtrudeSteppedParams,
    },
    ProfileHollow {
        face: FaceId,
        params: ProfileHollowParams,
    },
    ProfileOffsetJoined {
        face: FaceId,
        params: ProfileOffsetJoinedParams,
    },
    ProfileOffsetBand {
        face: FaceId,
        params: ProfileOffsetBandParams,
    },
    ProfileOffset {
        face: FaceId,
        distance: f32,
    },
    HollowExtrude {
        face: FaceId,
        height: f32,
        wall: f32,
        floor: f32,
    },
    TwoRailSweep {
        params: TwoRailSweepParams,
    },
    OpenSectionSweep {
        params: OpenSectionSweepParams,
    },
    VariableOpenSweep {
        params: VariableOpenSweepParams,
    },
    ProfileTransition {
        sections: Vec<TransitionSection>,
        material: u32,
    },
    PathLoft {
        params: PathLoftParams,
        material: u32,
    },
    StitchBoundaryLoops {
        primary: Vec<EdgeId>,
        moving: Vec<EdgeId>,
        params: Box<stitch_boundary_loops::Params>,
    },
    PartingCut {
        faces: Vec<FaceId>,
        params: Box<parting_cut::Params>,
    },
    PlaneTrim {
        faces: Vec<FaceId>,
        params: Box<plane_trim::Params>,
    },
    ExtrudeSection {
        faces: Vec<FaceId>,
        params: Box<section_extrude::Params>,
    },
    CapBoundaryRegion {
        outer: Vec<EdgeId>,
        holes: Vec<cap_boundary_region::NamedHole>,
        params: Box<cap_boundary_region::Params>,
    },
    MirrorWeld {
        faces: Vec<FaceId>,
        seam: Vec<EdgeId>,
        params: Box<mirror_weld::Params>,
    },
    EdgePathSweep {
        edges: Vec<EdgeId>,
        params: Box<edge_path_sweep::Params>,
    },
    OpenPathSweep {
        profile: Profile,
        path: Vec<[f32; 3]>,
        initial_up: [f32; 3],
        twist_degrees: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_tangent: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_tangent: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        station_tangents: Option<Vec<[f32; 3]>>,
        material: u32,
    },
    ClosedCurveSweep {
        profile: Profile,
        path: Vec<[f32; 3]>,
        initial_up: [f32; 3],
        twist_degrees: f32,
        material: u32,
    },
    ClosedSweep {
        face: FaceId,
        path: Vec<[f32; 3]>,
        initial_up: [f32; 3],
        twist_degrees: f32,
    },
    ChamferNetwork {
        edges: Vec<EdgeId>,
        width: f32,
    },
    Deform {
        vertices: Vec<VertexId>,
        deformation: deform::Deformation,
    },
    Loft {
        sections: Vec<LoftSection>,
        material: u32,
    },
    BooleanSolid {
        kind: BooleanKind,
        operand: Box<PolyMesh>,
        #[serde(default)]
        operand_roles: BTreeMap<String, Vec<FaceId>>,
    },
    AttributedBooleanSolid {
        kind: BooleanKind,
        operand: Box<PolyMesh>,
        #[serde(default)]
        operand_roles: BTreeMap<String, Vec<FaceId>>,
    },
    Boolean {
        kind: BooleanKind,
        operand: Box<PolyMesh>,
    },
    Mirror {
        faces: Vec<FaceId>,
        origin: [f32; 3],
        normal: [f32; 3],
        keep_original: bool,
    },
    CopyFaceRegion {
        faces: Vec<FaceId>,
        offset: [f32; 3],
    },
    LinearArray {
        faces: Vec<FaceId>,
        offset: [f32; 3],
        count: u32,
    },
    RadialArray {
        faces: Vec<FaceId>,
        axis_origin: [f32; 3],
        axis_direction: [f32; 3],
        step_degrees: f32,
        count: u32,
    },
    Subdivide {
        faces: Vec<FaceId>,
    },
    SubdivideSemiSharp {
        faces: Vec<FaceId>,
        decay: f32,
    },
    ConnectedBevel {
        edges: Vec<EdgeId>,
        width: f32,
    },
    RoundedBevel {
        edges: Vec<EdgeId>,
        width: f32,
        segments: u32,
    },
    LocalBevel {
        edges: Vec<EdgeId>,
        width: f32,
        segments: u32,
    },
    OpeningRim {
        face: FaceId,
        hole: String,
        width: f32,
        segments: u32,
        profile: opening_rim::Profile,
    },
    ShapedOpeningRim {
        face: FaceId,
        hole: String,
        width: f32,
        segments: u32,
        profile: opening_rim::Profile,
        corners: opening_rim::Corners,
    },
    EditedOpeningRim {
        face: FaceId,
        hole: String,
        width: f32,
        segments: u32,
        profile: opening_rim::Profile,
        corners: opening_rim::Corners,
    },
    PrismaticBevel {
        edges: Vec<EdgeId>,
        width: f32,
        segments: u32,
        #[serde(default, skip_serializing_if = "BevelAttributePolicy::is_legacy")]
        attribute_policy: BevelAttributePolicy,
    },
    ClosedPathFeature {
        face: FaceId,
        params: closed_path_feature::Params,
    },
    EdgeFlange {
        face: FaceId,
        edge: EdgeId,
        params: edge_flange::Params,
    },
    FeaturePattern {
        face: FaceId,
        params: feature_pattern::Params,
    },
    RaisedProfile {
        face: FaceId,
        params: raised_profile::Params,
    },
    PocketFinish {
        face: FaceId,
        params: pocket_finish::Params,
    },
    PathFeature {
        face: FaceId,
        params: path_feature::Params,
    },
    ProfilePocket {
        face: FaceId,
        params: profile_pocket::Params,
    },
    IntegratedPanelSeat {
        face: FaceId,
        params: integrated_panel::Params,
    },
    PanelSeat {
        face: FaceId,
        params: panel_seat::Params,
    },
    FittedPanel {
        faces: Vec<FaceId>,
        target_faces: Vec<FaceId>,
        params: fitted_panel::Params,
    },
    ShellFinish {
        faces: Vec<FaceId>,
        params: shell_finish::ShellParams,
    },
    ShellHoledSheet {
        faces: Vec<FaceId>,
        params: shell_finish::ShellParams,
    },
    PathDeform {
        faces: Vec<FaceId>,
        params: path_deform::PathDeformParams,
    },
    CurveRepeat {
        faces: Vec<FaceId>,
        params: curve_repeat::CurveRepeatParams,
    },
    SurfaceAttach {
        faces: Vec<FaceId>,
        target_faces: Vec<FaceId>,
        params: surface_attach::SurfaceAttachParams,
    },
    MultiSweep {
        params: multi_sweep::Params,
    },
    SurfaceRegion {
        faces: Vec<FaceId>,
        spec: surface_region::Spec,
    },
    SurfaceCut {
        faces: Vec<FaceId>,
        path: Vec<[f32; 3]>,
        direction: [f32; 3],
        max_distance: f32,
    },
    ConformSurface {
        vertices: Vec<VertexId>,
        target: Box<PolyMesh>,
        projection: conform::Projection,
        max_distance: f32,
        offset: f32,
        miss: conform::MissPolicy,
        normal_policy: conform::NormalPolicy,
        ambiguity: conform::AmbiguityPolicy,
    },
    Conform {
        vertices: Vec<VertexId>,
        target: Box<PolyMesh>,
        projection: conform::Projection,
        max_distance: f32,
        offset: f32,
        miss: conform::MissPolicy,
    },
    LoopCut {
        edge: EdgeId,
        factor: f32,
    },
    EdgeSlide {
        edges: Vec<EdgeId>,
        rails: Vec<[VertexId; 2]>,
        factor: f32,
    },
    /// Sample actual boundary edges and replace interiors by explicit zero_two
    /// child quads. This intentionally changes the represented triangle surface.
    CurvedLoopCutReprofile {
        edge: EdgeId,
        factor: f32,
    },
    /// Deform a bounded quad neighborhood along explicit source-edge rails.
    /// Keep authored corner attributes; preserve or declare triangle diagonals.
    CurvedEdgeSlide {
        edges: Vec<EdgeId>,
        rails: Vec<[VertexId; 2]>,
        factor: f32,
    },
    DissolveEdges {
        edges: Vec<EdgeId>,
    },
    BevelProfile {
        edges: Vec<EdgeId>,
        width: f32,
        segments: u32,
        #[serde(default, skip_serializing_if = "BevelAttributePolicy::is_legacy")]
        attribute_policy: BevelAttributePolicy,
    },
    SetQuadDiagonal {
        faces: Vec<FaceId>,
        diagonal: Option<QuadDiagonal>,
    },
    SetFaceShading {
        faces: Vec<FaceId>,
        shading: FaceShading,
    },
    Primitive(Primitive),
    Bevel {
        edge: EdgeId,
        width: f32,
    },
    Sweep {
        face: FaceId,
        path: Vec<[f32; 3]>,
        initial_up: [f32; 3],
        twist_degrees: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_tangent: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        end_tangent: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        station_tangents: Option<Vec<[f32; 3]>>,
    },
    Revolve {
        face: FaceId,
        axis_origin: [f32; 3],
        axis_direction: [f32; 3],
        angle_degrees: f32,
        segments: u32,
    },
    ExtrudeProfile {
        face: FaceId,
        height: f32,
    },
    BevelEdges {
        edges: Vec<EdgeId>,
        width: f32,
    },
    SetMaterial {
        faces: Vec<FaceId>,
        material: u32,
    },
    SetEdgeAttributes {
        edges: Vec<EdgeId>,
        seam: bool,
        crease: f32,
    },
    SetCornerUvs {
        face: FaceId,
        uvs: Vec<[f32; 2]>,
    },
    /// Atomic authored f64 targets for existing ordinary-mesh vertices.
    SetVertexPositions {
        updates: Vec<VertexPositionUpdate>,
        coordinate_bound: f64,
        max_rounding_error: f64,
    },
    Transform {
        vertices: Vec<VertexId>,
        matrix: [[f32; 3]; 3],
        offset: [f32; 3],
    },
    Extrude {
        faces: Vec<FaceId>,
        offset: [f32; 3],
    },
    /// Uniform geometric offset inside a single planar convex polygon.
    Inset {
        face: FaceId,
        distance: f32,
    },
    Bridge {
        first: Vec<VertexId>,
        second: Vec<VertexId>,
        material: u32,
    },
    /// Also remove vertices no longer referenced by any face.
    DeleteFaces {
        faces: Vec<FaceId>,
    },
    EdgeFlip {
        edge: EdgeId,
    },
    FaceSplit {
        face: FaceId,
        a: VertexId,
        b: VertexId,
    },
    /// Midpoint collapse, accepted only if complete result validation succeeds.
    EdgeCollapse {
        edge: EdgeId,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VertexPositionUpdate {
    pub vertex: VertexId,
    pub position: [f64; 3],
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PositionTerm {
    pub source: VertexId,
    pub weight: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PositionRecipe {
    pub vertex: VertexId,
    pub terms: Vec<PositionTerm>,
    pub matrix: [[f32; 3]; 3],
    pub offset: [f32; 3],
}
impl PositionRecipe {
    pub fn is_literal(&self) -> bool {
        self.terms.is_empty()
            && self.matrix == IDENTITY
            && self.offset.iter().all(|x| x.is_finite())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub enum CornerRecipe {
    Source {
        face: FaceId,
        corner: u32,
        vertex: VertexId,
    },
    Explicit {
        vertex: VertexId,
        uv: [f32; 2],
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub enum FaceConstruction {
    Corners,
    CapFromFace {
        source_face: FaceId,
        vertices: Vec<VertexId>,
    },
    SideFromEdge {
        source_face: FaceId,
        source_corner: u32,
        top_a: VertexId,
        top_b: VertexId,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FaceRecipe {
    pub face: FaceId,
    pub material: u32,
    pub corners: Vec<CornerRecipe>,
    pub construction: FaceConstruction,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationPlan {
    pub source: PolyMesh,
    pub topology: PolyMesh,
    /// A literal plan publishes each finite recipe offset with its original f32 bits.
    /// Ordinary affine plans retain the original multiply/add evaluation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub literal_positions: bool,
    pub positions: Vec<PositionRecipe>,
    pub faces: Vec<FaceRecipe>,
    pub output_roles: BTreeMap<String, Vec<FaceId>>,
    pub vertex_roles: BTreeMap<String, Vec<VertexId>>,
    pub edge_roles: BTreeMap<String, Vec<EdgeId>>,
    pub provenance: BTreeMap<FaceId, Vec<FaceId>>,
}
const IDENTITY: [[f32; 3]; 3] = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
fn key(mut e: [VertexId; 2]) -> [VertexId; 2] {
    e.sort();
    e
}
fn alloc(m: &mut PolyMesh) -> Result<u64, ModelError> {
    let id = m.next_id;
    m.next_id = m
        .next_id
        .checked_add(1)
        .ok_or_else(|| invalid("ID space exhausted"))?;
    Ok(id)
}
fn add_vertex(m: &mut PolyMesh, p: [f32; 3]) -> Result<VertexId, ModelError> {
    let v = VertexId(alloc(m)?);
    m.vertices.insert(v, p);
    Ok(v)
}
fn add_face(
    m: &mut PolyMesh,
    vertices: Vec<VertexId>,
    corner_uvs: Vec<[f32; 2]>,
    material: u32,
) -> Result<FaceId, ModelError> {
    let f = FaceId(alloc(m)?);
    m.faces.insert(
        f,
        PolyFace {
            quad_diagonal: None,
            shading: Default::default(),
            vertices,
            corner_uvs,
            material,
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    Ok(f)
}
fn rebuild_edges(m: &mut PolyMesh) -> Result<(), ModelError> {
    let old = m
        .edges
        .iter()
        .map(|(&i, e)| (key(e.vertices), (i, e.clone())))
        .collect::<BTreeMap<_, _>>();
    let mut wanted = BTreeSet::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs()? {
            wanted.insert(key([f.vertices[a], f.vertices[b]]));
        }
    }
    m.edges.clear();
    for vertices in wanted {
        if let Some((id, e)) = old.get(&vertices) {
            m.edges.insert(*id, e.clone());
        } else {
            let id = EdgeId(alloc(m)?);
            m.edges.insert(
                id,
                PolyEdge {
                    vertices,
                    seam: false,
                    crease: 0.,
                },
            );
        }
    }
    Ok(())
}
fn prune(m: &mut PolyMesh) {
    let used = m
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    m.vertices.retain(|v, _| used.contains(v));
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|k| f64::from(a[k]) - f64::from(b[k]))
}
fn face_projection(m: &PolyMesh, f: &PolyFace) -> Result<(Vec<[f32; 2]>, f64), ModelError> {
    let ranges = f.ring_ranges()?;
    let outer_end = ranges[0].end;
    let p = f
        .vertices
        .iter()
        .map(|v| {
            m.vertices
                .get(v)
                .copied()
                .ok_or_else(|| invalid("missing face vertex"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let origin = p[0];
    let mut normal = [0.; 3];
    for i in 1..outer_end - 1 {
        let n = cross(sub(p[i], origin), sub(p[i + 1], origin));
        for k in 0..3 {
            normal[k] += n[k];
        }
    }
    let length = dot(normal, normal).sqrt();
    if length == 0. || !length.is_finite() {
        return Err(invalid("degenerate polygon"));
    }
    normal = normal.map(|x| x / length);
    let extent = p
        .iter()
        .map(|&p| dot(sub(p, origin), sub(p, origin)).sqrt())
        .fold(0., f64::max);
    if p.iter()
        .any(|&p| dot(sub(p, origin), normal).abs() > extent.max(1e-20) * 1e-5)
    {
        return Err(unsupported("nonplanar polygon"));
    }
    let drop = (0..3)
        .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
        .unwrap();
    let axes = match drop {
        0 => [1, 2],
        1 => [2, 0],
        _ => [0, 1],
    };
    let projected = p
        .iter()
        .map(|p| [p[axes[0]], p[axes[1]]])
        .collect::<Vec<_>>();
    let area = (0..outer_end)
        .map(|i| {
            let a = projected[i];
            let b = projected[(i + 1) % outer_end];
            let origin = projected[0];
            (f64::from(a[0]) - f64::from(origin[0])) * (f64::from(b[1]) - f64::from(origin[1]))
                - (f64::from(a[1]) - f64::from(origin[1]))
                    * (f64::from(b[0]) - f64::from(origin[0]))
        })
        .sum::<f64>();
    if area == 0. {
        return Err(invalid("zero polygon area"));
    }
    Ok((projected, area.signum()))
}
fn orient(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> i8 {
    mesh_core::orient2d_filtered(a, b, c).unwrap_or(0)
}
fn on_segment(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> bool {
    orient(a, b, p) == 0 && (0..2).all(|k| p[k] >= a[k].min(b[k]) && p[k] <= a[k].max(b[k]))
}
fn intersect(a: [f32; 2], b: [f32; 2], c: [f32; 2], d: [f32; 2]) -> bool {
    let (x, y, z, w) = (
        orient(a, b, c),
        orient(a, b, d),
        orient(c, d, a),
        orient(c, d, b),
    );
    (x * y < 0 && z * w < 0)
        || on_segment(a, b, c)
        || on_segment(a, b, d)
        || on_segment(c, d, a)
        || on_segment(c, d, b)
}
/// Recognize the complete oriented incidence of one triangle or a split quad.
/// The general boundary audit handles every other triangle list.
fn simple_face_boundary(corners: usize, triangles: &[[usize; 3]]) -> bool {
    fn same_winding(triangle: [usize; 3], [a, b, c]: [usize; 3]) -> bool {
        triangle == [a, b, c] || triangle == [b, c, a] || triangle == [c, a, b]
    }
    match (corners, triangles) {
        (3, &[triangle]) => same_winding(triangle, [0, 1, 2]),
        (4, &[first, second]) => (0..4).any(|a| {
            let b = (a + 1) % 4;
            let c = (a + 2) % 4;
            let d = (a + 3) % 4;
            same_winding(first, [a, b, c]) && same_winding(second, [a, c, d])
        }),
        _ => false,
    }
}
pub fn face_triangles(m: &PolyMesh, f: &PolyFace) -> Result<Vec<[usize; 3]>, ModelError> {
    if let Some(diagonal) = f.quad_diagonal {
        return quad::triangles(m, f, diagonal);
    }
    let (projected, sign) = face_projection(m, f)?;
    let triangles = profile::triangulate_boundaries(&projected, &f.ring_ranges()?, sign)?;
    if triangles.len() != f.vertices.len() + 2 * f.hole_starts.len() - 2 {
        return Err(invalid(
            "triangulation triangle count does not match polygon holes",
        ));
    }
    if f.hole_starts.is_empty() && simple_face_boundary(f.vertices.len(), &triangles) {
        return Ok(triangles);
    }
    let mut incidence: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
    for t in &triangles {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            incidence
                .entry((a.min(b), a.max(b)))
                .or_default()
                .push((a, b));
        }
    }
    let mut boundary = BTreeSet::new();
    for edges in incidence.values() {
        match edges.as_slice() {
            [edge] => {
                boundary.insert(*edge);
            }
            [a, b] if a.0 == b.1 && a.1 == b.0 => {}
            _ => {
                return Err(invalid(
                    "triangulation incidence is not an oriented surface",
                ));
            }
        }
    }
    if boundary != f.boundary_corner_pairs()?.into_iter().collect() {
        return Err(invalid(
            "triangulation does not preserve every polygon boundary",
        ));
    }
    Ok(triangles)
}

#[derive(Clone, Debug)]
pub struct Triangulation {
    pub mesh: mesh_core::Mesh,
    pub triangle_faces: Vec<FaceId>,
    pub vertex_ids: Vec<VertexId>,
}
pub fn triangulate(m: &PolyMesh) -> Result<Triangulation, ModelError> {
    let vertex_ids = m.vertices.keys().copied().collect::<Vec<_>>();
    let indices = vertex_ids
        .iter()
        .enumerate()
        .map(|(i, &v)| (v, i as u32))
        .collect::<BTreeMap<_, _>>();
    let mut result = Triangulation {
        mesh: mesh_core::Mesh {
            positions: m.vertices.values().copied().collect(),
            triangles: vec![],
            corner_uvs: vec![],
        },
        triangle_faces: vec![],
        vertex_ids,
    };
    for (&id, f) in &m.faces {
        if f.corner_uvs.len() != f.vertices.len() {
            return Err(invalid("corner attribute count"));
        }
        for t in face_triangles(m, f)? {
            result
                .mesh
                .triangles
                .push(t.map(|k| indices[&f.vertices[k]]));
            result.mesh.corner_uvs.push(t.map(|k| f.corner_uvs[k]));
            result.triangle_faces.push(id);
        }
    }
    Ok(result)
}
pub fn validate_topology(m: &PolyMesh) -> Result<(), ModelError> {
    validated_topology_triangulation(m).map(|_| ())
}
/// Keep the triangulation already checked by the complete topology validator.
/// The public validator retains its result type and the same rejection order.
pub(crate) fn validated_topology_triangulation(m: &PolyMesh) -> Result<Triangulation, ModelError> {
    m.game_attributes.validate(m)?;
    if m.next_id == 0 {
        return Err(invalid("persistent ID high-water mark must be nonzero"));
    }
    if m.vertices.len() > 100_000 || m.faces.len() > 100_000 {
        return Err(unsupported("100000 entity budget"));
    }
    if m.vertices.values().flatten().any(|x| !x.is_finite()) {
        return Err(invalid("nonfinite position"));
    }
    if !topology_ids::valid(m) {
        return Err(invalid("persistent ID uniqueness/high-water violation"));
    }
    // Only membership matters for these edge tables. Diagnostics are produced
    // while visiting the original ordered faces and edges.
    let mut wanted = std::collections::HashSet::new();
    for f in m.faces.values() {
        let corners = &f.vertices;
        let repeated = if corners.len() <= 4 {
            corners
                .iter()
                .enumerate()
                .any(|(i, v)| corners[..i].contains(v))
        } else {
            corners.iter().collect::<BTreeSet<_>>().len() != corners.len()
        };
        if repeated {
            return Err(invalid("repeated polygon vertex"));
        }
        if f.corner_uvs.iter().flatten().any(|v| !v.is_finite()) {
            return Err(invalid("nonfinite UV"));
        }
        for (a, b) in f.boundary_corner_pairs()? {
            wanted.insert(key([f.vertices[a], f.vertices[b]]));
        }
    }
    let mut found = std::collections::HashSet::new();
    for e in m.edges.values() {
        if e.vertices[0] == e.vertices[1]
            || !e.crease.is_finite()
            || !(0.0..=1.0).contains(&e.crease)
            || !found.insert(key(e.vertices))
        {
            return Err(invalid("invalid edge metadata"));
        }
    }
    if wanted != found {
        return Err(invalid("edge table does not match polygon boundaries"));
    }
    let t = triangulate(m)?;
    mesh_core::validate_mesh(&t.mesh).map_err(|e| invalid(e.to_string()))?;
    Ok(t)
}
pub fn validate(m: &PolyMesh) -> Result<(), ModelError> {
    m.game_attributes.validate(m)?;
    // SpatialIndex checks its derived-triangle budget before structural
    // validation/triangulation, and then checks every geometric contact.
    spatial::reject_intersections(m)
}

fn primitive_mesh(m: &mut PolyMesh, p: &Primitive) -> Result<(), ModelError> {
    if !m.vertices.is_empty() || !m.faces.is_empty() {
        return Err(unsupported("primitive creation requires an empty mesh"));
    }
    let uv4 = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    match *p {
        Primitive::Sphere { .. }
        | Primitive::Cone { .. }
        | Primitive::Frustum { .. }
        | Primitive::Torus { .. }
        | Primitive::Capsule { .. } => constructors::build(m, p)?,
        Primitive::Profile { ref profile } => profile::append(m, profile)?,
        Primitive::Plane { size } => {
            if size.iter().any(|x| !x.is_finite() || *x <= 0.) {
                return Err(invalid("positive finite primitive dimensions required"));
            }
            let mut vs = vec![];
            for p in [
                [-size[0] / 2., -size[1] / 2., 0.],
                [size[0] / 2., -size[1] / 2., 0.],
                [size[0] / 2., size[1] / 2., 0.],
                [-size[0] / 2., size[1] / 2., 0.],
            ] {
                vs.push(add_vertex(m, p)?);
            }
            add_face(m, vs, uv4, 0)?;
        }
        Primitive::Box { size } => {
            if size.iter().any(|x| !x.is_finite() || *x <= 0.) {
                return Err(invalid("positive finite primitive dimensions required"));
            }
            let mut vs = vec![];
            for z in [-1., 1.] {
                for [x, y] in [[-1., -1.], [1., -1.], [1., 1.], [-1., 1.]] {
                    vs.push(add_vertex(
                        m,
                        [x * size[0] / 2., y * size[1] / 2., z * size[2] / 2.],
                    )?);
                }
            }
            for ring in [
                [0, 3, 2, 1],
                [4, 5, 6, 7],
                [0, 1, 5, 4],
                [1, 2, 6, 5],
                [2, 3, 7, 6],
                [3, 0, 4, 7],
            ] {
                add_face(m, ring.map(|i| vs[i]).to_vec(), uv4.clone(), 0)?;
            }
        }
        Primitive::Cylinder {
            radius,
            height,
            segments,
        } => {
            if !radius.is_finite()
                || radius <= 0.
                || !height.is_finite()
                || height <= 0.
                || !(3..=64).contains(&segments)
            {
                return Err(unsupported(
                    "cylinder requires positive finite dimensions and 3..64 segments",
                ));
            }
            let n = segments as usize;
            let mut vs = vec![];
            for z in [-height / 2., height / 2.] {
                for i in 0..n {
                    let a = i as f32 * std::f32::consts::TAU / n as f32;
                    vs.push(add_vertex(m, [radius * a.cos(), radius * a.sin(), z])?);
                }
            }
            let capuv = |i: usize| {
                let p = m.vertices[&vs[i]];
                [p[0] / (2. * radius) + 0.5, p[1] / (2. * radius) + 0.5]
            };
            let bottom = (0..n).rev().collect::<Vec<_>>();
            let top = (n..2 * n).collect::<Vec<_>>();
            let buv = bottom.iter().map(|&i| capuv(i)).collect();
            let tuv = top.iter().map(|&i| capuv(i)).collect();
            add_face(m, bottom.iter().map(|&i| vs[i]).collect(), buv, 0)?;
            add_face(m, top.iter().map(|&i| vs[i]).collect(), tuv, 0)?;
            for i in 0..n {
                let j = (i + 1) % n;
                add_face(m, vec![vs[i], vs[j], vs[j + n], vs[i + n]], uv4.clone(), 0)?;
            }
        }
    }
    Ok(())
}
fn copy_recipe(v: VertexId) -> PositionRecipe {
    PositionRecipe {
        vertex: v,
        terms: vec![PositionTerm {
            source: v,
            weight: 1.,
        }],
        matrix: IDENTITY,
        offset: [0.; 3],
    }
}
fn select_faces(m: &PolyMesh, ids: &[FaceId]) -> Result<BTreeSet<FaceId>, ModelError> {
    let set = ids.iter().copied().collect::<BTreeSet<_>>();
    if set.is_empty() || set.len() != ids.len() || set.iter().any(|f| !m.faces.contains_key(f)) {
        return Err(invalid("empty, duplicate, or missing selected faces"));
    }
    Ok(set)
}
fn disk_boundary(
    m: &PolyMesh,
    selected: &BTreeSet<FaceId>,
) -> Result<Vec<(FaceId, usize)>, ModelError> {
    let mut edges: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let mut vs = BTreeSet::new();
    for &id in selected {
        let f = &m.faces[&id];
        vs.extend(f.vertices.iter().copied());
        for k in 0..f.vertices.len() {
            edges
                .entry(key([f.vertices[k], f.vertices[(k + 1) % f.vertices.len()]]))
                .or_default()
                .push((id, k));
        }
    }
    if vs.len() as isize - edges.len() as isize + selected.len() as isize != 1 {
        return Err(unsupported("extrude selection must be a connected disk"));
    }
    let mut reached = BTreeSet::from([*selected.first().unwrap()]);
    loop {
        let before = reached.len();
        for fs in edges.values() {
            if fs.iter().any(|(f, _)| reached.contains(f)) {
                reached.extend(fs.iter().map(|(f, _)| *f));
            }
        }
        if reached.len() == before {
            break;
        }
    }
    if reached.len() != selected.len() {
        return Err(unsupported("extrude selection disconnected"));
    }
    let boundary = edges
        .values()
        .filter(|fs| fs.len() == 1)
        .map(|fs| fs[0])
        .collect::<Vec<_>>();
    if boundary.len() < 3 {
        return Err(unsupported("closed extrusion selection"));
    }
    let mut next = BTreeMap::new();
    for &(id, k) in &boundary {
        let f = &m.faces[&id];
        if next
            .insert(f.vertices[k], f.vertices[(k + 1) % f.vertices.len()])
            .is_some()
        {
            return Err(unsupported("branching region boundary"));
        }
    }
    let start = *next.first_key_value().unwrap().0;
    let mut current = start;
    let mut seen = BTreeSet::new();
    while seen.insert(current) {
        current = *next
            .get(&current)
            .ok_or_else(|| unsupported("open region boundary"))?;
    }
    if current != start || seen.len() != boundary.len() {
        return Err(unsupported("multiple region boundaries"));
    }
    Ok(boundary)
}
/// Plan logical topology and GPU recipes; validates source and candidate geometry
/// independently on CPU as a precondition check. Production publication still
/// requires GPU recipe evaluation and validation of its actual returned mesh.
pub fn plan(source: &PolyMesh, operation: &Operation) -> Result<OperationPlan, ModelError> {
    plan_with_reference_output(source, operation, None)
}

/// The standard planner already evaluates its recipes for validation. A nested
/// builder that needs this exact mesh can take ownership of that evaluation.
fn plan_with_reference_output(
    source: &PolyMesh,
    operation: &Operation,
    reference_output: Option<&mut Option<PolyMesh>>,
) -> Result<OperationPlan, ModelError> {
    if let Operation::IndexedSurface { params } = operation {
        return indexed_surface::build(source, params);
    }
    if let Operation::SampledSurface { params } = operation {
        return sampled_surface::build(source, params);
    }
    // These builders enforce their resource bounds before full source validation.
    match operation {
        Operation::CopyFaceRegion { faces, offset } => {
            return copy_face_region::build(source, faces, *offset);
        }
        Operation::ShellHoledSheet { faces, params } => {
            let out = shell_finish::finish_holed_sheet(source, faces, params)?;
            let mut plan = detail_plan::finish(source, out.mesh, out.roles, out.provenance)?;
            plan.literal_positions = true;
            return Ok(plan);
        }
        Operation::StitchBoundaryLoops {
            primary,
            moving,
            params,
        } => {
            return stitch_boundary_loops::build(source, primary, moving, params);
        }
        Operation::PartingCut { faces, params } => {
            return parting_cut::build(source, faces, params);
        }
        Operation::PlaneTrim { faces, params } => {
            return plane_trim::build(source, faces, params);
        }
        Operation::ExtrudeSection { faces, params } => {
            return section_extrude::build(source, faces, params);
        }
        Operation::CapBoundaryRegion {
            outer,
            holes,
            params,
        } => {
            return cap_boundary_region::build(source, outer, holes, params);
        }
        Operation::MirrorWeld {
            faces,
            seam,
            params,
        } => {
            return mirror_weld::build(source, faces, seam, params);
        }
        Operation::EdgePathSweep { edges, params } => {
            return edge_path_sweep::build(source, edges, params);
        }
        Operation::TwoRailSweep { params } => return rail_surface::two_rail(source, params),
        Operation::OpenSectionSweep { params } => return rail_surface::open(source, params),
        Operation::VariableOpenSweep { params } => {
            return variable_open_sweep::plan(source, params);
        }
        Operation::AttachedChainLoft {
            first,
            second,
            params,
        } => {
            return attached_chain_loft::build(source, first, second, params);
        }
        Operation::QuadPatchReplace { faces, params } => {
            return quad_patch_replace::build(source, faces, params);
        }
        Operation::InsetSurfaceRegion { faces, params } => {
            return inset_surface_region::build(source, faces, params);
        }
        Operation::InsetPerforatedSurfaceRegion {
            faces,
            holes,
            params,
        } => {
            return perforated_surface_inset::build(source, faces, holes, params);
        }
        Operation::BevelQuadChain { edges, params } => {
            return quad_chain_bevel::build(source, edges, params);
        }
        Operation::BevelQuadChainControlled { edges, params } => {
            return controlled_quad_bevel::build(source, edges, params);
        }
        Operation::QuadProfileNetworkBlended {
            faces,
            edges,
            params,
        } => return quad_profile_network::build_blended(source, faces, edges, params),
        Operation::TerrainCorridor { faces, params } => {
            return terrain_corridor::plan(source, faces, params);
        }
        Operation::TerrainEarthwork { faces, params } => {
            return terrain_earthwork::plan(source, faces, params);
        }
        Operation::RetainingWall { faces, params } => {
            return retaining_wall::plan(source, faces, params);
        }
        Operation::Stairs { params } => return stairs::plan(source, params),
        Operation::BranchGraph { params } => return branch_graph::plan(source, params),
        Operation::ShapedLeaf { params } => return shaped_leaf::plan(source, params),
        Operation::PlantRosette { params } => return plant_rosette::plan(source, params),
        Operation::BranchNetwork { params } => return branch_network::plan(source, params),
        Operation::LeafBlade { params } => return leaf_blade::plan(source, params),
        Operation::Frond { params } => return frond::plan(source, params),
        Operation::RootFlare { params } => return root_flare::plan(source, params),
        Operation::WallPath { params } => return wall_path::plan(source, params),
        Operation::BuildingRoof { params } => return building_roof::plan(source, params),
        Operation::StairFlights { params } => return stair_flights::plan(source, params),
        Operation::TerrainGrade { faces, params } => {
            return terrain_grade::plan(source, faces, params);
        }
        Operation::TerrainFootprint { faces, params } => {
            return terrain_footprint::plan(source, faces, params);
        }
        Operation::TerrainNetwork { faces, params } => {
            return terrain_network::plan(source, faces, params);
        }
        Operation::TerrainStrip { faces, params } => {
            return terrain_strip::plan(source, faces, params);
        }
        Operation::SurfaceProfilePathsFinished { faces, params } => {
            return authored_surface_profiles::build_finished(source, faces, params);
        }
        Operation::SurfaceProfilePaths { faces, params } => {
            return authored_surface_profiles::build(source, faces, params);
        }
        Operation::SurfaceProfileNetwork {
            faces,
            edges,
            params,
        } => return surface_profile_network::build(source, faces, edges, params),
        Operation::QuadProfileNetworkExtended {
            faces,
            edges,
            params,
        } => return quad_profile_network::build_extended(source, faces, edges, params),
        Operation::QuadProfileNetworkCurved {
            faces,
            edges,
            params,
        } => return quad_profile_network::build_curved(source, faces, edges, params),
        Operation::QuadProfileNetworkRefined {
            faces,
            edges,
            params,
        } => return quad_profile_network::build_refined(source, faces, edges, params),
        Operation::QuadProfileNetwork {
            faces,
            edges,
            params,
        } => {
            return quad_profile_network::build(source, faces, edges, params);
        }
        Operation::QuadProfileGraph {
            faces,
            edges,
            params,
        } => {
            return quad_profile_graph::build(source, faces, edges, params);
        }
        Operation::QuadDetailGraph { edges, params } => {
            return quad_detail_graph::build(source, edges, params);
        }
        Operation::BevelQuadRoute { edges, params } => {
            return quad_bevel_route::build(source, edges, params);
        }
        Operation::BevelQuadChainsConnected { edges, params } => {
            return connected_quad_bevel::build(source, edges, params);
        }
        Operation::InsertQuadChainStations { edges, params } => {
            return quad_chain_stations::build(source, edges, params);
        }
        Operation::BevelQuadChainTerminated { edges, params } => {
            return terminated_quad_bevel::build(source, edges, params);
        }
        Operation::BevelQuadCorner { edges, params } => {
            return quad_corner_bevel::build(source, edges, params);
        }
        Operation::InsetCurvedRegion { faces, params } => {
            return inset_curved_region::build(source, faces, params);
        }
        Operation::QuadRegionInset { faces, params } => {
            return quad_region_inset::build(source, faces, params);
        }
        Operation::QuadInsetBand { faces, params } => {
            return quad_inset_band::build(source, faces, params);
        }
        Operation::SolvedPartialQuadStripRemove { faces, params } => {
            return solved_partial_quad_strip_remove::build(source, faces, params);
        }
        Operation::SolvedQuadStripInsert { faces, params } => {
            return solved_quad_strip_insert::build(source, faces, params);
        }
        Operation::ProfileQuadRow { edges, params } => {
            return profile_quad_row::build(source, edges, params);
        }
        Operation::SolvedPartialQuadStripInsert { faces, params } => {
            return solved_partial_quad_strip_insert::build(source, faces, params);
        }
        Operation::PartialQuadStripInsert { faces, params } => {
            return partial_quad_strip_insert::build(source, faces, params);
        }
        Operation::PartialQuadStripRemove { faces, params } => {
            return partial_quad_strip_remove::build(source, faces, params);
        }
        Operation::QuadStripRemove { edges, params } => {
            return quad_strip_remove::build(source, edges, params);
        }
        Operation::SurfaceOffsetBand { faces, params } => {
            return surface_offset_band::build(source, faces, params);
        }
        Operation::IrregularQuadFill { edges, params } => {
            return irregular_quad_fill::build(source, edges, params);
        }
        Operation::ProfileJunctionPatch { faces, params } => {
            return profile_junction_patch::build(source, faces, params);
        }
        Operation::DimensionalProfileJunction { faces, params } => {
            return dimensional_profile_junction::build(source, faces, params);
        }
        Operation::BoundaryBlendingRows {
            faces,
            pins,
            params,
        } => {
            return boundary_blending_rows::build(source, faces, pins, params);
        }
        Operation::BoundaryRowControl {
            faces,
            pins,
            params,
        } => {
            return boundary_row_control::build(source, faces, pins, params);
        }
        Operation::TangentJunctionPatch { faces, params } => {
            return tangent_junction_patch::build(source, faces, params);
        }
        Operation::GeneratedPolePatch { faces, params } => {
            return generated_pole_patch::build(source, faces, params);
        }
        Operation::ControlledShoulderTransition {
            first,
            second,
            replace_faces,
            params,
        } => {
            return controlled_shoulder_transition::build(
                source,
                first,
                second,
                replace_faces,
                params,
            );
        }
        Operation::GuidedIrregularQuadFill { edges, params } => {
            return guided_irregular_quad_fill::build(source, edges, params);
        }
        Operation::RemeshDensity {
            faces,
            pins,
            params,
            reference,
        } => return character_remesh::build_density(source, faces, pins, reference, params),
        Operation::VolumeArap {
            vertices,
            pins,
            handles,
            params,
        } => return arap_deform::build_volume(source, vertices, pins, handles, params),
        Operation::SurfaceTrace { faces, params } => {
            return surface_trace::build(source, faces, params);
        }
        Operation::CurveSculpt {
            faces,
            pins,
            masks,
            params,
        } => return curve_sculpt::build(source, faces, pins, masks, params),
        Operation::ArapDeform {
            vertices,
            pins,
            handles,
            params,
        } => return arap_deform::build(source, vertices, pins, handles, params),
        Operation::SubdivisionDirectionalHandles {
            faces,
            pins,
            params,
        } => return subdivision_directional::build(source, faces, pins, params),
        Operation::SubdivisionJointFit {
            faces,
            pins,
            params,
        } => return subdivision_constraint::build_joint_fit(source, faces, pins, params),
        Operation::SubdivisionConstrainedFair {
            faces,
            pins,
            params,
        } => return subdivision_constraint::build_constrained_fair(source, faces, pins, params),
        Operation::SubdivisionSurfaceFit { .. } => {
            return Err(unsupported(
                "subdivision_surface_fit requires precise_polygon_mesh_v1",
            ));
        }
        Operation::SubdivisionCurveBrush {
            faces,
            pins,
            params,
        } => return subdivision_curve_brush::build(source, faces, pins, params),
        Operation::SubdivisionContourSpacing {
            faces,
            pins,
            params,
        } => return subdivision_contour_spacing::build(source, faces, pins, params),
        Operation::SubdivisionFrameFit {
            faces,
            pins,
            params,
        } => return subdivision_form::build_frame_fit(source, faces, pins, params),
        Operation::SubdivisionViewContourFit {
            faces,
            pins,
            params,
        } => return subdivision_form::build_view_contour_fit(source, faces, pins, params),
        Operation::SubdivisionSurfaceHandles {
            faces,
            pins,
            handles,
            params,
        } => return subdivision_surface::build_handles(source, faces, pins, handles, params),
        Operation::SubdivisionContourFit {
            faces,
            pins,
            params,
        } => return subdivision_fit::build_contour(source, faces, pins, params),
        Operation::SubdivisionPatchFit {
            faces,
            pins,
            params,
        } => return subdivision_fit::build_patch(source, faces, pins, params),
        Operation::SubdivisionPatchFair {
            faces,
            pins,
            params,
        } => {
            return subdivision_patch_fair::build(source, faces, pins, params);
        }
        Operation::SubdivisionCreaseFair {
            faces,
            pins,
            params,
        } => {
            return subdivision_crease_fair::build(source, faces, pins, params);
        }
        Operation::SolvedQuadJunction { faces, params } => {
            return solved_quad_junction::build(source, faces, params);
        }
        Operation::QuadJunction { faces, params } => {
            return quad_junction::build(source, faces, params);
        }
        Operation::RetopoStrip {
            edges,
            params,
            reference,
        } => return character_retopology::extrude_strip(source, edges, params, reference),
        Operation::RetopoBridge {
            first,
            second,
            params,
            reference,
        } => return character_retopology::bridge_loops(source, first, second, params, reference),
        Operation::RetopoPatch {
            edges,
            params,
            reference,
        } => return character_retopology::fill_patch(source, edges, params, reference),
        Operation::RemeshTriangles {
            faces,
            pins,
            params,
            reference,
        } => return character_remesh::build(source, faces, pins, reference, params),
        Operation::CharacterShape {
            vertices,
            seeds,
            pins,
            masks,
            params,
        } => return character_shape::build(source, vertices, seeds, pins, masks, params),
        Operation::QuadPoleRoute { edge, params } => {
            return quad_pole_route::build(source, *edge, params);
        }
        Operation::QuadPoleRelocate {
            edge,
            rotation,
            max_distance,
        } => {
            return character_topology::relocate_quad_poles(
                source,
                *edge,
                *rotation,
                *max_distance,
            );
        }
        Operation::QuadRotateEdge { edge, rotation } => {
            return character_topology::rotate_quad_edge(source, *edge, *rotation);
        }
        Operation::RetopoDrawQuad {
            points,
            reference,
            material,
        } => return character_topology::draw_quad(source, *points, reference, *material),
        Operation::RetopoExtrudeQuad {
            edge,
            points,
            reference,
        } => return character_topology::extrude_boundary_quad(source, *edge, *points, reference),
        Operation::RetopoRelax {
            vertices,
            reference,
            factor,
            iterations,
        } => {
            return character_topology::relax_on_surface(
                source,
                vertices,
                reference,
                *factor,
                *iterations,
            );
        }
        Operation::TaperedProfileBevel {
            edges,
            reference_face,
            params,
        } => return variable_profile_bevel::build_tapered(source, edges, *reference_face, params),
        Operation::QuadTransitionBridge {
            first,
            second,
            first_anchor,
            second_anchor,
            anchor_tolerance,
        } => {
            return quad_transition_bridge::build(
                source,
                first,
                second,
                *first_anchor,
                *second_anchor,
                *anchor_tolerance,
            );
        }
        Operation::AdaptiveQuadBridge {
            first,
            second,
            params,
        } => {
            return adaptive_quad_bridge::build(source, first, second, params);
        }
        Operation::QuadResampleBoundary {
            edges,
            seed,
            pins,
            count,
        } => return quad_resample_boundary::build(source, edges, *seed, pins, *count),
        Operation::OffsetSurfaceEdgeLoop {
            edges,
            side_faces,
            distance,
            miter_limit,
        } => {
            return surface_support_loop::build(source, edges, side_faces, *distance, *miter_limit);
        }
        Operation::VariableProfileBevel {
            edges,
            reference_face,
            params,
        } => return variable_profile_bevel::build(source, edges, *reference_face, params),
        Operation::DirectionalQuadShell { faces, params } => {
            return directional_quad_shell::plan(source, faces, params);
        }
        Operation::QuadShell { faces, params } => return quad_shell::plan(source, faces, params),
        Operation::SurfaceMatchedBridge {
            first,
            second,
            params,
        } => return surface_matched_bridge::build(source, first, second, params),
        Operation::SurfaceMatchedFill { edges, params } => {
            return surface_matched_fill::build(source, edges, params);
        }
        Operation::BranchSurface {
            first,
            second,
            third,
            params,
        } => return branch_surface::build(source, first, second, third, params),
        Operation::AttachedLoft {
            first,
            second,
            params,
        } => return attached_loft::build(source, first, second, params),
        Operation::NonplanarQuadFill { edges, params } => {
            return nonplanar_quad_fill::build(source, edges, params);
        }
        Operation::VariableShell { faces, params } => {
            return variable_shell::plan(source, faces, params);
        }
        Operation::AngledProfileBevel {
            edges,
            reference_face,
            width,
            profile,
        } => return angled_profile_bevel::build(source, edges, *reference_face, *width, profile),
        Operation::CustomProfileBevel {
            edges,
            reference_face,
            width,
            profile,
        } => return custom_profile_bevel::build(source, edges, *reference_face, *width, profile),
        Operation::GuidedQuadFill {
            edges,
            corners,
            anchor_tolerance,
            bulge,
            tangents,
            material,
        } => {
            return guided_quad_fill::build(
                source,
                edges,
                &guided_quad_fill::Parameters {
                    corners: *corners,
                    anchor_tolerance: *anchor_tolerance,
                    bulge: *bulge,
                    tangents: *tangents,
                    material: *material,
                },
            );
        }
        Operation::ExtrudeAlongCurve { edges, params } => {
            return attached_curve_extrude::build(source, edges, params);
        }
        Operation::OffsetEdgeChain {
            edges,
            distance,
            miter_limit,
            endpoints,
        } => return open_edge_offset::build(source, edges, *distance, *miter_limit, endpoints),
        Operation::OffsetInternalEdgeLoop {
            edges,
            side_faces,
            distance,
            miter_limit,
        } => {
            return internal_edge_offset::build(source, edges, side_faces, *distance, *miter_limit);
        }
        Operation::ResampleBoundary {
            edges,
            seed,
            pins,
            count,
        } => return boundary_resample::build(source, edges, *seed, pins, *count),
        Operation::CurvedBridge {
            first,
            second,
            first_anchor,
            second_anchor,
            anchor_tolerance,
            controls,
            segments,
            bulge_scale,
            twist_radians,
        } => {
            return curved_bridge::build(
                source,
                first,
                second,
                *first_anchor,
                *second_anchor,
                *anchor_tolerance,
                *controls,
                *segments,
                *bulge_scale,
                *twist_radians,
            );
        }
        Operation::SurfaceWireframe {
            faces,
            width,
            thickness,
        } => return surface_wireframe::build(source, faces, *width, *thickness),
        Operation::OffsetEdgeLoop {
            edges,
            distance,
            miter_limit,
        } => return edge_offset::build(source, edges, *distance, *miter_limit),
        Operation::Wireframe {
            faces,
            width,
            thickness,
        } => return wireframe::build(source, faces, *width, *thickness),
        Operation::RoundedBevelVertices {
            vertices,
            width,
            segments,
        } => return rounded_vertex_bevel::build(source, vertices, *width, *segments),
        Operation::Spherize {
            vertices,
            center,
            radii,
            strength,
        } => return spherize::build(source, vertices, *center, *radii, *strength),
        Operation::ShrinkFatten {
            vertices,
            distance,
            normal_mode,
        } => return shrink_fatten::build(source, vertices, *distance, *normal_mode),
        Operation::CircularizeLoop {
            edges,
            center,
            normal,
            axis,
            radii,
            strength,
        } => {
            return loop_shaping::build_circularize(
                source, edges, *center, *normal, *axis, *radii, *strength,
            );
        }
        Operation::FitPatchBoundary {
            faces,
            points,
            landmarks,
            pins,
            strength,
            params,
        } => {
            return fit_patch_boundary::build(
                source, faces, points, landmarks, pins, *strength, params,
            );
        }
        Operation::FitLoopCurve {
            edges,
            points,
            landmarks,
            strength,
        } => return loop_shaping::build_fit(source, edges, points, landmarks, *strength),
        Operation::FitEdgeChain {
            edges,
            points,
            landmarks,
            strength,
            deformation,
        } => {
            return loop_shaping::build_fit_chain(
                source,
                edges,
                points,
                landmarks,
                *strength,
                deformation.as_ref(),
            );
        }
        Operation::SpaceLoop {
            edges,
            pins,
            strength,
        } => return loop_shaping::build_space(source, edges, pins, *strength),
        Operation::SpinExtrude {
            edges,
            center,
            axis,
            angle_degrees,
            axial_distance,
            segments,
        } => {
            return spin_extrude::build(
                source,
                edges,
                *center,
                *axis,
                *angle_degrees,
                *axial_distance,
                *segments,
            );
        }
        Operation::TriangulateFaces { faces } => {
            return face_conversion::triangulate(source, faces);
        }
        Operation::TrianglesToQuads { edges } => return face_conversion::join(source, edges),
        Operation::VertexSlide {
            vertices,
            rails,
            factor,
        } => return vertex_slide::build(source, vertices, rails, *factor),
        Operation::RipEdges {
            edges,
            side_faces,
            offset,
        } => return rip::edges(source, edges, side_faces, *offset),
        Operation::RipVertices {
            vertices,
            side_faces,
            offset,
        } => return rip::vertices(source, vertices, side_faces, *offset),
        Operation::DissolveVertices { vertices } => {
            return dissolve::build_vertices(source, vertices);
        }
        Operation::DissolveEdgesRegion { edges } => return dissolve::build_edges(source, edges),
        Operation::DissolveFaces { faces } => return dissolve::build_faces(source, faces),
        Operation::KnifeSurfacePath { faces, points } => {
            return surface_knife::build_path(source, faces, points);
        }
        Operation::CutSurfaceLoop { faces, points } => {
            return surface_knife::build_loop(source, faces, points);
        }
        Operation::KnifePath { faces, points } => return knife_path::build(source, faces, points),
        Operation::KnifeVertexPath { faces, points } => {
            return knife_path::build_vertex_path(source, faces, points);
        }
        Operation::ConnectVertexPath { faces, vertices } => {
            return connect_vertex_path::build(source, faces, vertices);
        }
        Operation::SubdivideFaces { faces, segments } => {
            return face_subdivide::build(source, faces, *segments);
        }
        Operation::SubdivideSurfaceFaces { faces, segments } => {
            return face_subdivide::build_surface(source, faces, *segments);
        }
        Operation::InsetFacesIndividual { faces, distance } => {
            return individual_faces::inset(source, faces, *distance);
        }
        Operation::ExtrudeFacesIndividual {
            faces,
            distance,
            scale,
        } => return individual_faces::extrude(source, faces, *distance, *scale),
        Operation::SplitSurfaceEdges { edges, fractions } => {
            return surface_edge_split::build(source, edges, fractions);
        }
        Operation::SplitEdges { edges, fractions } => {
            return edge_split::build(source, edges, fractions);
        }
        Operation::MergeVertices { vertices, target } => {
            return merge_vertices::build(source, vertices, target);
        }
        Operation::CollapseEdgeTo {
            edge,
            target,
            max_displacement,
        } => {
            return targeted_collapse::plan(source, *edge, target, *max_displacement);
        }
        Operation::RotateTriangleEdge {
            edge,
            max_deviation,
            max_normal_angle_degrees,
        } => {
            return curved_triangle_rotate::build(
                source,
                *edge,
                *max_deviation,
                *max_normal_angle_degrees,
            );
        }
        Operation::BevelVertices {
            vertices,
            width,
            segments,
        } => return vertex_bevel::build(source, vertices, *width, *segments),
        Operation::ExtrudeEdges {
            edges,
            offset,
            segments,
        } => return boundary_extrude::build(source, edges, *offset, *segments),
        Operation::ExtrudeNormalRegion { faces, params } => {
            return extrude_normal_region::build(source, faces, params);
        }
        Operation::ExtrudePerforatedRegion {
            faces,
            holes,
            params,
        } => {
            return curved_region_extrude::build_perforated(source, faces, holes, params);
        }
        Operation::ExtrudeCurvedRegion { faces, params } => {
            return curved_region_extrude::build(source, faces, params);
        }
        Operation::ExtrudeRegionTransform { faces, params } => {
            return region_extrude_transform::build(source, faces, params);
        }
        _ => {}
    }
    validate(source)?;
    if let Operation::Game(op) = operation {
        return game::plan(source, op);
    }
    if let Operation::BevelProfile {
        edges,
        width,
        segments,
        attribute_policy: BevelAttributePolicy::GeneratedCharts,
    } = operation
    {
        return prismatic_bevel::build(
            source,
            edges,
            *width,
            *segments,
            BevelAttributePolicy::GeneratedCharts,
            false,
        );
    }
    if !source.game_attributes.is_empty()
        && !matches!(
            operation,
            Operation::InsetRegion {
                attribute_policy: RegionAttributePolicy::GeneratedCharts,
                ..
            } | Operation::ExtrudeRegion {
                attribute_policy: RegionAttributePolicy::GeneratedCharts,
                ..
            } | Operation::CurvedLoopCutReprofile { .. }
                | Operation::CurvedEdgeSlide { .. }
                | Operation::Extrude { .. }
                | Operation::ExtrudeProfile { .. }
                | Operation::Inset { .. }
                | Operation::Subdivide { .. }
                | Operation::SubdivideSemiSharp { .. }
                | Operation::LocalBevel { .. }
                | Operation::ConnectedBevel { .. }
                | Operation::RoundedBevel { .. }
                | Operation::PrismaticBevel { .. }
                | Operation::OpeningRim { .. }
                | Operation::ShapedOpeningRim { .. }
                | Operation::EditedOpeningRim { .. }
                | Operation::Conform { .. }
                | Operation::ConformSurface { .. }
                | Operation::MultiSweep { .. }
                | Operation::TwoRailSweep { .. }
                | Operation::OpenSectionSweep { .. }
                | Operation::StitchBoundaryLoops { .. }
                | Operation::ShellHoledSheet { .. }
                | Operation::PartingCut { .. }
                | Operation::PlaneTrim { .. }
                | Operation::ExtrudeSection { .. }
                | Operation::CapBoundaryRegion { .. }
                | Operation::MirrorWeld { .. }
                | Operation::EdgePathSweep { .. }
                | Operation::OpenPathSweep { .. }
                | Operation::ClosedCurveSweep { .. }
                | Operation::ShellFinish { .. }
                | Operation::FittedPanel { .. }
                | Operation::PanelSeat { .. }
                | Operation::ClosedPathFeature { .. }
                | Operation::EdgeFlange { .. }
                | Operation::FeaturePattern { .. }
                | Operation::RaisedProfile { .. }
                | Operation::PocketFinish { .. }
                | Operation::PathFeature { .. }
                | Operation::ProfilePocket { .. }
                | Operation::IntegratedPanelSeat { .. }
                | Operation::PathDeform { .. }
                | Operation::CurveRepeat { .. }
                | Operation::SurfaceAttach { .. }
                | Operation::SurfaceRegion { .. }
                | Operation::SurfaceCut { .. }
                | Operation::DeleteFaces { .. }
                | Operation::Deform { .. }
                | Operation::Bevel { .. }
                | Operation::BevelEdges { .. }
                | Operation::ChamferNetwork { .. }
                | Operation::FilletEdges { .. }
                | Operation::FilletNetwork { .. }
                | Operation::Boolean { .. }
                | Operation::BooleanSolid { .. }
                | Operation::AttributedBooleanSolid { .. }
                | Operation::AppendProfile { .. }
                | Operation::ProfileOffsetMiter { .. }
                | Operation::ProfileExtrudeDraft { .. }
                | Operation::ProfileExtrudeStepped { .. }
                | Operation::ProfileHollow { .. }
                | Operation::ProfileOffsetJoined { .. }
                | Operation::ProfileOffsetBand { .. }
                | Operation::Transform { .. }
                | Operation::SetVertexPositions { .. }
                | Operation::SetMaterial { .. }
                | Operation::SetFaceShading { .. }
                | Operation::SetQuadDiagonal { .. }
                | Operation::SetEdgeAttributes { .. }
                | Operation::SetCornerUvs { .. }
        )
    {
        return Err(unsupported(
            "operation has no game attribute transfer policy; apply topology edits before authoring colors/UV1",
        ));
    }
    // Inset and translation extrusion retain cap corner ordering and its
    // authored diagonal. Accept explicit quads only within the existing planar
    // polygon contract; warped inputs still need the dedicated region tools.
    for (&id, face) in &source.faces {
        let retained_cap = match operation {
            Operation::Extrude { faces, .. } => faces.contains(&id),
            Operation::Inset { face, .. } => *face == id,
            _ => false,
        };
        if retained_cap && face.quad_diagonal.is_some() {
            face_projection(source, face)?;
        }
    }
    // Other legacy topology tools have planar-polygon contracts. An explicit quad
    // diagonal is a surface definition, and must not be silently discarded or
    // reinterpreted by an operation that changes its boundary ordering.
    let touched_by_legacy = |id: FaceId, f: &PolyFace| -> bool {
        match operation {
            Operation::FaceSplit { face, .. }
            | Operation::ExtrudeProfile { face, .. }
            | Operation::Revolve { face, .. }
            | Operation::Sweep { face, .. } => *face == id,
            Operation::Bevel { edge, .. }
            | Operation::EdgeFlip { edge }
            | Operation::EdgeCollapse { edge } => source
                .edges
                .get(edge)
                .is_some_and(|e| f.vertices.iter().any(|v| e.vertices.contains(v))),
            Operation::BevelEdges { edges, .. } => edges.iter().any(|edge| {
                source
                    .edges
                    .get(edge)
                    .is_some_and(|e| f.vertices.iter().any(|v| e.vertices.contains(v)))
            }),
            _ => false,
        }
    };
    if source
        .faces
        .iter()
        .any(|(&id, f)| f.quad_diagonal.is_some() && touched_by_legacy(id, f))
    {
        return Err(unsupported(
            "legacy topology operation on an explicit-diagonal quad; clear the diagonal only if planar, or use a supported quad operation",
        ));
    }
    match operation {
        Operation::Extrude { faces, .. }
            if faces.iter().any(|f| {
                source
                    .faces
                    .get(f)
                    .is_some_and(|f| !f.hole_starts.is_empty())
            }) =>
        {
            return Err(unsupported("use extrude_profile for a face with holes"));
        }
        Operation::Inset { face, .. } | Operation::FaceSplit { face, .. }
            if source
                .faces
                .get(face)
                .is_some_and(|f| !f.hole_starts.is_empty()) =>
        {
            return Err(unsupported("operation does not support holed faces"));
        }
        Operation::EdgeCollapse { edge }
            if source.edges.get(edge).is_some_and(|edge| {
                source.faces.values().any(|f| {
                    !f.hole_starts.is_empty()
                        && f.vertices.iter().any(|v| edge.vertices.contains(v))
                })
            }) =>
        {
            return Err(unsupported(
                "edge collapse does not support a holed incident face",
            ));
        }
        _ => {}
    }
    let mut m = source.clone();
    let mut recipes = BTreeMap::new();
    let mut fillet_trim_recipes = BTreeMap::new();
    let mut constructions = BTreeMap::new();
    let mut revolve_edge_attributes = BTreeMap::new();
    let mut named_edge_pairs = BTreeMap::new();
    let mut roles = BTreeMap::new();
    let mut provenance = BTreeMap::new();
    for &v in source.vertices.keys() {
        recipes.insert(v, copy_recipe(v));
    }
    match operation {
        Operation::Game(_)
        | Operation::CopyFaceRegion { .. }
        | Operation::IndexedSurface { .. }
        | Operation::SampledSurface { .. }
        | Operation::TerrainCorridor { .. }
        | Operation::TerrainEarthwork { .. }
        | Operation::RetainingWall { .. }
        | Operation::Stairs { .. }
        | Operation::WallPath { .. }
        | Operation::BranchGraph { .. }
        | Operation::ShapedLeaf { .. }
        | Operation::PlantRosette { .. }
        | Operation::BranchNetwork { .. }
        | Operation::LeafBlade { .. }
        | Operation::Frond { .. }
        | Operation::RootFlare { .. }
        | Operation::BuildingRoof { .. }
        | Operation::StairFlights { .. }
        | Operation::TerrainGrade { .. }
        | Operation::TerrainFootprint { .. }
        | Operation::TerrainNetwork { .. }
        | Operation::TerrainStrip { .. }
        | Operation::QuadPatchReplace { .. }
        | Operation::InsetCurvedRegion { .. }
        | Operation::InsetSurfaceRegion { .. }
        | Operation::InsetPerforatedSurfaceRegion { .. }
        | Operation::BevelQuadChain { .. }
        | Operation::BevelQuadChainControlled { .. }
        | Operation::QuadProfileGraph { .. }
        | Operation::QuadProfileNetworkRefined { .. }
        | Operation::QuadProfileNetworkBlended { .. }
        | Operation::SurfaceProfilePathsFinished { .. }
        | Operation::SurfaceProfilePaths { .. }
        | Operation::SurfaceProfileNetwork { .. }
        | Operation::QuadProfileNetworkExtended { .. }
        | Operation::QuadProfileNetworkCurved { .. }
        | Operation::QuadProfileNetwork { .. }
        | Operation::QuadDetailGraph { .. }
        | Operation::BevelQuadRoute { .. }
        | Operation::BevelQuadChainsConnected { .. }
        | Operation::InsertQuadChainStations { .. }
        | Operation::BevelQuadChainTerminated { .. }
        | Operation::BevelQuadCorner { .. }
        | Operation::QuadRegionInset { .. }
        | Operation::QuadInsetBand { .. }
        | Operation::SolvedPartialQuadStripRemove { .. }
        | Operation::SolvedQuadStripInsert { .. }
        | Operation::ProfileQuadRow { .. }
        | Operation::SolvedPartialQuadStripInsert { .. }
        | Operation::PartialQuadStripInsert { .. }
        | Operation::PartialQuadStripRemove { .. }
        | Operation::QuadStripRemove { .. }
        | Operation::SurfaceOffsetBand { .. }
        | Operation::IrregularQuadFill { .. }
        | Operation::ProfileJunctionPatch { .. }
        | Operation::BoundaryRowControl { .. }
        | Operation::BoundaryBlendingRows { .. }
        | Operation::DimensionalProfileJunction { .. }
        | Operation::TangentJunctionPatch { .. }
        | Operation::GeneratedPolePatch { .. }
        | Operation::ControlledShoulderTransition { .. }
        | Operation::GuidedIrregularQuadFill { .. }
        | Operation::RemeshDensity { .. }
        | Operation::VolumeArap { .. }
        | Operation::SurfaceTrace { .. }
        | Operation::CurveSculpt { .. }
        | Operation::ArapDeform { .. }
        | Operation::SubdivisionDirectionalHandles { .. }
        | Operation::SubdivisionJointFit { .. }
        | Operation::SubdivisionConstrainedFair { .. }
        | Operation::SubdivisionSurfaceFit { .. }
        | Operation::SubdivisionCurveBrush { .. }
        | Operation::SubdivisionContourSpacing { .. }
        | Operation::SubdivisionFrameFit { .. }
        | Operation::SubdivisionViewContourFit { .. }
        | Operation::SubdivisionSurfaceHandles { .. }
        | Operation::SubdivisionContourFit { .. }
        | Operation::SubdivisionPatchFit { .. }
        | Operation::SubdivisionPatchFair { .. }
        | Operation::SubdivisionCreaseFair { .. }
        | Operation::SolvedQuadJunction { .. }
        | Operation::QuadJunction { .. }
        | Operation::RetopoStrip { .. }
        | Operation::RetopoBridge { .. }
        | Operation::RetopoPatch { .. }
        | Operation::RemeshTriangles { .. }
        | Operation::CharacterShape { .. }
        | Operation::QuadPoleRoute { .. }
        | Operation::QuadPoleRelocate { .. }
        | Operation::QuadRotateEdge { .. }
        | Operation::RetopoDrawQuad { .. }
        | Operation::RetopoExtrudeQuad { .. }
        | Operation::RetopoRelax { .. }
        | Operation::TaperedProfileBevel { .. }
        | Operation::QuadTransitionBridge { .. }
        | Operation::AdaptiveQuadBridge { .. }
        | Operation::QuadResampleBoundary { .. }
        | Operation::OffsetSurfaceEdgeLoop { .. }
        | Operation::VariableProfileBevel { .. }
        | Operation::DirectionalQuadShell { .. }
        | Operation::QuadShell { .. }
        | Operation::SurfaceMatchedBridge { .. }
        | Operation::SurfaceMatchedFill { .. }
        | Operation::BranchSurface { .. }
        | Operation::AttachedLoft { .. }
        | Operation::AttachedChainLoft { .. }
        | Operation::VariableOpenSweep { .. }
        | Operation::StitchBoundaryLoops { .. }
        | Operation::ShellHoledSheet { .. }
        | Operation::PartingCut { .. }
        | Operation::PlaneTrim { .. }
        | Operation::ExtrudeSection { .. }
        | Operation::CapBoundaryRegion { .. }
        | Operation::MirrorWeld { .. }
        | Operation::EdgePathSweep { .. }
        | Operation::NonplanarQuadFill { .. }
        | Operation::VariableShell { .. }
        | Operation::AngledProfileBevel { .. }
        | Operation::CustomProfileBevel { .. }
        | Operation::GuidedQuadFill { .. }
        | Operation::ExtrudeAlongCurve { .. }
        | Operation::OffsetEdgeChain { .. }
        | Operation::OffsetInternalEdgeLoop { .. }
        | Operation::ResampleBoundary { .. }
        | Operation::CurvedBridge { .. }
        | Operation::SurfaceWireframe { .. }
        | Operation::OffsetEdgeLoop { .. }
        | Operation::Wireframe { .. }
        | Operation::RoundedBevelVertices { .. }
        | Operation::Spherize { .. }
        | Operation::ShrinkFatten { .. }
        | Operation::CircularizeLoop { .. }
        | Operation::FitPatchBoundary { .. }
        | Operation::FitLoopCurve { .. }
        | Operation::FitEdgeChain { .. }
        | Operation::SpaceLoop { .. }
        | Operation::SpinExtrude { .. }
        | Operation::TriangulateFaces { .. }
        | Operation::TrianglesToQuads { .. }
        | Operation::VertexSlide { .. }
        | Operation::RipEdges { .. }
        | Operation::RipVertices { .. }
        | Operation::DissolveVertices { .. }
        | Operation::DissolveEdgesRegion { .. }
        | Operation::DissolveFaces { .. }
        | Operation::KnifeSurfacePath { .. }
        | Operation::CutSurfaceLoop { .. }
        | Operation::SplitSurfaceEdges { .. }
        | Operation::KnifePath { .. }
        | Operation::ConnectVertexPath { .. }
        | Operation::KnifeVertexPath { .. }
        | Operation::SubdivideSurfaceFaces { .. }
        | Operation::SubdivideFaces { .. }
        | Operation::InsetFacesIndividual { .. }
        | Operation::ExtrudeFacesIndividual { .. }
        | Operation::SplitEdges { .. }
        | Operation::MergeVertices { .. }
        | Operation::CollapseEdgeTo { .. }
        | Operation::RotateTriangleEdge { .. }
        | Operation::BevelVertices { .. }
        | Operation::ExtrudeEdges { .. }
        | Operation::ExtrudeNormalRegion { .. }
        | Operation::ExtrudePerforatedRegion { .. }
        | Operation::ExtrudeCurvedRegion { .. }
        | Operation::ExtrudeRegionTransform { .. } => unreachable!("handled above"),
        Operation::AppendProfile { profile } => return append_profile::build(source, profile),
        Operation::PlaneCut {
            origin,
            normal,
            keep,
            cap,
            cap_material,
            separation,
        } => {
            roles.extend(boolean::cut(
                source,
                &mut m,
                *origin,
                *normal,
                *keep,
                *cap,
                *cap_material,
                *separation,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::FilletEdges {
            edges,
            radius,
            segments,
        } => {
            roles.extend(fillet::partial(
                source,
                &mut m,
                edges,
                *radius,
                *segments,
                &mut recipes,
                &mut provenance,
                &mut fillet_trim_recipes,
            )?);
        }
        Operation::FaceFeature {
            face,
            feature,
            anchor,
            tangent,
            offset,
            material,
        } => {
            roles.extend(mechanical::on_face(
                source,
                &mut m,
                *face,
                feature,
                *anchor,
                *tangent,
                *offset,
                *material,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::FilletNetwork {
            edges,
            radius,
            segments,
        } => {
            roles.extend(fillet::apply(
                source,
                &mut m,
                edges,
                *radius,
                *segments,
                &mut recipes,
                &mut provenance,
                &mut fillet_trim_recipes,
            )?);
        }
        Operation::MechanicalFeature {
            feature,
            origin,
            axis,
            material,
        } => {
            roles.extend(mechanical::apply(
                source,
                &mut m,
                feature,
                *origin,
                *axis,
                *material,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::InsetRegion {
            faces,
            distance,
            attribute_policy,
        }
        | Operation::ExtrudeRegion {
            faces,
            distance,
            attribute_policy,
        } => {
            roles.extend(region::apply(
                source,
                &mut m,
                faces,
                *distance,
                matches!(operation, Operation::InsetRegion { .. }),
                *attribute_policy,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::ProfileExtrudeDraft { face, params } => {
            roles.extend(profile_solid::draft(
                source,
                &mut m,
                *face,
                params,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::ProfileExtrudeStepped { face, params } => {
            roles.extend(profile_solid::stepped(
                source,
                &mut m,
                *face,
                params,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::ProfileHollow { face, params } => {
            roles.extend(profile_solid::hollow(
                source,
                &mut m,
                *face,
                params,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::ProfileOffsetJoined { face, params } => {
            roles.extend(planar_offset::joined(
                source,
                &mut m,
                *face,
                params,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::ProfileOffsetBand { face, params } => {
            roles.extend(planar_offset::band(
                source,
                &mut m,
                *face,
                params,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::ProfileOffsetMiter { face, distance } => {
            profile_tools::offset_miter(source, *face, *distance, &mut recipes)?;
            roles.insert("faces".into(), vec![*face]);
            provenance.insert(*face, vec![*face]);
        }
        Operation::ProfileOffset { face, distance } => {
            profile_tools::offset(source, &mut m, *face, *distance, &mut recipes)?;
            roles.insert("faces".into(), vec![*face]);
            provenance.insert(*face, vec![*face]);
        }
        Operation::HollowExtrude {
            face,
            height,
            wall,
            floor,
        } => {
            roles.extend(profile_tools::hollow(
                source,
                &mut m,
                *face,
                *height,
                *wall,
                *floor,
                &mut recipes,
                &mut provenance,
            )?);
        }
        Operation::TwoRailSweep { params } => return rail_surface::two_rail(source, params),
        Operation::OpenSectionSweep { params } => return rail_surface::open(source, params),
        Operation::ProfileTransition { sections, material } => {
            let result = profile_transition::apply(
                source,
                &mut m,
                sections,
                *material,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::PathLoft { params, material } => {
            let sections = profile_transition::path_sections(params)?;
            let result = profile_transition::apply(
                source,
                &mut m,
                &sections,
                *material,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::OpenPathSweep {
            profile,
            path,
            initial_up,
            twist_degrees,
            start_tangent,
            end_tangent,
            station_tangents,
            material,
        } => {
            return sweep::append_open(
                source,
                profile,
                path,
                *initial_up,
                *twist_degrees,
                *start_tangent,
                *end_tangent,
                station_tangents.as_deref(),
                *material,
            );
        }
        Operation::ClosedCurveSweep {
            profile,
            path,
            initial_up,
            twist_degrees,
            material,
        } => {
            return sweep::append_closed(
                source,
                profile,
                path,
                *initial_up,
                *twist_degrees,
                *material,
            );
        }
        Operation::ClosedSweep {
            face,
            path,
            initial_up,
            twist_degrees,
        } => {
            let result = sweep::apply_closed(
                source,
                &mut m,
                *face,
                path,
                *initial_up,
                *twist_degrees,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::ChamferNetwork { edges, width } => {
            let result = bevel::apply_network(
                source,
                &mut m,
                edges,
                *width,
                true,
                &mut recipes,
                &mut provenance,
            )?;
            roles.insert("bevel_faces".into(), result.bevel_faces);
            roles.insert("corner_faces".into(), result.corner_faces);
            roles.insert("modified_faces".into(), result.modified_faces);
        }
        Operation::Deform {
            vertices,
            deformation,
        } => {
            deform::apply(source, vertices, deformation, &mut recipes)?;
            if matches!(deformation, deform::Deformation::Lattice { .. }) {
                for f in m.faces.values_mut().filter(|f| {
                    f.vertices.len() == 4
                        && f.hole_starts.is_empty()
                        && f.vertices.iter().any(|v| vertices.contains(v))
                }) {
                    f.quad_diagonal.get_or_insert(QuadDiagonal::ZeroTwo);
                }
            }
        }
        Operation::Loft { sections, material } => {
            let result = loft::apply(
                source,
                &mut m,
                sections,
                *material,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::BooleanSolid {
            kind,
            operand,
            operand_roles,
        } => {
            let result = boolean::apply_solid(
                source,
                &mut m,
                *kind,
                operand,
                operand_roles,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            named_edge_pairs = result.edge_roles;
        }
        Operation::AttributedBooleanSolid {
            kind,
            operand,
            operand_roles,
        } => {
            let result = boolean::apply_attributed_solid(
                source,
                &mut m,
                *kind,
                operand,
                operand_roles,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            named_edge_pairs = result.edge_roles;
        }
        Operation::Boolean { kind, operand } => {
            let result = boolean::apply(
                source,
                &mut m,
                *kind,
                operand,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
        }
        Operation::Mirror {
            faces,
            origin,
            normal,
            keep_original,
        } => {
            let result = repetition::mirror(
                source,
                &mut m,
                faces,
                *origin,
                *normal,
                *keep_original,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::LinearArray {
            faces,
            offset,
            count,
        } => {
            let result = repetition::linear_array(
                source,
                &mut m,
                faces,
                *offset,
                *count,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::RadialArray {
            faces,
            axis_origin,
            axis_direction,
            step_degrees,
            count,
        } => {
            let result = repetition::radial_array(
                source,
                &mut m,
                faces,
                *axis_origin,
                *axis_direction,
                *step_degrees,
                *count,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::SubdivideSemiSharp { faces, decay } => {
            let result = subdivision::apply_semi_sharp(
                source,
                &mut m,
                faces,
                *decay,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::RoundedBevel {
            edges,
            width,
            segments,
        } => {
            return rounded_bevel::build(source, edges, *width, *segments);
        }
        Operation::ConnectedBevel { edges, width } => {
            return connected_bevel::build(source, edges, *width);
        }
        Operation::LocalBevel {
            edges,
            width,
            segments,
        } => {
            let result = local_bevel::apply(
                source,
                &mut m,
                edges,
                *width,
                *segments,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::OpeningRim {
            face,
            hole,
            width,
            segments,
            profile,
        } => {
            return opening_rim::build(source, *face, hole, *width, *segments, *profile);
        }
        Operation::ShapedOpeningRim {
            face,
            hole,
            width,
            segments,
            profile,
            corners,
        } => {
            return opening_rim::build_shaped(
                source, *face, hole, *width, *segments, *profile, *corners,
            );
        }
        Operation::EditedOpeningRim {
            face,
            hole,
            width,
            segments,
            profile,
            corners,
        } => {
            return opening_rim::build_edited(
                source, *face, hole, *width, *segments, *profile, *corners,
            );
        }
        Operation::PrismaticBevel {
            edges,
            width,
            segments,
            attribute_policy,
        } => {
            return prismatic_bevel::build(
                source,
                edges,
                *width,
                *segments,
                *attribute_policy,
                true,
            );
        }
        Operation::ClosedPathFeature { face, params } => {
            return closed_path_feature::build(source, *face, params);
        }
        Operation::EdgeFlange { face, edge, params } => {
            return edge_flange::build(source, *face, *edge, params);
        }
        Operation::FeaturePattern { face, params } => {
            return feature_pattern::build(source, *face, params);
        }
        Operation::RaisedProfile { face, params } => {
            return raised_profile::build(source, *face, params);
        }
        Operation::PocketFinish { face, params } => {
            return pocket_finish::build(source, *face, params);
        }
        Operation::PathFeature { face, params } => {
            return path_feature::build(source, *face, params);
        }
        Operation::ProfilePocket { face, params } => {
            return profile_pocket::build(source, *face, params);
        }
        Operation::IntegratedPanelSeat { face, params } => {
            return integrated_panel::build(source, *face, params);
        }
        Operation::PanelSeat { face, params } => return panel_seat::build(source, *face, params),
        Operation::FittedPanel {
            faces,
            target_faces,
            params,
        } => {
            let out = fitted_panel::build(source, faces, target_faces, params)?;
            return detail_plan::finish(source, out.mesh, out.roles, out.provenance);
        }
        Operation::ShellFinish { faces, params } => {
            let out = shell_finish::finish(source, faces, params)?;
            return detail_plan::finish(source, out.mesh, out.roles, out.provenance);
        }
        Operation::PathDeform { faces, params } => {
            return path_deform::build(source, faces, params);
        }
        Operation::CurveRepeat { faces, params } => {
            let out =
                curve_repeat::build(source, &mut m, faces, params, &mut recipes, &mut provenance)?;
            roles.extend(out.roles);
            revolve_edge_attributes = out.edge_attributes;
        }
        Operation::SurfaceAttach {
            faces,
            target_faces,
            params,
        } => {
            let out = surface_attach::build(
                source,
                &mut m,
                faces,
                target_faces,
                params,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(out.roles);
            revolve_edge_attributes = out.edge_attributes;
        }
        Operation::MultiSweep { params } => return detail_plan::sweep(source, params),
        Operation::SurfaceRegion { faces, spec } => {
            let out = surface_region::build(source, faces, spec)?;
            return detail_plan::finish(source, out.mesh, out.roles, out.provenance);
        }
        Operation::SurfaceCut {
            faces,
            path,
            direction,
            max_distance,
        } => {
            let out = surface_path::cut(source, faces, path, *direction, *max_distance)?;
            let mut p = detail_plan::finish(
                source,
                out.mesh,
                BTreeMap::from([
                    ("inside".into(), out.inside.clone()),
                    ("outside".into(), out.outside.clone()),
                    (
                        "faces".into(),
                        out.inside.into_iter().chain(out.outside).collect(),
                    ),
                ]),
                out.provenance,
            )?;
            p.edge_roles.insert("cut".into(), out.boundary);
            return Ok(p);
        }
        Operation::ConformSurface {
            vertices,
            target,
            projection,
            max_distance,
            offset,
            miss,
            normal_policy,
            ambiguity,
        } => {
            conform::apply_with_normals(
                source,
                vertices,
                target,
                projection,
                *max_distance,
                *offset,
                *miss,
                *normal_policy,
                *ambiguity,
                &mut recipes,
            )?;
            for f in m.faces.values_mut().filter(|f| {
                f.vertices.len() == 4
                    && f.hole_starts.is_empty()
                    && f.vertices.iter().any(|v| vertices.contains(v))
            }) {
                f.quad_diagonal.get_or_insert(QuadDiagonal::ZeroTwo);
            }
        }
        Operation::Conform {
            vertices,
            target,
            projection,
            max_distance,
            offset,
            miss,
        } => {
            conform::apply(
                source,
                vertices,
                target,
                projection,
                *max_distance,
                *offset,
                *miss,
                &mut recipes,
            )?;
            for f in m.faces.values_mut().filter(|f| {
                f.vertices.len() == 4
                    && f.hole_starts.is_empty()
                    && f.vertices.iter().any(|v| vertices.contains(v))
            }) {
                f.quad_diagonal.get_or_insert(QuadDiagonal::ZeroTwo);
            }
        }
        Operation::Subdivide { faces } => {
            let result = subdivision::apply(source, &mut m, faces, &mut recipes, &mut provenance)?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::LoopCut { edge, factor } => {
            let result = quad_edit::loop_cut(
                source,
                &mut m,
                *edge,
                *factor,
                &mut recipes,
                &mut provenance,
                false,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
            named_edge_pairs = result.edge_roles;
        }
        Operation::EdgeSlide {
            edges,
            rails,
            factor,
        } => {
            let result = quad_edit::edge_slide(
                source,
                &mut m,
                edges,
                rails,
                *factor,
                &mut recipes,
                &mut provenance,
                false,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
            named_edge_pairs = result.edge_roles;
        }
        Operation::CurvedLoopCutReprofile { edge, factor } => {
            let result = quad_edit::loop_cut(
                source,
                &mut m,
                *edge,
                *factor,
                &mut recipes,
                &mut provenance,
                true,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
            named_edge_pairs = result.edge_roles;
        }
        Operation::CurvedEdgeSlide {
            edges,
            rails,
            factor,
        } => {
            let result = quad_edit::edge_slide(
                source,
                &mut m,
                edges,
                rails,
                *factor,
                &mut recipes,
                &mut provenance,
                true,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
            named_edge_pairs = result.edge_roles;
        }
        Operation::DissolveEdges { edges } => {
            let result = quad_edit::dissolve(source, &mut m, edges, &mut provenance)?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
            named_edge_pairs = result.edge_roles;
        }
        Operation::BevelProfile {
            edges,
            width,
            segments,
            attribute_policy: _,
        } => {
            let result = bevel_profile::apply_edges(
                source,
                &mut m,
                edges,
                *width,
                *segments,
                &mut recipes,
                &mut provenance,
                BevelAttributePolicy::Legacy,
            )?;
            roles.insert("bevel_faces".into(), result.bevel_faces);
            roles.insert("modified_faces".into(), result.modified_faces);
        }
        Operation::SetQuadDiagonal { faces, diagonal } => {
            for id in select_faces(source, faces)? {
                let f = m.faces.get_mut(&id).unwrap();
                if diagonal.is_some() && (f.vertices.len() != 4 || !f.hole_starts.is_empty()) {
                    return Err(unsupported(
                        "explicit quad diagonal requires a four-corner face without holes",
                    ));
                }
                f.quad_diagonal = *diagonal;
            }
        }
        Operation::SetFaceShading { faces, shading } => {
            for id in select_faces(source, faces)? {
                m.faces.get_mut(&id).unwrap().shading = *shading;
            }
        }
        Operation::Sweep {
            face,
            path,
            initial_up,
            twist_degrees,
            start_tangent,
            end_tangent,
            station_tangents,
        } => {
            let result = sweep::apply(
                source,
                &mut m,
                *face,
                path,
                *initial_up,
                *twist_degrees,
                *start_tangent,
                *end_tangent,
                station_tangents.as_deref(),
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::Revolve {
            face,
            axis_origin,
            axis_direction,
            angle_degrees,
            segments,
        } => {
            let result = revolve::apply(
                source,
                &mut m,
                *face,
                *axis_origin,
                *axis_direction,
                *angle_degrees,
                *segments,
                &mut recipes,
                &mut provenance,
            )?;
            roles.extend(result.roles);
            revolve_edge_attributes = result.edge_attributes;
        }
        Operation::ExtrudeProfile { face, height } => {
            let outputs = profile_extrude::apply(
                source,
                &mut m,
                *face,
                *height,
                &mut recipes,
                &mut provenance,
            )?;
            for &top in &outputs["top"] {
                constructions.insert(
                    top,
                    FaceConstruction::CapFromFace {
                        source_face: *face,
                        vertices: m.faces[&top].vertices.clone(),
                    },
                );
            }
            roles.extend(outputs);
        }
        Operation::Bevel { edge, width } => {
            let output =
                bevel::apply(source, &mut m, *edge, *width, &mut recipes, &mut provenance)?;
            roles.insert("bevel_faces".into(), vec![output.bevel_face]);
            roles.insert("modified_faces".into(), output.modified_faces);
        }
        Operation::BevelEdges { edges, width } => {
            let result = bevel::apply_network(
                source,
                &mut m,
                edges,
                *width,
                false,
                &mut recipes,
                &mut provenance,
            )?;
            roles.insert("bevel_faces".into(), result.bevel_faces);
            roles.insert("corner_faces".into(), result.corner_faces);
            roles.insert("modified_faces".into(), result.modified_faces);
        }
        Operation::SetMaterial { faces, material } => {
            for face in select_faces(source, faces)? {
                m.faces.get_mut(&face).unwrap().material = *material;
            }
        }
        Operation::SetEdgeAttributes {
            edges,
            seam,
            crease,
        } => {
            let selected = edges.iter().copied().collect::<BTreeSet<_>>();
            if selected.is_empty()
                || selected.len() != edges.len()
                || !crease.is_finite()
                || !(0.0..=1.0).contains(crease)
            {
                return Err(invalid("invalid edge attribute selection or crease"));
            }
            for id in selected {
                let e = m
                    .edges
                    .get_mut(&id)
                    .ok_or_else(|| invalid("missing attribute edge"))?;
                e.seam = *seam;
                e.crease = *crease;
            }
        }
        Operation::SetCornerUvs { face, uvs } => {
            let f = m
                .faces
                .get_mut(face)
                .ok_or_else(|| invalid("missing UV face"))?;
            if uvs.len() != f.vertices.len() || uvs.iter().flatten().any(|v| !v.is_finite()) {
                return Err(invalid("UV corner count or nonfinite UV"));
            }
            f.corner_uvs = uvs.clone();
        }
        Operation::Primitive(p) => {
            primitive_mesh(&mut m, p)?;
            for (&v, &p) in &m.vertices {
                recipes.insert(
                    v,
                    PositionRecipe {
                        vertex: v,
                        terms: vec![],
                        matrix: IDENTITY,
                        offset: p,
                    },
                );
            }
            roles.insert("faces".into(), m.faces.keys().copied().collect());
        }
        Operation::SetVertexPositions {
            updates,
            coordinate_bound,
            max_rounding_error,
        } => {
            if updates.is_empty() || updates.len() > 100_000 {
                return Err(invalid("set_vertex_positions requires 1..100000 updates"));
            }
            let mut selected = BTreeSet::new();
            let mut authored_change = false;
            let mut represented_change = false;
            for update in updates {
                if !selected.insert(update.vertex) {
                    return Err(invalid("duplicate set_vertex_positions target"));
                }
                let source_position = source
                    .vertices
                    .get(&update.vertex)
                    .ok_or_else(|| invalid("missing set_vertex_positions target"))?;
                let mut position = [0.; 3];
                for axis in 0..3 {
                    position[axis] = mesh_core::checked_f32(
                        update.position[axis],
                        *coordinate_bound,
                        *max_rounding_error,
                    )
                    .map_err(|error| invalid(format!("set_vertex_positions: {error}")))?;
                    authored_change |= update.position[axis] != f64::from(source_position[axis]);
                    represented_change |= position[axis] != source_position[axis];
                }
                recipes.insert(
                    update.vertex,
                    PositionRecipe {
                        vertex: update.vertex,
                        terms: vec![],
                        matrix: IDENTITY,
                        offset: position,
                    },
                );
            }
            // Individual small components may round within the authored error
            // budget. Reject only a wholly erased nonzero batch movement.
            if authored_change && !represented_change {
                return Err(invalid(
                    "set_vertex_positions movement is entirely erased by f32 rounding",
                ));
            }
        }
        Operation::Transform {
            vertices,
            matrix,
            offset,
        } => {
            let ids = vertices.iter().copied().collect::<BTreeSet<_>>();
            if ids.is_empty()
                || ids.len() != vertices.len()
                || ids.iter().any(|v| !m.vertices.contains_key(v))
                || matrix
                    .iter()
                    .flatten()
                    .chain(offset)
                    .any(|v| !v.is_finite())
            {
                return Err(invalid("invalid transform selection or matrix"));
            }
            for v in ids {
                recipes.insert(
                    v,
                    PositionRecipe {
                        vertex: v,
                        terms: vec![PositionTerm {
                            source: v,
                            weight: 1.,
                        }],
                        matrix: *matrix,
                        offset: *offset,
                    },
                );
            }
        }
        Operation::Extrude { faces, offset } => {
            if offset.iter().any(|v| !v.is_finite()) || offset.iter().all(|&v| v == 0.) {
                return Err(invalid("extrude requires finite nonzero offset"));
            }
            let selected = select_faces(source, faces)?;
            let boundary = disk_boundary(source, &selected)?;
            let vertices = selected
                .iter()
                .flat_map(|f| source.faces[f].vertices.iter().copied())
                .collect::<BTreeSet<_>>();
            let mut mapped = BTreeMap::new();
            for v in vertices {
                let nv = add_vertex(&mut m, [0.; 3])?;
                mapped.insert(v, nv);
                let mut r = copy_recipe(v);
                r.vertex = nv;
                r.offset = *offset;
                recipes.insert(nv, r);
            }
            for &f in &selected {
                let sf = &source.faces[&f];
                let ring = sf.vertices.iter().map(|v| mapped[v]).collect::<Vec<_>>();
                m.faces.get_mut(&f).unwrap().vertices = ring.clone();
                constructions.insert(
                    f,
                    FaceConstruction::CapFromFace {
                        source_face: f,
                        vertices: ring,
                    },
                );
                provenance.insert(f, vec![f]);
            }
            let mut sides = vec![];
            for (f, k) in boundary {
                let sf = &source.faces[&f];
                let (a, b) = (sf.vertices[k], sf.vertices[(k + 1) % sf.vertices.len()]);
                let id = add_face(
                    &mut m,
                    vec![a, b, mapped[&b], mapped[&a]],
                    vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                    sf.material,
                )?;
                constructions.insert(
                    id,
                    FaceConstruction::SideFromEdge {
                        source_face: f,
                        source_corner: k as u32,
                        top_a: mapped[&a],
                        top_b: mapped[&b],
                    },
                );
                provenance.insert(id, vec![f]);
                let j = (k + 1) % sf.vertices.len();
                attribute_transfer::corners(
                    source,
                    &mut m,
                    f,
                    id,
                    &[vec![(k, 1.)], vec![(j, 1.)], vec![(j, 1.)], vec![(k, 1.)]],
                );
                sides.push(id);
            }
            roles.insert("top".into(), faces.clone());
            roles.insert("cap".into(), faces.clone());
            roles.insert("side_faces".into(), sides.clone());
            roles.insert("sides".into(), sides);
            prune(&mut m);
        }
        Operation::Inset { face, distance } => {
            if !distance.is_finite() || *distance <= 0. {
                return Err(invalid("inset distance must be positive finite"));
            }
            let sf = source
                .faces
                .get(face)
                .ok_or_else(|| invalid("missing inset face"))?
                .clone();
            let (projected, sign) = face_projection(source, &sf)?;
            let n = sf.vertices.len();
            if (0..n).any(|i| {
                f64::from(orient(
                    projected[(i + n - 1) % n],
                    projected[i],
                    projected[(i + 1) % n],
                )) * sign
                    <= 0.
            }) {
                return Err(unsupported("inset supports strictly convex faces only"));
            }
            let p0 = source.vertices[&sf.vertices[0]];
            let e1 = sub(source.vertices[&sf.vertices[1]], p0);
            let length = dot(e1, e1).sqrt();
            let u = e1.map(|x| x / length);
            let normal = cross(e1, sub(source.vertices[&sf.vertices[2]], p0));
            let normal = normal.map(|x| x / dot(normal, normal).sqrt());
            let v = cross(normal, u);
            let points = sf
                .vertices
                .iter()
                .map(|id| {
                    let d = sub(source.vertices[id], p0);
                    [dot(d, u), dot(d, v)]
                })
                .collect::<Vec<_>>();
            let mut inner = vec![];
            for i in 0..n {
                let a = points[(i + n - 1) % n];
                let b = points[i];
                let c = points[(i + 1) % n];
                let inward = |a: [f64; 2], b: [f64; 2]| {
                    let d = [b[0] - a[0], b[1] - a[1]];
                    let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
                    [-d[1] / len, d[0] / len]
                };
                let na = inward(a, b);
                let nb = inward(b, c);
                let denominator = 1. + na[0] * nb[0] + na[1] * nb[1];
                if denominator <= 1e-12 {
                    return Err(unsupported("inset corner nearly flat"));
                }
                let delta = [
                    f64::from(*distance) * (na[0] + nb[0]) / denominator,
                    f64::from(*distance) * (na[1] + nb[1]) / denominator,
                ];
                let q = [b[0] + delta[0], b[1] + delta[1]];
                for j in 0..n {
                    let x = points[j];
                    let y = points[(j + 1) % n];
                    let inside = (y[0] - x[0]) * (q[1] - x[1]) - (y[1] - x[1]) * (q[0] - x[0]);
                    if inside <= 0. {
                        return Err(invalid("inset exceeds polygon interior"));
                    }
                }
                let off = std::array::from_fn(|k| (u[k] * delta[0] + v[k] * delta[1]) as f32);
                let nv = add_vertex(&mut m, [0.; 3])?;
                let mut r = copy_recipe(sf.vertices[i]);
                r.vertex = nv;
                r.offset = off;
                recipes.insert(nv, r);
                inner.push(nv);
            }
            m.faces.get_mut(face).unwrap().vertices = inner.clone();
            constructions.insert(
                *face,
                FaceConstruction::CapFromFace {
                    source_face: *face,
                    vertices: inner.clone(),
                },
            );
            let mut rim = vec![];
            for i in 0..n {
                let j = (i + 1) % n;
                let f = add_face(
                    &mut m,
                    vec![sf.vertices[i], sf.vertices[j], inner[j], inner[i]],
                    vec![
                        sf.corner_uvs[i],
                        sf.corner_uvs[j],
                        sf.corner_uvs[j],
                        sf.corner_uvs[i],
                    ],
                    sf.material,
                )?;
                provenance.insert(f, vec![*face]);
                attribute_transfer::corners(
                    source,
                    &mut m,
                    *face,
                    f,
                    &[vec![(i, 1.)], vec![(j, 1.)], vec![(j, 1.)], vec![(i, 1.)]],
                );
                rim.push(f);
            }
            provenance.insert(*face, vec![*face]);
            roles.insert("inset".into(), vec![*face]);
            roles.insert("cap".into(), vec![*face]);
            roles.insert("rim".into(), rim);
        }
        Operation::DeleteFaces { faces } => {
            let selected = select_faces(source, faces)?;
            for f in selected {
                m.faces.remove(&f);
                m.game_attributes.uv1.remove(&f);
                m.game_attributes.colors.remove(&f);
            }
            prune(&mut m);
        }
        Operation::FaceSplit { face, a, b } => {
            let sf = source
                .faces
                .get(face)
                .ok_or_else(|| invalid("missing split face"))?;
            let ia = sf
                .vertices
                .iter()
                .position(|v| v == a)
                .ok_or_else(|| invalid("split vertex not in face"))?;
            let ib = sf
                .vertices
                .iter()
                .position(|v| v == b)
                .ok_or_else(|| invalid("split vertex not in face"))?;
            let n = sf.vertices.len();
            if ia == ib || (ia + 1) % n == ib || (ib + 1) % n == ia {
                return Err(invalid("split diagonal must join nonadjacent corners"));
            }
            let (projection, _) = face_projection(source, sf)?;
            let pa = projection[ia];
            let pb = projection[ib];
            for k in 0..n {
                let j = (k + 1) % n;
                if k != ia
                    && k != ib
                    && j != ia
                    && j != ib
                    && intersect(pa, pb, projection[k], projection[j])
                {
                    return Err(invalid("split diagonal crosses polygon boundary"));
                }
                if k != ia && k != ib && on_segment(pa, pb, projection[k]) {
                    return Err(invalid("split diagonal touches another corner"));
                }
            }
            let midpoint = [
                (f64::from(pa[0]) + f64::from(pb[0])) / 2.,
                (f64::from(pa[1]) + f64::from(pb[1])) / 2.,
            ];
            let mut inside = false;
            for k in 0..n {
                let x = projection[k].map(f64::from);
                let y = projection[(k + 1) % n].map(f64::from);
                if (x[1] > midpoint[1]) != (y[1] > midpoint[1])
                    && midpoint[0] < (y[0] - x[0]) * (midpoint[1] - x[1]) / (y[1] - x[1]) + x[0]
                {
                    inside = !inside;
                }
            }
            if !inside {
                return Err(invalid("split diagonal is outside the face"));
            }
            let path = |start: usize, end: usize| {
                let mut p = vec![start];
                let mut k = start;
                while k != end {
                    k = (k + 1) % n;
                    p.push(k);
                }
                p
            };
            let x = path(ia, ib);
            let y = path(ib, ia);
            m.faces.remove(face);
            let first = add_face(
                &mut m,
                x.iter().map(|&i| sf.vertices[i]).collect(),
                x.iter().map(|&i| sf.corner_uvs[i]).collect(),
                sf.material,
            )?;
            let id = add_face(
                &mut m,
                y.iter().map(|&i| sf.vertices[i]).collect(),
                y.iter().map(|&i| sf.corner_uvs[i]).collect(),
                sf.material,
            )?;
            provenance.insert(first, vec![*face]);
            provenance.insert(id, vec![*face]);
            roles.insert("faces".into(), vec![first, id]);
        }
        Operation::EdgeFlip { edge } => {
            let e = source
                .edges
                .get(edge)
                .ok_or_else(|| invalid("missing flip edge"))?;
            if e.seam || e.crease != 0. {
                return Err(unsupported("cannot flip seam or creased edge"));
            }
            let incident = source
                .faces
                .iter()
                .filter(|(_, f)| e.vertices.iter().all(|v| f.vertices.contains(v)))
                .collect::<Vec<_>>();
            if incident.len() != 2
                || incident.iter().any(|(_, f)| f.vertices.len() != 3)
                || incident[0].1.material != incident[1].1.material
            {
                return Err(unsupported(
                    "flip requires two triangles of the same material",
                ));
            }
            let (&f1, x) = incident[0];
            let (&f2, y) = incident[1];
            let k = (0..3)
                .find(|&k| key([x.vertices[k], x.vertices[(k + 1) % 3]]) == key(e.vertices))
                .unwrap();
            let (a, b, c) = (
                x.vertices[k],
                x.vertices[(k + 1) % 3],
                x.vertices[(k + 2) % 3],
            );
            let d = *y.vertices.iter().find(|&&v| v != a && v != b).unwrap();
            let quad = PolyFace {
                quad_diagonal: None,
                shading: Default::default(),
                hole_starts: vec![],
                hole_names: vec![],
                vertices: vec![a, d, b, c],
                corner_uvs: vec![[0.; 2]; 4],
                material: x.material,
            };
            let (projected, sign) = face_projection(source, &quad)
                .map_err(|_| unsupported("edge flip requires a coplanar convex triangle pair"))?;
            if (0..4).any(|i| {
                f64::from(orient(
                    projected[(i + 3) % 4],
                    projected[i],
                    projected[(i + 1) % 4],
                )) * sign
                    <= 0.
            }) {
                return Err(unsupported(
                    "edge flip requires a strictly convex quadrilateral",
                ));
            }
            let mut uv = BTreeMap::new();
            for f in [x, y] {
                for (&v, &u) in f.vertices.iter().zip(&f.corner_uvs) {
                    if uv
                        .get(&v)
                        .is_some_and(|old: &[f32; 2]| old.map(f32::to_bits) != u.map(f32::to_bits))
                    {
                        return Err(unsupported("UV discontinuity on flip"));
                    }
                    uv.insert(v, u);
                }
            }
            for (id, ring) in [(f1, vec![c, d, b]), (f2, vec![d, c, a])] {
                m.faces.insert(
                    id,
                    PolyFace {
                        quad_diagonal: None,
                        shading: Default::default(),
                        hole_starts: vec![],
                        hole_names: vec![],
                        corner_uvs: ring.iter().map(|v| uv[v]).collect(),
                        vertices: ring,
                        material: x.material,
                    },
                );
                provenance.insert(id, vec![f1, f2]);
            }
        }
        Operation::EdgeCollapse { edge } => {
            let e = source
                .edges
                .get(edge)
                .ok_or_else(|| invalid("missing collapse edge"))?;
            if e.seam || e.crease != 0. {
                return Err(unsupported("cannot collapse seam or creased edge"));
            }
            if source.edges.values().any(|other| {
                other.vertices.iter().any(|v| e.vertices.contains(v))
                    && (other.seam || other.crease != 0.)
            }) {
                return Err(unsupported(
                    "collapse neighborhood contains protected edge metadata",
                ));
            }
            if source
                .faces
                .values()
                .filter(|f| e.vertices.iter().any(|v| f.vertices.contains(v)))
                .any(|f| f.vertices.len() != 3)
            {
                return Err(unsupported("collapse supports triangle neighborhoods only"));
            }
            let [a, b] = e.vertices;
            let mut r = copy_recipe(a);
            r.terms = vec![
                PositionTerm {
                    source: a,
                    weight: 0.5,
                },
                PositionTerm {
                    source: b,
                    weight: 0.5,
                },
            ];
            recipes.insert(a, r);
            for f in m.faces.values_mut() {
                for v in &mut f.vertices {
                    if *v == b {
                        *v = a;
                    }
                }
            }
            m.faces
                .retain(|_, f| f.vertices.iter().copied().collect::<BTreeSet<_>>().len() == 3);
            m.vertices.remove(&b);
            prune(&mut m);
        }
        Operation::Bridge {
            first,
            second,
            material,
        } => {
            if first.len() != second.len() || !(3..=64).contains(&first.len()) {
                return Err(unsupported(
                    "bridge requires two equal boundary loops of 3..64 vertices",
                ));
            }
            let all = first.iter().chain(second).copied().collect::<BTreeSet<_>>();
            if all.len() != first.len() * 2 || all.iter().any(|v| !source.vertices.contains_key(v))
            {
                return Err(invalid("bridge loops must be disjoint existing vertices"));
            }
            let boundary = |a: VertexId, b: VertexId| {
                source
                    .faces
                    .values()
                    .filter(|f| {
                        f.boundary_corner_pairs()
                            .unwrap()
                            .into_iter()
                            .any(|(i, j)| key([f.vertices[i], f.vertices[j]]) == key([a, b]))
                    })
                    .count()
                    == 1
            };
            let mut added = vec![];
            for i in 0..first.len() {
                let j = (i + 1) % first.len();
                if !boundary(first[i], first[j]) || !boundary(second[i], second[j]) {
                    return Err(invalid("bridge loops must follow boundary edges"));
                }
                added.push(add_face(
                    &mut m,
                    vec![first[i], first[j], second[j], second[i]],
                    vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                    *material,
                )?);
            }
            roles.insert("faces".into(), added);
        }
    }
    // New descendants inherit unanimous source shading. Mixed ancestry retains
    // the operation's explicit policy (or its default flat policy).
    for (&id, face) in &mut m.faces {
        if !source.faces.contains_key(&id)
            && let Some(ancestors) = provenance.get(&id)
        {
            let policies = ancestors
                .iter()
                .filter_map(|id| source.faces.get(id).map(|f| f.shading))
                .collect::<Vec<_>>();
            if let Some(&policy) = policies.first()
                && policies.iter().all(|&p| p == policy)
            {
                face.shading = policy;
            }
        }
    }
    let seam_bevel = match operation {
        Operation::Bevel { edge, .. } => bevel::seam_neighborhood(source, &[*edge]),
        Operation::BevelEdges { edges, .. } | Operation::ChamferNetwork { edges, .. } => {
            bevel::seam_neighborhood(source, edges)
        }
        _ => false,
    };
    if matches!(
        operation,
        Operation::Bevel { .. } | Operation::BevelEdges { .. } | Operation::ChamferNetwork { .. }
    ) {
        if seam_bevel {
            attribute_transfer::seam_bevel(source, &mut m, &recipes, &provenance)?;
        } else {
            attribute_transfer::bevel(source, &mut m, &recipes, &provenance)?;
        }
    }
    rebuild_edges(&mut m)?;
    if matches!(
        operation,
        Operation::ProfileOffsetJoined { .. }
            | Operation::ProfileOffsetBand { .. }
            | Operation::ProfileExtrudeDraft { .. }
            | Operation::ProfileExtrudeStepped { .. }
            | Operation::ProfileHollow { .. }
    ) {
        let mut perimeter = BTreeSet::new();
        for id in &roles["faces"] {
            let face = &m.faces[id];
            for (a, b) in face.boundary_corner_pairs()? {
                perimeter.insert(key([face.vertices[a], face.vertices[b]]));
            }
        }
        for edge in m.edges.values_mut() {
            if perimeter.contains(&key(edge.vertices)) {
                edge.seam = true;
            }
        }
    }
    if seam_bevel {
        bevel::transfer_seams(source, &mut m, &recipes, &provenance);
    }
    match operation {
        Operation::Bevel { edge, .. } => {
            bevel::transfer_creases(source, &mut m, &recipes, &[*edge]);
        }
        Operation::BevelEdges { edges, .. } | Operation::ChamferNetwork { edges, .. } => {
            bevel::transfer_creases(source, &mut m, &recipes, edges);
        }
        Operation::FilletEdges { edges, .. } | Operation::FilletNetwork { edges, .. } => {
            fillet::transfer_seams(source, &mut m, &provenance, &fillet_trim_recipes, edges);
            bevel::transfer_creases(source, &mut m, &fillet_trim_recipes, edges);
        }
        _ => {}
    }
    for edge in m.edges.values_mut() {
        if let Some(&(seam, crease)) = revolve_edge_attributes.get(&key(edge.vertices)) {
            edge.seam = seam;
            edge.crease = crease;
        }
    }

    if matches!(
        operation,
        Operation::HollowExtrude { .. }
            | Operation::ChamferNetwork { .. }
            | Operation::InsetRegion {
                attribute_policy: RegionAttributePolicy::Legacy,
                ..
            }
            | Operation::ExtrudeRegion {
                attribute_policy: RegionAttributePolicy::Legacy,
                ..
            }
            | Operation::FilletNetwork { .. }
            | Operation::FilletEdges { .. }
    ) {
        let mut charts = BTreeMap::new();
        let mut seams = BTreeSet::new();
        for f in m.faces.values() {
            for (i, j) in f.boundary_corner_pairs()? {
                let pair = key([f.vertices[i], f.vertices[j]]);
                let uv = if f.vertices[i] < f.vertices[j] {
                    [f.corner_uvs[i], f.corner_uvs[j]]
                } else {
                    [f.corner_uvs[j], f.corner_uvs[i]]
                };
                if charts.insert(pair, uv).is_some_and(|old| old != uv) {
                    seams.insert(pair);
                }
            }
        }
        for e in m.edges.values_mut() {
            if seams.contains(&key(e.vertices)) {
                e.seam = true;
            }
        }
    }
    // Transfer seam/crease metadata to remapped extrusion cap edges.
    for (&f, construction) in &constructions {
        if let FaceConstruction::CapFromFace {
            source_face,
            vertices,
        } = construction
        {
            let old = &source.faces[source_face];
            for (k, next) in old.boundary_corner_pairs()? {
                let original = source
                    .edges
                    .values()
                    .find(|e| key(e.vertices) == key([old.vertices[k], old.vertices[next]]));
                if let Some(old) = original {
                    let newkey = key([vertices[k], vertices[next]]);
                    if let Some(e) = m.edges.values_mut().find(|e| key(e.vertices) == newkey) {
                        e.seam = old.seam;
                        e.crease = old.crease;
                    }
                }
            }
            provenance.entry(f).or_insert(vec![*source_face]);
        }
    }
    if let Operation::ExtrudeProfile { face, .. } = operation
        && (source.game_attributes.uv1.contains_key(face)
            || source.game_attributes.colors.contains_key(face))
    {
        // Infer only this extrusion's chart seams, after inherited cap metadata.
        // A later edit must never repair or rewrite an unrelated component.
        let faces = roles.values().flatten().copied().collect();
        profile_extrude::mark_chart_seams(&mut m, &faces)?;
    }
    let mut face_recipes = vec![];
    for (&id, f) in &m.faces {
        let mut corners = vec![];
        for (&v, &uv) in f.vertices.iter().zip(&f.corner_uvs) {
            let source_corner = source.faces.iter().find_map(|(&fid, sf)| {
                sf.vertices
                    .iter()
                    .zip(&sf.corner_uvs)
                    .enumerate()
                    .find(|(_, (_, u))| u.map(f32::to_bits) == uv.map(f32::to_bits))
                    .map(|(k, _)| (fid, k))
            });
            corners.push(if let Some((face, k)) = source_corner {
                CornerRecipe::Source {
                    face,
                    corner: k as u32,
                    vertex: v,
                }
            } else {
                CornerRecipe::Explicit { vertex: v, uv }
            });
        }
        let construction = constructions
            .remove(&id)
            .unwrap_or(FaceConstruction::Corners);
        face_recipes.push(FaceRecipe {
            face: id,
            material: f.material,
            corners,
            construction,
        });
        if source.faces.contains_key(&id) {
            provenance.entry(id).or_insert(vec![id]);
        }
    }
    let positions = m
        .vertices
        .keys()
        .map(|v| {
            recipes
                .get(v)
                .cloned()
                .ok_or_else(|| invalid("missing geometry recipe"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let created_vertices = m
        .vertices
        .keys()
        .filter(|v| !source.vertices.contains_key(v))
        .copied()
        .collect::<Vec<_>>();
    let mut vertex_roles = BTreeMap::from([("created".to_string(), created_vertices)]);
    let mut boundary_keys = BTreeSet::new();
    if let Some(cap) = roles.get("cap") {
        let selected = cap.iter().copied().collect::<BTreeSet<_>>();
        if let Ok(boundary) = disk_boundary(&m, &selected) {
            for (f, k) in boundary {
                let ring = &m.faces[&f].vertices;
                boundary_keys.insert(key([ring[k], ring[(k + 1) % ring.len()]]));
            }
        }
        vertex_roles.insert(
            "cap".into(),
            cap.iter()
                .flat_map(|f| m.faces[f].vertices.iter().copied())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        );
    } else {
        let mut counts = BTreeMap::new();
        for f in m.faces.values() {
            for (a, b) in f.boundary_corner_pairs()? {
                *counts
                    .entry(key([f.vertices[a], f.vertices[b]]))
                    .or_insert(0usize) += 1;
            }
        }
        boundary_keys.extend(
            counts
                .into_iter()
                .filter(|(_, count)| *count == 1)
                .map(|(edge, _)| edge),
        );
    }
    let mut edge_roles = BTreeMap::from([(
        "boundary".into(),
        m.edges
            .iter()
            .filter(|(_, e)| boundary_keys.contains(&key(e.vertices)))
            .map(|(&id, _)| id)
            .collect(),
    )]);
    for (name, pairs) in named_edge_pairs {
        if name == "cut_edges" {
            vertex_roles.insert(
                "cut_vertices".into(),
                pairs
                    .iter()
                    .flatten()
                    .copied()
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect(),
            );
        }
        let ids = pairs
            .iter()
            .map(|pair| {
                m.edges
                    .iter()
                    .find(|(_, e)| key(e.vertices) == key(*pair))
                    .map(|(&id, _)| id)
                    .ok_or_else(|| invalid("named edge output missing from planned topology"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        edge_roles.insert(name, ids);
    }
    if matches!(operation, Operation::ExtrudeProfile { .. }) {
        for (face_role, edge_role) in [("top", "top_outer"), ("bottom", "bottom_outer")] {
            if let Some(ids) = roles.get(face_role) {
                let mut pairs = BTreeSet::new();
                for id in ids {
                    let f = &m.faces[id];
                    let range = f.ring_ranges()?[0].clone();
                    for i in range.clone() {
                        pairs.insert(key([
                            f.vertices[i],
                            f.vertices[if i + 1 == range.end {
                                range.start
                            } else {
                                i + 1
                            }],
                        ]));
                    }
                }
                edge_roles.insert(
                    edge_role.into(),
                    m.edges
                        .iter()
                        .filter(|(_, e)| pairs.contains(&key(e.vertices)))
                        .map(|(&id, _)| id)
                        .collect(),
                );
            }
        }
    }
    for &id in m.faces.keys() {
        provenance.entry(id).or_insert_with(Vec::new);
    }
    let result = OperationPlan {
        source: source.clone(),
        topology: m,
        positions,
        literal_positions: false,
        faces: face_recipes,
        output_roles: roles,
        vertex_roles,
        edge_roles,
        provenance,
    };
    // This private plan owns an unchanged clone of the source validated above.
    let evaluated = evaluate_with_validated_source(&result)?;
    if matches!(
        operation,
        Operation::BooleanSolid { .. } | Operation::AttributedBooleanSolid { .. }
    ) {
        solid_orientation::certify(&evaluated)?;
    }
    if let Operation::EdgeCollapse { edge } = operation {
        let endpoints = source.edges[edge].vertices;
        for (&face, old) in &source.faces {
            if !old.vertices.iter().any(|v| endpoints.contains(v)) {
                continue;
            }
            let Some(new) = evaluated.faces.get(&face) else {
                continue;
            };
            let normal = |mesh: &PolyMesh, face: &PolyFace| {
                let a = mesh.vertices[&face.vertices[0]];
                cross(
                    sub(mesh.vertices[&face.vertices[1]], a),
                    sub(mesh.vertices[&face.vertices[2]], a),
                )
            };
            if dot(normal(source, old), normal(&evaluated, new)) <= 0. {
                return Err(unsupported(
                    "collapse would invert or turn a surviving incident triangle by 90 degrees",
                ));
            }
        }
    }
    if let Some(output) = reference_output {
        *output = Some(evaluated);
    }
    Ok(result)
}
/// Independent CPU recipe oracle, used for planning checks and tests only.
pub fn evaluate_reference(plan: &OperationPlan) -> Result<PolyMesh, ModelError> {
    validate(&plan.source)?;
    evaluate_with_validated_source(plan)
}

fn evaluate_with_validated_source(plan: &OperationPlan) -> Result<PolyMesh, ModelError> {
    let position_ids = plan
        .positions
        .iter()
        .map(|r| r.vertex)
        .collect::<BTreeSet<_>>();
    if position_ids.len() != plan.positions.len()
        || position_ids != plan.topology.vertices.keys().copied().collect()
    {
        return Err(invalid(
            "position recipes must cover every output vertex exactly once",
        ));
    }
    let face_ids = plan.faces.iter().map(|r| r.face).collect::<BTreeSet<_>>();
    if face_ids.len() != plan.faces.len()
        || face_ids != plan.topology.faces.keys().copied().collect()
    {
        return Err(invalid(
            "face recipes must cover every output face exactly once",
        ));
    }
    let mut m = plan.topology.clone();
    m.vertices.clear();
    m.faces.clear();
    for r in &plan.positions {
        if r.terms.len() > 64 {
            return Err(unsupported("position recipe term budget"));
        }
        if r.matrix
            .iter()
            .flatten()
            .chain(&r.offset)
            .any(|v| !v.is_finite())
            || r.terms.iter().any(|t| !t.weight.is_finite())
        {
            return Err(invalid("nonfinite position recipe coefficients"));
        }
        if plan.literal_positions {
            if !r.is_literal() {
                return Err(invalid(
                    "literal positions require finite offsets and unmodified constant recipes",
                ));
            }
            m.vertices.insert(r.vertex, r.offset);
            continue;
        }
        let mut p = [0f32; 3];
        for term in &r.terms {
            let input = plan
                .source
                .vertices
                .get(&term.source)
                .ok_or_else(|| invalid("missing position source"))?;
            for k in 0..3 {
                p[k] += input[k] * term.weight;
            }
        }
        let out = std::array::from_fn(|k| {
            let xy = r.matrix[k][0] * p[0] + r.matrix[k][1] * p[1];
            let xyz = xy + r.matrix[k][2] * p[2];
            xyz + r.offset[k]
        });
        m.vertices.insert(r.vertex, out);
    }
    for r in &plan.faces {
        let expected = &plan.topology.faces[&r.face];
        if expected.ring_ranges().is_err() || r.corners.len() != expected.vertices.len() {
            return Err(invalid("face recipe corner count mismatch"));
        }
        let (vertices, uvs) = match &r.construction {
            FaceConstruction::Corners => {
                let mut vertices = vec![];
                let mut uv = vec![];
                for c in &r.corners {
                    match c {
                        CornerRecipe::Source {
                            face,
                            corner,
                            vertex,
                        } => {
                            let sf = plan
                                .source
                                .faces
                                .get(face)
                                .ok_or_else(|| invalid("missing corner source"))?;
                            vertices.push(*vertex);
                            uv.push(
                                *sf.corner_uvs
                                    .get(*corner as usize)
                                    .ok_or_else(|| invalid("corner source range"))?,
                            );
                        }
                        CornerRecipe::Explicit { vertex, uv: u } => {
                            vertices.push(*vertex);
                            uv.push(*u);
                        }
                    }
                }
                (vertices, uv)
            }
            FaceConstruction::CapFromFace {
                source_face,
                vertices,
            } => (
                vertices.clone(),
                plan.source
                    .faces
                    .get(source_face)
                    .ok_or_else(|| invalid("missing cap source"))?
                    .corner_uvs
                    .clone(),
            ),
            FaceConstruction::SideFromEdge {
                source_face,
                source_corner,
                top_a,
                top_b,
            } => {
                let sf = plan
                    .source
                    .faces
                    .get(source_face)
                    .ok_or_else(|| invalid("missing wall source"))?;
                let k = *source_corner as usize;
                if k >= sf.vertices.len() {
                    return Err(invalid("wall corner range"));
                }
                (
                    vec![
                        sf.vertices[k],
                        sf.vertices[(k + 1) % sf.vertices.len()],
                        *top_b,
                        *top_a,
                    ],
                    vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                )
            }
        };
        if vertices != expected.vertices
            || r.material != expected.material
            || uvs.len() != expected.corner_uvs.len()
            || uvs
                .iter()
                .zip(&expected.corner_uvs)
                .any(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits))
        {
            return Err(invalid(
                "constructed face differs from planned IDs, corners, or material",
            ));
        }
        if vertices.iter().any(|v| !position_ids.contains(v)) {
            return Err(invalid("face recipe references missing output vertex"));
        }
        m.faces.insert(
            r.face,
            PolyFace {
                quad_diagonal: expected.quad_diagonal,
                shading: expected.shading,
                vertices,
                corner_uvs: uvs,
                material: r.material,
                hole_starts: expected.hole_starts.clone(),
                hole_names: expected.hole_names.clone(),
            },
        );
    }
    validate(&m)?;
    Ok(m)
}

// Preserve the established division arithmetic for well-scaled directions.
// Only squared norms which overflow, underflow or become subnormal need scaling.
fn normal_query_direction(direction: [f64; 3]) -> Option<[f64; 3]> {
    if direction.iter().any(|value| !value.is_finite()) {
        return None;
    }
    let squared = dot(direction, direction);
    if squared.is_normal() {
        let length = squared.sqrt();
        return Some(direction.map(|value| value / length));
    }
    let scale = direction.iter().map(|value| value.abs()).fold(0., f64::max);
    if scale == 0. {
        return None;
    }
    // A power-of-two divisor rescales finite binary inputs exactly. Using the
    // largest component itself would introduce an extra rounding step and can
    // move an inclusive angular threshold by one ULP under dyadic rescaling.
    let exponent = scale.to_bits() & 0x7ff0_0000_0000_0000;
    let scale = if exponent == 0 {
        f64::MIN_POSITIVE
    } else {
        f64::from_bits(exponent)
    };
    let scaled = direction.map(|value| value / scale);
    let length = dot(scaled, scaled).sqrt();
    Some(scaled.map(|value| value / length))
}

/// Deterministic metadata query over validated logical face normals. This does
/// not execute geometry; documents can persist the query instead of resolved IDs.
pub fn select_normal(
    m: &PolyMesh,
    direction: [f64; 3],
    min_dot: f64,
) -> Result<Vec<FaceId>, ModelError> {
    let direction = normal_query_direction(direction);
    if direction.is_none() || !min_dot.is_finite() || !(-1.0..=1.0).contains(&min_dot) {
        return Err(invalid(
            "normal query requires finite nonzero direction and min_dot in [-1,1]",
        ));
    }
    validate(m)?;
    let direction = direction.expect("validated finite nonzero query direction");
    let mut selected = vec![];
    for (&id, f) in &m.faces {
        let origin = m.vertices[&f.vertices[0]];
        let mut normal = [0.; 3];
        let outer = f.ring_ranges()?[0].clone();
        for pair in f.vertices[outer.start + 1..outer.end].windows(2) {
            let contribution = cross(
                sub(m.vertices[&pair[0]], origin),
                sub(m.vertices[&pair[1]], origin),
            );
            for k in 0..3 {
                normal[k] += contribution[k];
            }
        }
        let length = dot(normal, normal).sqrt();
        if dot(normal.map(|x| x / length), direction) >= min_dot {
            selected.push(id);
        }
    }
    Ok(selected)
}
/// Descriptive alias for callers outside the document command protocol.
pub fn select_faces_by_normal(
    m: &PolyMesh,
    direction: [f64; 3],
    min_dot: f64,
) -> Result<Vec<FaceId>, ModelError> {
    select_normal(m, direction, min_dot)
}

#[cfg(test)]
mod normal_query_scaling_tests {
    use super::*;
    #[test]
    fn normal_query_well_scaled_direction_bits_match_established_arithmetic() {
        for direction in [
            [0., 0., 1.],
            [3., -4., 12.],
            [0.1, -7., 2.],
            [1e-100, -1e-100, 0.],
            [1e100, 1e100, 1e100],
            [f64::MIN_POSITIVE.sqrt(), 0., 0.],
        ] {
            let squared = dot(direction, direction);
            assert!(squared.is_normal());
            let expected = direction.map(|value| value / squared.sqrt());
            assert_eq!(
                normal_query_direction(direction).unwrap().map(f64::to_bits),
                expected.map(f64::to_bits)
            );
        }
    }
    #[test]
    fn normal_query_scaled_direction_does_not_use_inaccurate_subnormal_squared_norm() {
        let expected = [1., 1., 0.].map(|value| value / 2_f64.sqrt());
        let subnormal_squared = dot([1e-160, 1e-160, 0.], [1e-160, 1e-160, 0.]);
        assert!(subnormal_squared.is_subnormal());
        for value in [f64::from_bits(1), 1e-300, 1e-160, 1e300, f64::MAX] {
            let actual = normal_query_direction([value, value, 0.]).unwrap();
            // Non-dyadic magnitudes can round the scaled squared norm by one
            // ULP; exact threshold invariance is covered for dyadic rescaling.
            for (actual, expected) in actual.into_iter().zip(expected) {
                assert!(actual.to_bits().abs_diff(expected.to_bits()) <= 1);
            }
        }
        for direction in [
            [0.; 3],
            [-0.; 3],
            [f64::NAN, 0., 1.],
            [0., f64::INFINITY, 1.],
        ] {
            assert!(normal_query_direction(direction).is_none());
        }
    }
}

#[cfg(test)]
mod simple_face_boundary_tests {
    use super::simple_face_boundary;

    #[test]
    fn matches_oriented_edge_counts_for_all_triangle_and_quad_index_sequences() {
        for corners in [3usize, 4] {
            let count = 3 * (corners - 2);
            for mut code in 0..corners.pow(count as u32) {
                let mut triangles = Vec::new();
                let mut directed = [[0u8; 4]; 4];
                for _ in 0..corners - 2 {
                    let t: [usize; 3] = std::array::from_fn(|_| {
                        let v = code % corners;
                        code /= corners;
                        v
                    });
                    for i in 0..3 {
                        directed[t[i]][t[(i + 1) % 3]] += 1;
                    }
                    triangles.push(t);
                }
                let valid = (0..corners).all(|a| {
                    (0..corners).all(|b| {
                        let edges = directed[a][b];
                        if a == b || a == (b + 1) % corners {
                            edges == 0
                        } else if b == (a + 1) % corners {
                            edges == 1
                        } else {
                            edges == directed[b][a] && edges <= 1
                        }
                    })
                });
                assert_eq!(
                    simple_face_boundary(corners, &triangles),
                    valid,
                    "{triangles:?}"
                );
            }
        }
    }
}
