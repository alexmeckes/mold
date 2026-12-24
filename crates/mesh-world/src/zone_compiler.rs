//! Declarative Zone / Biome Compiler (`compile_zone`):
//!
//! Compiles a JSON-serializable [`ZoneManifest`] into a validated, Kiln-ready `MOLDPAK1` binary
//! archive (`MOLDPAK_FLAG_INDEXED | MOLDPAK_FLAG_WORLD_PHYSICS_NAV` + optional
//! `MOLDPAK_FLAG_COMPRESSED_TEXTURES`) containing:
//! - Deterministically carved terrain heightfield (roads, building foundations, terraced cliffs,
//!   and cave/barrow openings) baked into both the visual terrain mesh and static [`TrimeshBvh`].
//! - Modular architectural structures sharing 1 single trim-sheet material slot (via
//!   [`crate::game::trim_sheet::unwrap_to_trim_sheet`]) with automatic socket-to-socket snapping.
//! - Seeded foliage/rock scatter with procedural wind `COLOR_0` vertex colors.
//! - Baked Recast-style [`NavMesh`] with explicit [`OffMeshLink`]s, optional chunk HLOD, and
//!   optional octahedral impostor atlases.
//! - Built-in Stage-A spatial validation ([`ZoneValidationReport`]): `NavMesh` reachability from
//!   `entry_anchor` to every POI/spawner/portal plus `TrimeshBvh::raycast` landmark sightlines.

use crate::terrain::{CompiledTerrainField, RoadSplineSpec, TerrainSpec, compile_terrain};
use crate::trim_sheet::{TrimSheetSpec, auto_assign_architectural_bands, unwrap_to_trim_sheet};
use mesh_model::game::export::{EmbeddedTextures, Material};
use mesh_model::game::synth::{
    MaterialPreset, MaterialSynthOptions, TopCoatKind, apply_synthesized_maps_to_material,
    synthesize_pbr_material,
};
use mesh_model::game::world_kit::{ModularKitOptions, ModularPieceKind, build_modular_kit};
use mesh_model::moldpack::{
    MoldPack, MoldPackBuilder, PackAsset, PackCompressedTexture, PackMesh, PackScene,
    PackSceneInstance, PackSubMesh, PackTexture, WorldPhysicsNav, pack_asset_from_mesh,
};
use mesh_model::world_compiler::{
    HlodOptions, ImpostorOptions, NavMeshBakeOptions, bake_chunk_hlod, bake_navmesh,
    bake_octahedral_impostor, bake_trimesh_bvh,
};
use mesh_model::{
    FaceShading, ModelError, PolyMesh, VertexId, add_face, add_vertex, rebuild_edges,
    rebuild_edges_with_boundary,
};
use mold_runtime::{Frame, NavMesh, NavPathScratch, OffMeshLink, TrimeshBvh};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

#[inline]
fn invalid(s: impl Into<String>) -> ModelError {
    ModelError::Invalid(s.into())
}

// ============================================================================
// Declarative Zone Manifest Schema
// ============================================================================

/// Road spline carved smoothly into the terrain heightfield and static BVH.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainRoadSpec {
    pub name: String,
    pub points: Vec<[f32; 2]>,
    #[serde(default = "default_road_width")]
    pub width: f32,
    #[serde(default = "default_road_depth")]
    pub depth: f32,
    #[serde(default = "default_road_falloff")]
    pub bank_falloff: f32,
}

fn default_road_width() -> f32 {
    2.4
}
fn default_road_depth() -> f32 {
    0.25
}
fn default_road_falloff() -> f32 {
    1.2
}

/// Flattened rectangular architectural pad carved into the terrain heightfield.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainFoundationSpec {
    pub name: String,
    pub center: [f32; 2],
    pub half_extents: [f32; 2],
    pub elevation: f32,
    #[serde(default = "default_blend_radius")]
    pub blend_radius: f32,
}

fn default_blend_radius() -> f32 {
    1.5
}

/// Concentric terraced cliff/hill quantization around a world XY center.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainTerraceSpec {
    pub name: String,
    pub center: [f32; 2],
    pub radius: f32,
    #[serde(default = "default_step_height")]
    pub step_height: f32,
    #[serde(default = "default_terrace_steps")]
    pub steps: u32,
    #[serde(default = "default_blend_radius")]
    pub blend_radius: f32,
}

fn default_step_height() -> f32 {
    0.6
}
fn default_terrace_steps() -> u32 {
    3
}

/// Recessed cave or barrow entrance depression carved into the terrain with a sloped rim.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TerrainOpeningSpec {
    pub name: String,
    pub center: [f32; 2],
    pub radius: f32,
    pub floor_elevation: f32,
    #[serde(default = "default_blend_radius")]
    pub rim_blend: f32,
}

/// Terrain heightfield + site-work carving configuration for a zone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ZoneTerrainSpec {
    pub width: f32,
    pub depth: f32,
    pub subdivisions_x: u32,
    pub subdivisions_y: u32,
    pub origin: [f32; 3],
    pub base_elevation: f32,
    pub height_scale: f32,
    pub noise_seed: u64,
    pub material_preset: MaterialPreset,
    pub texture_resolution: u32,
    pub roads: Vec<TerrainRoadSpec>,
    pub foundations: Vec<TerrainFoundationSpec>,
    pub terraces: Vec<TerrainTerraceSpec>,
    pub openings: Vec<TerrainOpeningSpec>,
}

impl Default for ZoneTerrainSpec {
    fn default() -> Self {
        Self {
            width: 24.0,
            depth: 24.0,
            subdivisions_x: 24,
            subdivisions_y: 24,
            origin: [0.0, 0.0, 0.0],
            base_elevation: 0.0,
            height_scale: 0.85,
            noise_seed: 42,
            material_preset: MaterialPreset::WeatheredStone,
            texture_resolution: 64,
            roads: Vec::new(),
            foundations: Vec::new(),
            terraces: Vec::new(),
            openings: Vec::new(),
        }
    }
}

/// Shared modular kit sizing and trim-sheet PBR synthesis settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ZoneModularKitSpec {
    pub grid_size: f32,
    pub wall_height: f32,
    pub wall_thickness: f32,
    pub material_preset: MaterialPreset,
    pub top_coat: Option<TopCoatKind>,
    pub texture_resolution: u32,
}

impl Default for ZoneModularKitSpec {
    fn default() -> Self {
        Self {
            grid_size: 2.0,
            wall_height: 3.0,
            wall_thickness: 0.35,
            material_preset: MaterialPreset::WeatheredStone,
            top_coat: Some(TopCoatKind::Moss),
            texture_resolution: 64,
        }
    }
}

/// Socket-to-socket auto-snapping directive aligning `self_socket` flush against `target_socket`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SocketSnapSpec {
    /// Earlier placement `id` in `ZoneManifest::structures` to snap against.
    pub target_id: String,
    /// Socket name on the target piece (`west`, `east`, `north`, `south`, `doorway_in`, `doorway_out`, `top`, `bottom`).
    pub target_socket: String,
    /// Socket name on this piece that mates flush opposite `target_socket`.
    pub self_socket: String,
    /// Optional fine local offset `[dx, dy, dz]` in the target piece's yaw frame.
    #[serde(default)]
    pub offset: [f32; 3],
}

/// Modular architectural structure placement inside a zone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZoneStructurePlacement {
    pub id: String,
    pub piece: ModularPieceKind,
    #[serde(default)]
    pub position: [f32; 3],
    #[serde(default)]
    pub yaw_deg: f32,
    #[serde(default = "default_true")]
    pub ground_to_terrain: bool,
    #[serde(default)]
    pub snap_to: Option<SocketSnapSpec>,
}

fn default_true() -> bool {
    true
}

/// Procedural scatter prop archetype generated by the zone compiler.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ScatterPropKind {
    PineTree,
    RockBoulder,
    FoliageTuft,
    RuinedPillar,
    BotanicalPine,
    GnarledOak,
    Deadwood,
    Shrub,
    GrassClump,
}

impl ScatterPropKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PineTree => "pine_tree",
            Self::RockBoulder => "rock_boulder",
            Self::FoliageTuft => "foliage_tuft",
            Self::RuinedPillar => "ruined_pillar",
            Self::BotanicalPine => "botanical_pine",
            Self::GnarledOak => "gnarled_oak",
            Self::Deadwood => "deadwood",
            Self::Shrub => "shrub",
            Self::GrassClump => "grass_clump",
        }
    }

    pub fn foliage_species(self) -> Option<mesh_model::game::foliage::FoliageSpecies> {
        use mesh_model::game::foliage::FoliageSpecies;
        match self {
            Self::BotanicalPine => Some(FoliageSpecies::PineTree),
            Self::GnarledOak => Some(FoliageSpecies::GnarledOak),
            Self::Deadwood => Some(FoliageSpecies::Deadwood),
            Self::Shrub => Some(FoliageSpecies::Shrub),
            Self::GrassClump => Some(FoliageSpecies::GrassClump),
            _ => None,
        }
    }
}

/// Seeded foliage/rock scatter layer with road/foundation avoidance and wind vertex colors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZoneScatterSpec {
    pub name: String,
    pub kind: ScatterPropKind,
    pub count: usize,
    #[serde(default = "default_scatter_seed")]
    pub seed: u64,
    pub min_xy: [f32; 2],
    pub max_xy: [f32; 2],
    #[serde(default = "default_min_spacing")]
    pub min_spacing: f32,
    #[serde(default = "default_scale_range")]
    pub scale_range: [f32; 2],
    #[serde(default = "default_scatter_max_slope")]
    pub max_slope_deg: f32,
    #[serde(default = "default_true")]
    pub avoid_roads: bool,
    #[serde(default = "default_true")]
    pub wind_vertex_colors: bool,
}

fn default_scatter_seed() -> u64 {
    101
}
fn default_min_spacing() -> f32 {
    1.5
}
fn default_scale_range() -> [f32; 2] {
    [0.85, 1.25]
}
fn default_scatter_max_slope() -> f32 {
    35.0
}

/// Explicit off-mesh navigation link (stairs, ladder, ledge jump, zone portal).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZoneOffMeshLinkSpec {
    pub name: String,
    pub start: [f32; 3],
    pub end: [f32; 3],
    #[serde(default = "default_link_radius")]
    pub radius: f32,
    #[serde(default = "default_true")]
    pub bidirectional: bool,
    #[serde(default = "default_cost_mult")]
    pub cost_multiplier: f32,
    #[serde(default = "default_link_flags")]
    pub flags: u16,
}

fn default_link_radius() -> f32 {
    0.5
}
fn default_cost_mult() -> f32 {
    1.0
}
fn default_link_flags() -> u16 {
    1
}

/// Point-of-interest reachability check in Stage-A zone validation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZonePoiSpec {
    pub name: String,
    #[serde(default = "default_poi_kind")]
    pub kind: String,
    pub position: [f32; 3],
    #[serde(default = "default_true")]
    pub require_reachable: bool,
}

fn default_poi_kind() -> String {
    "spawner".to_owned()
}

/// Landmark line-of-sight verification ray in Stage-A zone validation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ZoneSightlineSpec {
    pub name: String,
    pub from: [f32; 3],
    pub to: [f32; 3],
    #[serde(default = "default_eye_height")]
    pub eye_height: f32,
    #[serde(default = "default_true")]
    pub must_be_clear: bool,
}

fn default_eye_height() -> f32 {
    1.6
}

/// Stage-A spatial validation contract baked into the zone compile pipeline.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ZoneValidationSpec {
    pub entry_anchor: [f32; 3],
    pub points_of_interest: Vec<ZonePoiSpec>,
    pub sightlines: Vec<ZoneSightlineSpec>,
}

/// Top-level declarative Zone / Biome Manifest compiled by [`compile_zone`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ZoneManifest {
    pub name: String,
    pub seed: u64,
    pub terrain: ZoneTerrainSpec,
    /// Optional chunked FBM + ridged-noise heightfield terrain spec (`v0.4.0`).
    /// When `Some`, supersedes `terrain` with crack-free streaming chunks, grade-clamped
    /// Catmull-Rom spline roads, triplanar cliff-rock tagging, and an embedded 4-channel RGBA splatmap.
    #[serde(default)]
    pub heightfield_terrain: Option<TerrainSpec>,
    /// Optional Catmull-Rom spline roads/rivers carved into `heightfield_terrain`.
    #[serde(default)]
    pub road_splines: Vec<RoadSplineSpec>,
    pub trim_sheet: TrimSheetSpec,
    pub modular_kit: ZoneModularKitSpec,
    pub structures: Vec<ZoneStructurePlacement>,
    pub scatter: Vec<ZoneScatterSpec>,
    pub off_mesh_links: Vec<ZoneOffMeshLinkSpec>,
    pub navmesh: NavMeshBakeOptions,
    pub hlod: Option<HlodOptions>,
    pub impostor: Option<ImpostorOptions>,
    pub compress_textures_ktx2: bool,
    pub validation: ZoneValidationSpec,
}

impl Default for ZoneManifest {
    fn default() -> Self {
        Self {
            name: "default_zone".to_owned(),
            seed: 42,
            terrain: ZoneTerrainSpec::default(),
            heightfield_terrain: None,
            road_splines: Vec::new(),
            trim_sheet: TrimSheetSpec::medieval_stone_kit(),
            modular_kit: ZoneModularKitSpec::default(),
            structures: Vec::new(),
            scatter: Vec::new(),
            off_mesh_links: Vec::new(),
            navmesh: NavMeshBakeOptions {
                cell_size: 0.5,
                cell_height: 0.15,
                agent_height: 1.8,
                agent_radius: 0.35,
                max_climb: 0.55,
                max_slope_deg: 48.0,
                min_region_area: 2,
                max_verts_per_poly: 6,
                chunk_id: 0,
            },
            hlod: Some(HlodOptions {
                target_triangles: 256,
                weld_epsilon: 1e-3,
            }),
            impostor: Some(ImpostorOptions {
                grid_size: 4,
                tile_size: 16,
                hemisphere: true,
                base_color: [0.35, 0.50, 0.30],
            }),
            compress_textures_ktx2: true,
            validation: ZoneValidationSpec::default(),
        }
    }
}

impl ZoneManifest {
    /// Realistic frontier outpost sample inspired by Primitive's *Ribstone Reach*:
    /// carved dirt road, flattened stone outpost foundation, terraced ridge, barrow opening,
    /// socket-snapped wall + archway + wall + pillar courtyard, seeded pines/boulders with wind
    /// vertex colors, off-mesh portal link, HLOD, octahedral impostor, KTX2 compression, and
    /// passing Stage-A NavMesh reachability + sightline validation.
    pub fn ribstone_reach_sample() -> Self {
        Self {
            name: "ribstone_reach".to_owned(),
            seed: 1337,
            terrain: ZoneTerrainSpec {
                width: 24.0,
                depth: 24.0,
                subdivisions_x: 24,
                subdivisions_y: 24,
                origin: [0.0, 0.0, 0.0],
                base_elevation: 0.0,
                height_scale: 0.6,
                noise_seed: 1337,
                material_preset: MaterialPreset::WeatheredStone,
                texture_resolution: 64,
                roads: vec![TerrainRoadSpec {
                    name: "frontier_road".to_owned(),
                    points: vec![[-9.0, -8.0], [-4.0, -4.0], [0.0, 0.0], [0.0, 8.0]],
                    width: 2.6,
                    depth: 0.2,
                    bank_falloff: 1.4,
                }],
                foundations: vec![TerrainFoundationSpec {
                    name: "outpost_courtyard".to_owned(),
                    center: [0.0, 2.0],
                    half_extents: [5.5, 4.5],
                    elevation: 0.0,
                    blend_radius: 1.5,
                }],
                terraces: vec![TerrainTerraceSpec {
                    name: "north_ridge".to_owned(),
                    center: [7.5, 7.5],
                    radius: 4.5,
                    step_height: 0.45,
                    steps: 3,
                    blend_radius: 1.2,
                }],
                openings: vec![TerrainOpeningSpec {
                    name: "barrow_hollow".to_owned(),
                    center: [-7.5, 6.5],
                    radius: 2.5,
                    floor_elevation: -0.5,
                    rim_blend: 1.5,
                }],
            },
            heightfield_terrain: None,
            road_splines: Vec::new(),
            trim_sheet: TrimSheetSpec::medieval_stone_kit(),
            modular_kit: ZoneModularKitSpec {
                grid_size: 2.4,
                wall_height: 3.0,
                wall_thickness: 0.4,
                material_preset: MaterialPreset::WeatheredStone,
                top_coat: Some(TopCoatKind::Moss),
                texture_resolution: 64,
            },
            structures: vec![
                ZoneStructurePlacement {
                    id: "gate_arch".to_owned(),
                    piece: ModularPieceKind::Archway,
                    position: [0.0, 0.0, 0.0],
                    yaw_deg: 0.0,
                    ground_to_terrain: true,
                    snap_to: None,
                },
                ZoneStructurePlacement {
                    id: "west_wall".to_owned(),
                    piece: ModularPieceKind::Wall,
                    position: [0.0, 0.0, 0.0],
                    yaw_deg: 0.0,
                    ground_to_terrain: true,
                    snap_to: Some(SocketSnapSpec {
                        target_id: "gate_arch".to_owned(),
                        target_socket: "west".to_owned(),
                        self_socket: "east".to_owned(),
                        offset: [0.0, 0.0, 0.0],
                    }),
                },
                ZoneStructurePlacement {
                    id: "east_wall".to_owned(),
                    piece: ModularPieceKind::Wall,
                    position: [0.0, 0.0, 0.0],
                    yaw_deg: 0.0,
                    ground_to_terrain: true,
                    snap_to: Some(SocketSnapSpec {
                        target_id: "gate_arch".to_owned(),
                        target_socket: "east".to_owned(),
                        self_socket: "west".to_owned(),
                        offset: [0.0, 0.0, 0.0],
                    }),
                },
                ZoneStructurePlacement {
                    id: "courtyard_pillar".to_owned(),
                    piece: ModularPieceKind::Pillar,
                    position: [-3.2, 4.2, 0.0],
                    yaw_deg: 0.0,
                    ground_to_terrain: true,
                    snap_to: None,
                },
            ],
            scatter: vec![
                ZoneScatterSpec {
                    name: "frontier_pines".to_owned(),
                    kind: ScatterPropKind::PineTree,
                    count: 8,
                    seed: 2026,
                    min_xy: [-10.0, -10.0],
                    max_xy: [10.0, 10.0],
                    min_spacing: 2.2,
                    scale_range: [0.9, 1.3],
                    max_slope_deg: 35.0,
                    avoid_roads: true,
                    wind_vertex_colors: true,
                },
                ZoneScatterSpec {
                    name: "moss_boulders".to_owned(),
                    kind: ScatterPropKind::RockBoulder,
                    count: 6,
                    seed: 4096,
                    min_xy: [-10.0, -10.0],
                    max_xy: [10.0, 10.0],
                    min_spacing: 2.0,
                    scale_range: [0.7, 1.2],
                    max_slope_deg: 40.0,
                    avoid_roads: true,
                    wind_vertex_colors: false,
                },
            ],
            off_mesh_links: vec![ZoneOffMeshLinkSpec {
                name: "barrow_descent".to_owned(),
                start: [-5.5, 4.5, 0.0],
                end: [-7.5, 6.5, -0.5],
                radius: 0.6,
                bidirectional: true,
                cost_multiplier: 1.2,
                flags: 1,
            }],
            navmesh: NavMeshBakeOptions {
                cell_size: 0.5,
                cell_height: 0.15,
                agent_height: 1.8,
                agent_radius: 0.35,
                max_climb: 0.6,
                max_slope_deg: 50.0,
                min_region_area: 2,
                max_verts_per_poly: 6,
                chunk_id: 0,
            },
            hlod: Some(HlodOptions {
                target_triangles: 192,
                weld_epsilon: 1e-3,
            }),
            impostor: Some(ImpostorOptions {
                grid_size: 4,
                tile_size: 16,
                hemisphere: true,
                base_color: [0.28, 0.44, 0.25],
            }),
            compress_textures_ktx2: true,
            validation: ZoneValidationSpec {
                entry_anchor: [0.0, -5.0, 0.0],
                points_of_interest: vec![
                    ZonePoiSpec {
                        name: "courtyard_shrine".to_owned(),
                        kind: "quest".to_owned(),
                        position: [0.0, 4.0, 0.0],
                        require_reachable: true,
                    },
                    ZonePoiSpec {
                        name: "barrow_portal".to_owned(),
                        kind: "portal".to_owned(),
                        position: [-7.5, 6.5, -0.5],
                        require_reachable: true,
                    },
                ],
                sightlines: vec![ZoneSightlineSpec {
                    name: "entry_through_gate_to_shrine".to_owned(),
                    from: [0.0, -5.0, 0.0],
                    to: [0.0, 4.0, 0.0],
                    eye_height: 1.4,
                    must_be_clear: true,
                }],
            },
        }
    }
}

// ============================================================================
// Validation & Compile Reports
// ============================================================================

/// Result of one Stage-A `NavMesh` reachability probe.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ZonePoiCheck {
    pub name: String,
    pub kind: String,
    pub position: [f32; 3],
    pub require_reachable: bool,
    pub reachable: bool,
    pub waypoint_count: usize,
    pub path_length: f32,
}

/// Result of one Stage-A `TrimeshBvh::raycast` landmark sightline check.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ZoneSightlineCheck {
    pub name: String,
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub expected_clear: bool,
    pub clear: bool,
    pub hit_distance: Option<f32>,
    pub passed: bool,
}

/// Built-in Stage-A spatial validation report for a compiled zone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ZoneValidationReport {
    pub passed: bool,
    pub entry_anchor: [f32; 3],
    pub poi_checks: Vec<ZonePoiCheck>,
    pub sightline_checks: Vec<ZoneSightlineCheck>,
    pub errors: Vec<String>,
}

/// Resolved world transform of a modular structure placement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ResolvedStructureTransform {
    pub id: String,
    pub piece: ModularPieceKind,
    pub translation: [f32; 3],
    pub yaw_deg: f32,
    pub snapped_to: Option<String>,
}

/// Deterministic summary emitted by [`compile_zone`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ZoneCompileReport {
    pub zone_name: String,
    pub pack_bytes_len: usize,
    pub pack_flags: u32,
    pub asset_count: usize,
    pub scene_instance_count: usize,
    pub terrain_vertices: usize,
    pub terrain_triangles: usize,
    #[serde(default)]
    pub terrain_chunk_count: usize,
    #[serde(default)]
    pub terrain_road_count: usize,
    #[serde(default)]
    pub terrain_cliff_faces: usize,
    #[serde(default)]
    pub terrain_max_road_slope_deg: f32,
    #[serde(default)]
    pub terrain_splatmap_resolution: Option<u32>,
    #[serde(default)]
    pub terrain_splatmap_bytes: usize,
    pub bvh_triangles: usize,
    pub navmesh_polys: usize,
    pub navmesh_portals: usize,
    pub off_mesh_link_count: usize,
    pub hlod_triangles: Option<usize>,
    pub impostor_atlas_size: Option<[u32; 2]>,
    pub compressed_texture_count: usize,
    pub trim_sheet_material_slots: BTreeSet<u32>,
    pub resolved_structures: Vec<ResolvedStructureTransform>,
    pub scatter_instances: usize,
    pub validation: ZoneValidationReport,
}

/// Complete output of [`compile_zone`].
#[derive(Clone, Debug)]
pub struct CompiledZone {
    pub pack_bytes: Vec<u8>,
    pub pack: MoldPack,
    pub world_data: WorldPhysicsNav,
    pub compressed_textures: Vec<PackCompressedTexture>,
    pub preview_mesh: PolyMesh,
    pub report: ZoneCompileReport,
}

// ============================================================================
// Deterministic Terrain Heightfield + Carving
// ============================================================================

#[inline]
fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline]
fn rand_unit(state: &mut u64) -> f64 {
    *state = splitmix64(*state);
    ((*state >> 11) as f64) / ((1u64 << 53) as f64)
}

#[inline]
fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let d = e1 - e0;
    if d.abs() <= 1e-12 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / d).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn value_noise2(x: f64, y: f64, seed: u64) -> f64 {
    let hash2 = |ix: i32, iy: i32| -> f64 {
        let k = (ix as i64 as u64).wrapping_mul(0x9E37_79B1_85EB_CA87)
            ^ (iy as i64 as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
            ^ seed;
        ((splitmix64(k) >> 11) as f64) / ((1u64 << 53) as f64)
    };
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - f64::from(ix);
    let fy = y - f64::from(iy);
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let n00 = hash2(ix, iy);
    let n10 = hash2(ix.wrapping_add(1), iy);
    let n01 = hash2(ix, iy.wrapping_add(1));
    let n11 = hash2(ix.wrapping_add(1), iy.wrapping_add(1));
    let a = n00 + (n10 - n00) * ux;
    let b = n01 + (n11 - n01) * ux;
    a + (b - a) * uy
}

fn fbm2(x: f64, y: f64, seed: u64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut freq = 0.11;
    let mut norm = 0.0;
    for oct in 0..4u64 {
        sum += amp * (value_noise2(x * freq, y * freq, seed.wrapping_add(oct * 1013)) * 2.0 - 1.0);
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    if norm > 0.0 { sum / norm } else { 0.0 }
}

fn dist_to_polyline_2d(px: f64, py: f64, pts: &[[f32; 2]]) -> f64 {
    if pts.len() < 2 {
        return f64::INFINITY;
    }
    let mut best_sq = f64::INFINITY;
    for seg in pts.windows(2) {
        let ax = f64::from(seg[0][0]);
        let ay = f64::from(seg[0][1]);
        let bx = f64::from(seg[1][0]);
        let by = f64::from(seg[1][1]);
        let dx = bx - ax;
        let dy = by - ay;
        let len_sq = dx * dx + dy * dy;
        let t = if len_sq > 1e-12 {
            (((px - ax) * dx + (py - ay) * dy) / len_sq).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let cx = ax + dx * t;
        let cy = ay + dy * t;
        let d2 = (px - cx) * (px - cx) + (py - cy) * (py - cy);
        if d2 < best_sq {
            best_sq = d2;
        }
    }
    best_sq.sqrt()
}

/// Evaluate the deterministic carved terrain height and road/foundation mask at world `(wx, wy)`.
fn eval_carved_terrain(spec: &ZoneTerrainSpec, wx: f64, wy: f64) -> (f64, f32) {
    let mut z = f64::from(spec.base_elevation)
        + f64::from(spec.height_scale) * fbm2(wx, wy, spec.noise_seed);
    let mut road_mask = 0.0f32;

    // 1. Terraced cliffs/hills
    for terrace in &spec.terraces {
        if terrace.radius <= 1e-4 || terrace.step_height <= 1e-4 || terrace.steps == 0 {
            continue;
        }
        let dx = wx - f64::from(terrace.center[0]);
        let dy = wy - f64::from(terrace.center[1]);
        let dist = (dx * dx + dy * dy).sqrt();
        let outer = f64::from(terrace.radius) + f64::from(terrace.blend_radius.max(0.0));
        if dist < outer {
            let weight = 1.0 - smoothstep(f64::from(terrace.radius), outer, dist);
            let radial_t = (1.0 - (dist / f64::from(terrace.radius)).clamp(0.0, 1.0))
                * f64::from(terrace.steps);
            let stepped = radial_t.floor() * f64::from(terrace.step_height);
            let target_z = f64::from(spec.base_elevation) + stepped;
            z += (target_z - z) * weight;
        }
    }

    // 2. Foundations (flattened rectangular architectural pads)
    for pad in &spec.foundations {
        let dx = (wx - f64::from(pad.center[0])).abs() - f64::from(pad.half_extents[0].max(0.0));
        let dy = (wy - f64::from(pad.center[1])).abs() - f64::from(pad.half_extents[1].max(0.0));
        let dist = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
        let blend = f64::from(pad.blend_radius.max(0.05));
        if dist < blend {
            let w = 1.0 - smoothstep(0.0, blend, dist);
            z += (f64::from(pad.elevation) - z) * w;
            road_mask = road_mask.max(w as f32);
        }
    }

    // 3. Carved roads (flattening + gentle depression along polyline)
    for road in &spec.roads {
        let half_w = 0.5 * f64::from(road.width.max(0.1));
        let falloff = f64::from(road.bank_falloff.max(0.1));
        let dist = dist_to_polyline_2d(wx, wy, &road.points);
        if dist < half_w + falloff {
            let w = 1.0 - smoothstep(half_w, half_w + falloff, dist);
            let road_target = f64::from(spec.base_elevation) - f64::from(road.depth);
            z += (road_target - z) * w;
            road_mask = road_mask.max(w as f32);
        }
    }

    // 4. Cave / barrow openings (recessed floor + sloped rim)
    for opening in &spec.openings {
        let dx = wx - f64::from(opening.center[0]);
        let dy = wy - f64::from(opening.center[1]);
        let dist = (dx * dx + dy * dy).sqrt();
        let r = f64::from(opening.radius.max(0.1));
        let rim = f64::from(opening.rim_blend.max(0.1));
        if dist < r + rim {
            let w = 1.0 - smoothstep(r * 0.55, r + rim, dist);
            z += (f64::from(opening.floor_elevation) - z) * w;
        }
    }

    (z, road_mask)
}

fn terrain_slope_deg(spec: &ZoneTerrainSpec, wx: f64, wy: f64) -> f32 {
    let eps = 0.25;
    let (zx1, _) = eval_carved_terrain(spec, wx + eps, wy);
    let (zx0, _) = eval_carved_terrain(spec, wx - eps, wy);
    let (zy1, _) = eval_carved_terrain(spec, wx, wy + eps);
    let (zy0, _) = eval_carved_terrain(spec, wx, wy - eps);
    let gx = (zx1 - zx0) / (2.0 * eps);
    let gy = (zy1 - zy0) / (2.0 * eps);
    let grad = (gx * gx + gy * gy).sqrt();
    grad.atan().to_degrees() as f32
}

fn build_carved_terrain_mesh(spec: &ZoneTerrainSpec) -> Result<PolyMesh, ModelError> {
    if !spec.width.is_finite() || !spec.depth.is_finite() || spec.width <= 0.5 || spec.depth <= 0.5
    {
        return Err(invalid("ZoneTerrainSpec width and depth must be > 0.5"));
    }
    let nx = spec.subdivisions_x.clamp(2, 128) as usize;
    let ny = spec.subdivisions_y.clamp(2, 128) as usize;
    let stride = nx + 1;
    let x0 = f64::from(spec.origin[0]) - 0.5 * f64::from(spec.width);
    let y0 = f64::from(spec.origin[1]) - 0.5 * f64::from(spec.depth);
    let z0 = f64::from(spec.origin[2]);
    let dx = f64::from(spec.width) / (nx as f64);
    let dy = f64::from(spec.depth) / (ny as f64);

    let mut mesh = PolyMesh::default();
    let mut vids = Vec::with_capacity((nx + 1) * (ny + 1));
    let mut colors = Vec::with_capacity((nx + 1) * (ny + 1));

    for iy in 0..=ny {
        for ix in 0..=nx {
            let wx = x0 + (ix as f64) * dx;
            let wy = y0 + (iy as f64) * dy;
            let (wz, road_mask) = eval_carved_terrain(spec, wx, wy);
            let slope = (terrain_slope_deg(spec, wx, wy) / 45.0).clamp(0.0, 1.0);
            let grass = (1.0 - slope).max(0.0) * (1.0 - road_mask);
            let rock = slope * (1.0 - road_mask);
            colors.push([grass, rock, road_mask, 1.0]);
            vids.push(add_vertex(
                &mut mesh,
                [wx as f32, wy as f32, (z0 + wz) as f32],
            )?);
        }
    }

    let inv_nx = 1.0 / (nx as f32);
    let inv_ny = 1.0 / (ny as f32);
    for iy in 0..ny {
        for ix in 0..nx {
            let a = iy * stride + ix;
            let b = a + 1;
            let c = a + stride + 1;
            let d = a + stride;
            let uv_of = |i: usize| -> [f32; 2] {
                [(i % stride) as f32 * inv_nx, (i / stride) as f32 * inv_ny]
            };
            for tri in [[a, b, c], [a, c, d]] {
                let fid = add_face(
                    &mut mesh,
                    tri.map(|i| vids[i]).to_vec(),
                    tri.map(uv_of).to_vec(),
                    0,
                )?;
                if let Some(f) = mesh.faces.get_mut(&fid) {
                    f.shading = FaceShading::Smooth;
                }
                mesh.game_attributes
                    .colors
                    .insert(fid, tri.map(|i| colors[i]).to_vec());
            }
        }
    }

    rebuild_edges_with_boundary(&mut mesh)?;
    Ok(mesh)
}

// ============================================================================
// Socket-to-Socket Modular Structure Snapping
// ============================================================================

#[derive(Clone, Copy, Debug)]
struct LocalSocket {
    pos: [f64; 3],
    dir: [f64; 3],
}

fn piece_socket(
    kind: ModularPieceKind,
    kit: &ZoneModularKitSpec,
    socket_name: &str,
) -> Result<LocalSocket, ModelError> {
    let half_g = 0.5 * f64::from(kit.grid_size);
    let half_t = 0.5 * f64::from(kit.wall_thickness);
    let h = f64::from(kit.wall_height);
    let depth_y = match kind {
        ModularPieceKind::Wall | ModularPieceKind::Archway | ModularPieceKind::Doorway => half_t,
        ModularPieceKind::Corner | ModularPieceKind::FloorTile | ModularPieceKind::Stairs => half_g,
        ModularPieceKind::Pillar => (0.3 * f64::from(kit.grid_size)).min(half_g),
    };
    match socket_name {
        "west" => Ok(LocalSocket {
            pos: [-half_g, 0.0, 0.0],
            dir: [-1.0, 0.0, 0.0],
        }),
        "east" => Ok(LocalSocket {
            pos: [half_g, 0.0, 0.0],
            dir: [1.0, 0.0, 0.0],
        }),
        "south" | "doorway_in" => Ok(LocalSocket {
            pos: [0.0, -depth_y, 0.0],
            dir: [0.0, -1.0, 0.0],
        }),
        "north" | "doorway_out" => Ok(LocalSocket {
            pos: [0.0, depth_y, 0.0],
            dir: [0.0, 1.0, 0.0],
        }),
        "top" => Ok(LocalSocket {
            pos: [0.0, 0.0, h],
            dir: [0.0, 0.0, 1.0],
        }),
        "bottom" => Ok(LocalSocket {
            pos: [0.0, 0.0, 0.0],
            dir: [0.0, 0.0, -1.0],
        }),
        other => Err(invalid(format!(
            "unknown modular piece socket '{other}' (expected west, east, north, south, doorway_in, doorway_out, top, bottom)"
        ))),
    }
}

#[inline]
fn rotate_z(v: [f64; 3], yaw_rad: f64) -> [f64; 3] {
    let (s, c) = yaw_rad.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]]
}

fn yaw_frame(translation: [f32; 3], yaw_deg: f32) -> Frame {
    let (s, c) = (f64::from(yaw_deg).to_radians()).sin_cos();
    let s = s as f32;
    let c = c as f32;
    Frame {
        translation,
        rotation: [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]],
    }
}

fn frame_to_scene_instance(
    name: String,
    prototype: String,
    layer: &str,
    translation: [f32; 3],
    yaw_deg: f32,
    scale: f32,
) -> PackSceneInstance {
    let half = 0.5 * f64::from(yaw_deg).to_radians();
    let (sz, cz) = half.sin_cos();
    let (s, c) = f64::from(yaw_deg).to_radians().sin_cos();
    let s = (s as f32) * scale;
    let c = (c as f32) * scale;
    PackSceneInstance {
        name,
        prototype,
        layer: layer.to_owned(),
        translation,
        rotation_quat: [0.0, 0.0, sz as f32, cz as f32],
        scale: [scale, scale, scale],
        matrix: [
            c,
            s,
            0.0,
            0.0,
            -s,
            c,
            0.0,
            0.0,
            0.0,
            0.0,
            scale,
            0.0,
            translation[0],
            translation[1],
            translation[2],
            1.0,
        ],
    }
}

enum GroundSampler<'a> {
    Legacy(&'a ZoneTerrainSpec),
    Heightfield(CompiledTerrainField),
}

impl GroundSampler<'_> {
    fn sample_elevation_and_road(&self, wx: f64, wy: f64) -> (f64, f32) {
        match self {
            Self::Legacy(spec) => {
                let (tz, mask) = eval_carved_terrain(spec, wx, wy);
                (f64::from(spec.origin[2]) + tz, mask)
            }
            Self::Heightfield(field) => field.sample_zone_ground(wx, wy),
        }
    }

    fn slope_deg(&self, wx: f64, wy: f64) -> f32 {
        match self {
            Self::Legacy(spec) => terrain_slope_deg(spec, wx, wy),
            Self::Heightfield(field) => field.eval_slope_deg(wx, wy) as f32,
        }
    }
}

fn resolve_structures(
    manifest: &ZoneManifest,
    ground: &GroundSampler<'_>,
) -> Result<Vec<ResolvedStructureTransform>, ModelError> {
    let mut resolved: Vec<ResolvedStructureTransform> =
        Vec::with_capacity(manifest.structures.len());
    let mut by_id: BTreeMap<String, usize> = BTreeMap::new();

    for st in &manifest.structures {
        if st.id.is_empty() || by_id.contains_key(&st.id) {
            return Err(invalid(format!(
                "ZoneStructurePlacement id '{}' must be non-empty and unique",
                st.id
            )));
        }
        let (translation, yaw_deg, snapped_to) = if let Some(snap) = &st.snap_to {
            let &target_idx = by_id.get(&snap.target_id).ok_or_else(|| {
                invalid(format!(
                    "structure '{}' snap_to target '{}' not found among prior placements",
                    st.id, snap.target_id
                ))
            })?;
            let target = &resolved[target_idx];
            let target_sock =
                piece_socket(target.piece, &manifest.modular_kit, &snap.target_socket)?;
            let self_sock = piece_socket(st.piece, &manifest.modular_kit, &snap.self_socket)?;

            let target_yaw = f64::from(target.yaw_deg).to_radians();
            let target_world_pos = {
                let r = rotate_z(target_sock.pos, target_yaw);
                [
                    f64::from(target.translation[0]) + r[0],
                    f64::from(target.translation[1]) + r[1],
                    f64::from(target.translation[2]) + r[2],
                ]
            };
            let target_world_dir = rotate_z(target_sock.dir, target_yaw);

            let self_yaw = if self_sock.dir[2].abs() > 0.5 || target_sock.dir[2].abs() > 0.5 {
                target_yaw
            } else {
                let desired_dir_angle = (-target_world_dir[1]).atan2(-target_world_dir[0]);
                let self_dir_angle = self_sock.dir[1].atan2(self_sock.dir[0]);
                desired_dir_angle - self_dir_angle
            };

            let self_rot_pos = rotate_z(self_sock.pos, self_yaw);
            let offset_world = rotate_z(snap.offset.map(f64::from), target_yaw);
            let mut pos = [
                (target_world_pos[0] - self_rot_pos[0] + offset_world[0]) as f32,
                (target_world_pos[1] - self_rot_pos[1] + offset_world[1]) as f32,
                (target_world_pos[2] - self_rot_pos[2] + offset_world[2]) as f32,
            ];
            if st.ground_to_terrain && self_sock.dir[2].abs() < 0.5 {
                let (tz, _) =
                    ground.sample_elevation_and_road(f64::from(pos[0]), f64::from(pos[1]));
                pos[2] = tz as f32;
            }
            let deg = self_yaw.to_degrees().rem_euclid(360.0) as f32;
            (pos, deg, Some(snap.target_id.clone()))
        } else {
            let mut pos = st.position;
            if st.ground_to_terrain {
                let (tz, _) =
                    ground.sample_elevation_and_road(f64::from(pos[0]), f64::from(pos[1]));
                pos[2] = tz as f32;
            }
            (pos, st.yaw_deg, None)
        };

        by_id.insert(st.id.clone(), resolved.len());
        resolved.push(ResolvedStructureTransform {
            id: st.id.clone(),
            piece: st.piece,
            translation,
            yaw_deg,
            snapped_to,
        });
    }

    Ok(resolved)
}

// ============================================================================
// Procedural Scatter Props with Wind Vertex Colors
// ============================================================================

fn build_scatter_prop_mesh(
    kind: ScatterPropKind,
    paint_wind: bool,
) -> Result<(PolyMesh, Material), ModelError> {
    let mut mesh = PolyMesh::default();
    let (base_color, roughness) = match kind {
        ScatterPropKind::PineTree => {
            // Simple watertight hexagonal trunk + stacked tiered canopy pyramid
            let sides = 6usize;
            let trunk_r = 0.18f32;
            let trunk_h = 1.4f32;
            let canopy_r = 1.15f32;
            let canopy_h = 3.6f32;
            let mut bot = Vec::with_capacity(sides);
            let mut mid = Vec::with_capacity(sides);
            let mut brim = Vec::with_capacity(sides);
            for i in 0..sides {
                let a = (i as f64) * 2.0 * PI / (sides as f64);
                let (s, c) = a.sin_cos();
                bot.push(add_vertex(
                    &mut mesh,
                    [trunk_r * c as f32, trunk_r * s as f32, 0.0],
                )?);
                mid.push(add_vertex(
                    &mut mesh,
                    [trunk_r * c as f32, trunk_r * s as f32, trunk_h],
                )?);
                brim.push(add_vertex(
                    &mut mesh,
                    [canopy_r * c as f32, canopy_r * s as f32, trunk_h],
                )?);
            }
            let tip = add_vertex(&mut mesh, [0.0, 0.0, canopy_h])?;
            let bot_cap: Vec<VertexId> = bot.iter().rev().copied().collect();
            add_face(&mut mesh, bot_cap, vec![[0.5, 0.5]; sides], 0)?;
            for i in 0..sides {
                let j = (i + 1) % sides;
                add_face(
                    &mut mesh,
                    vec![bot[i], bot[j], mid[j], mid[i]],
                    vec![[0.0, 0.0], [1.0, 0.0], [1.0, 0.4], [0.0, 0.4]],
                    0,
                )?;
                add_face(
                    &mut mesh,
                    vec![mid[i], mid[j], brim[j], brim[i]],
                    vec![[0.0, 0.4], [1.0, 0.4], [1.0, 0.6], [0.0, 0.6]],
                    0,
                )?;
                add_face(
                    &mut mesh,
                    vec![brim[i], brim[j], tip],
                    vec![[0.0, 0.6], [1.0, 0.6], [0.5, 1.0]],
                    0,
                )?;
            }
            ([0.22, 0.36, 0.20, 1.0], 0.85)
        }
        ScatterPropKind::RockBoulder => {
            // Faceted octahedron-prism boulder
            let pts = [
                [-0.7, -0.5, 0.0],
                [0.7, -0.5, 0.0],
                [0.7, 0.6, 0.0],
                [-0.6, 0.6, 0.0],
                [-0.4, -0.3, 0.85],
                [0.45, -0.25, 0.9],
                [0.4, 0.35, 0.8],
                [-0.35, 0.35, 0.75],
            ];
            let mut v = Vec::with_capacity(8);
            for p in pts {
                v.push(add_vertex(&mut mesh, p)?);
            }
            let quads = [
                [0, 3, 2, 1],
                [4, 5, 6, 7],
                [0, 1, 5, 4],
                [1, 2, 6, 5],
                [2, 3, 7, 6],
                [3, 0, 4, 7],
            ];
            for q in quads {
                add_face(
                    &mut mesh,
                    vec![v[q[0]], v[q[1]], v[q[2]]],
                    vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
                    0,
                )?;
                add_face(
                    &mut mesh,
                    vec![v[q[0]], v[q[2]], v[q[3]]],
                    vec![[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    0,
                )?;
            }
            ([0.45, 0.44, 0.42, 1.0], 0.92)
        }
        ScatterPropKind::FoliageTuft => {
            let pts = [
                [-0.35, -0.35, 0.0],
                [0.35, -0.35, 0.0],
                [0.35, 0.35, 0.0],
                [-0.35, 0.35, 0.0],
                [0.0, 0.0, 0.7],
            ];
            let mut v = Vec::with_capacity(5);
            for p in pts {
                v.push(add_vertex(&mut mesh, p)?);
            }
            add_face(
                &mut mesh,
                vec![v[0], v[3], v[2], v[1]],
                vec![[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
                0,
            )?;
            for i in 0..4 {
                let j = (i + 1) % 4;
                add_face(
                    &mut mesh,
                    vec![v[i], v[j], v[4]],
                    vec![[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]],
                    0,
                )?;
            }
            ([0.28, 0.48, 0.22, 1.0], 0.8)
        }
        ScatterPropKind::RuinedPillar => {
            let pts = [
                [-0.35, -0.35, 0.0],
                [0.35, -0.35, 0.0],
                [0.35, 0.35, 0.0],
                [-0.35, 0.35, 0.0],
                [-0.3, -0.3, 1.8],
                [0.3, -0.3, 1.5],
                [0.3, 0.3, 1.7],
                [-0.3, 0.3, 2.0],
            ];
            let mut v = Vec::with_capacity(8);
            for p in pts {
                v.push(add_vertex(&mut mesh, p)?);
            }
            let quads = [
                [0, 3, 2, 1],
                [4, 5, 6, 7],
                [0, 1, 5, 4],
                [1, 2, 6, 5],
                [2, 3, 7, 6],
                [3, 0, 4, 7],
            ];
            for q in quads {
                add_face(
                    &mut mesh,
                    vec![v[q[0]], v[q[1]], v[q[2]]],
                    vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
                    0,
                )?;
                add_face(
                    &mut mesh,
                    vec![v[q[0]], v[q[2]], v[q[3]]],
                    vec![[0.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    0,
                )?;
            }
            ([0.56, 0.54, 0.50, 1.0], 0.88)
        }
        ScatterPropKind::BotanicalPine
        | ScatterPropKind::GnarledOak
        | ScatterPropKind::Deadwood
        | ScatterPropKind::Shrub
        | ScatterPropKind::GrassClump => {
            unreachable!(
                "botanical foliage scatter kinds are built by build_botanical_scatter_asset"
            )
        }
    };

    rebuild_edges(&mut mesh)?;

    if paint_wind {
        let mut z_max = 0.001f32;
        for p in mesh.vertices.values() {
            z_max = z_max.max(p[2]);
        }
        let face_ids: Vec<_> = mesh.faces.keys().copied().collect();
        for fid in face_ids {
            let cols: Vec<[f32; 4]> = mesh.faces[&fid]
                .vertices
                .iter()
                .map(|vid| {
                    let p = mesh.vertices[vid];
                    let height_bend = (p[2] / z_max).clamp(0.0, 1.0);
                    let radial = (p[0] * p[0] + p[1] * p[1]).sqrt().clamp(0.0, 1.0);
                    let phase = ((p[0] * 1.7 + p[1] * 2.3).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
                    [height_bend, phase, radial, 1.0]
                })
                .collect();
            mesh.game_attributes.colors.insert(fid, cols);
        }
    }

    let mat = Material {
        name: Some(format!("scatter_{}", kind.as_str())),
        base_color,
        metallic: 0.0,
        roughness,
        ..Material::default()
    };
    Ok((mesh, mat))
}

fn append_transformed_mesh(
    dst: &mut PolyMesh,
    src: &PolyMesh,
    frame: &Frame,
) -> Result<(), ModelError> {
    let mut map = BTreeMap::new();
    for (&vid, &p) in &src.vertices {
        let wp = frame.transform_point(p);
        let new_vid = add_vertex(dst, wp)?;
        map.insert(vid, new_vid);
    }
    for face in src.faces.values() {
        let verts: Vec<VertexId> = face.vertices.iter().map(|v| map[v]).collect();
        let uvs = if face.corner_uvs.len() == verts.len() {
            face.corner_uvs.clone()
        } else {
            vec![[0.0, 0.0]; verts.len()]
        };
        add_face(dst, verts, uvs, face.material)?;
    }
    Ok(())
}

fn pack_proxy_mesh_as_asset(
    name: &str,
    mesh: &PolyMesh,
    material: Material,
) -> Result<PackAsset, ModelError> {
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut tangents = Vec::new();
    let mut indices = Vec::new();

    for face in mesh.faces.values() {
        let n = face.vertices.len();
        if n < 3 {
            continue;
        }
        let p0 = mesh.vertices[&face.vertices[0]];
        let uv0 = face.corner_uvs.first().copied().unwrap_or([0.0, 0.0]);
        for i in 1..n - 1 {
            let p1 = mesh.vertices[&face.vertices[i]];
            let p2 = mesh.vertices[&face.vertices[i + 1]];
            let uv1 = face.corner_uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            let uv2 = face.corner_uvs.get(i + 1).copied().unwrap_or([0.0, 0.0]);
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let cr = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
            let norm = if len > 1e-10 {
                [cr[0] / len, cr[1] / len, cr[2] / len]
            } else {
                [0.0, 0.0, 1.0]
            };
            let base = positions.len() as u32;
            positions.extend_from_slice(&[p0, p1, p2]);
            normals.extend_from_slice(&[norm, norm, norm]);
            uvs.extend_from_slice(&[uv0, uv1, uv2]);
            tangents.extend_from_slice(&[[1.0, 0.0, 0.0, 1.0]; 3]);
            indices.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }
    if indices.is_empty() {
        return Err(invalid(format!(
            "proxy mesh '{name}' produced zero triangles"
        )));
    }
    let bounds = compute_mesh_bounds(mesh);
    Ok(PackAsset {
        name: name.to_owned(),
        materials: vec![material],
        textures: Vec::new(),
        lods: vec![PackMesh {
            name: format!("{name}_LOD0"),
            lod_level: 0,
            positions,
            normals,
            uvs,
            tangents,
            colors: Vec::new(),
            indices: indices.clone(),
            submeshes: vec![PackSubMesh {
                material_index: 0,
                material_slot: 0,
                index_offset: 0,
                index_count: indices.len() as u32,
            }],
            bounds,
            max_distance_error: 0.0,
            max_normal_error_deg: 0.0,
        }],
        colliders: Vec::new(),
        skin: None,
    })
}

fn pack_open_cards_mesh_lod(
    lod_name: String,
    lod_level: u32,
    mesh: &PolyMesh,
    slot_to_index: &BTreeMap<u32, u32>,
    max_distance_error: f32,
    max_normal_error_deg: f32,
) -> Result<PackMesh, ModelError> {
    let has_colors = !mesh.game_attributes.colors.is_empty();
    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut uvs = Vec::new();
    let mut tangents = Vec::new();
    let mut colors = Vec::new();
    let mut slot_indices: BTreeMap<u32, Vec<u32>> = BTreeMap::new();

    for (fid, face) in &mesh.faces {
        let n = face.vertices.len();
        if n < 3 {
            continue;
        }
        let face_colors = mesh.game_attributes.colors.get(fid);
        let p0 = mesh.vertices[&face.vertices[0]];
        let uv0 = face.corner_uvs.first().copied().unwrap_or([0.0, 0.0]);
        let c0 = face_colors
            .and_then(|c| c.first().copied())
            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let bucket = slot_indices.entry(face.material).or_default();

        for i in 1..n - 1 {
            let p1 = mesh.vertices[&face.vertices[i]];
            let p2 = mesh.vertices[&face.vertices[i + 1]];
            let uv1 = face.corner_uvs.get(i).copied().unwrap_or([0.0, 0.0]);
            let uv2 = face.corner_uvs.get(i + 1).copied().unwrap_or([0.0, 0.0]);
            let c1 = face_colors
                .and_then(|c| c.get(i).copied())
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let c2 = face_colors
                .and_then(|c| c.get(i + 1).copied())
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let cr = [
                e1[1] * e2[2] - e1[2] * e2[1],
                e1[2] * e2[0] - e1[0] * e2[2],
                e1[0] * e2[1] - e1[1] * e2[0],
            ];
            let len = (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
            let norm = if len > 1e-10 {
                [cr[0] / len, cr[1] / len, cr[2] / len]
            } else {
                [0.0, 0.0, 1.0]
            };
            let base = positions.len() as u32;
            positions.extend_from_slice(&[p0, p1, p2]);
            normals.extend_from_slice(&[norm, norm, norm]);
            uvs.extend_from_slice(&[uv0, uv1, uv2]);
            tangents.extend_from_slice(&[[1.0, 0.0, 0.0, 1.0]; 3]);
            if has_colors {
                colors.extend_from_slice(&[c0, c1, c2]);
            }
            bucket.extend_from_slice(&[base, base + 1, base + 2]);
        }
    }

    let mut indices = Vec::new();
    let mut submeshes = Vec::new();
    for (slot, bucket) in slot_indices {
        if bucket.is_empty() {
            continue;
        }
        let material_index = *slot_to_index.get(&slot).unwrap_or(&0);
        let index_offset = indices.len() as u32;
        let index_count = bucket.len() as u32;
        indices.extend_from_slice(&bucket);
        submeshes.push(PackSubMesh {
            material_index,
            material_slot: slot,
            index_offset,
            index_count,
        });
    }
    if indices.is_empty() {
        return Err(invalid(format!(
            "foliage mesh '{lod_name}' produced zero triangles"
        )));
    }
    let bounds = compute_mesh_bounds(mesh);
    Ok(PackMesh {
        name: lod_name,
        lod_level,
        positions,
        normals,
        uvs,
        tangents,
        colors,
        indices,
        submeshes,
        bounds,
        max_distance_error,
        max_normal_error_deg,
    })
}

fn pack_botanical_foliage_asset(
    name: &str,
    lod0: &PolyMesh,
    extra_lods: &[(usize, PolyMesh, f32, f32)],
    materials: &BTreeMap<u32, Material>,
    embedded_textures: &EmbeddedTextures,
) -> Result<PackAsset, ModelError> {
    let mut used_slots = BTreeSet::<u32>::new();
    for face in lod0.faces.values() {
        used_slots.insert(face.material);
    }
    for (_, lod_mesh, _, _) in extra_lods {
        for face in lod_mesh.faces.values() {
            used_slots.insert(face.material);
        }
    }
    let mut out_materials = Vec::with_capacity(used_slots.len());
    let mut slot_to_index = BTreeMap::<u32, u32>::new();
    for slot in used_slots {
        let mat = materials.get(&slot).cloned().unwrap_or_else(|| Material {
            name: Some(format!("material_{slot}")),
            ..Default::default()
        });
        let index = out_materials.len() as u32;
        out_materials.push(mat);
        slot_to_index.insert(slot, index);
    }
    let textures = embedded_textures
        .iter()
        .map(|(uri, png_bytes)| PackTexture {
            uri: uri.clone(),
            png_bytes: png_bytes.clone(),
        })
        .collect();

    let mut lods = Vec::with_capacity(1 + extra_lods.len());
    lods.push(pack_open_cards_mesh_lod(
        format!("{name}_LOD0"),
        0,
        lod0,
        &slot_to_index,
        0.0,
        0.0,
    )?);
    for (level, lod_mesh, max_dist_err, max_norm_err) in extra_lods {
        lods.push(pack_open_cards_mesh_lod(
            format!("{name}_LOD{level}"),
            *level as u32,
            lod_mesh,
            &slot_to_index,
            *max_dist_err,
            *max_norm_err,
        )?);
    }
    Ok(PackAsset {
        name: name.to_owned(),
        materials: out_materials,
        textures,
        lods,
        colliders: Vec::new(),
        skin: None,
    })
}

fn compute_mesh_bounds(mesh: &PolyMesh) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if !lo[0].is_finite() {
        ([0.0; 3], [0.0; 3])
    } else {
        (lo, hi)
    }
}

fn nearest_poly_index(nav: &NavMesh, pos: [f32; 3]) -> Option<u32> {
    let mut best: Option<(u32, f32)> = None;
    for (idx, poly) in nav.polys.iter().enumerate() {
        let dx = poly.center[0] - pos[0];
        let dy = poly.center[1] - pos[1];
        let dz = poly.center[2] - pos[2];
        let d2 = dx * dx + dy * dy + dz * dz;
        if best.is_none_or(|(_, bd2)| d2 < bd2) {
            best = Some((idx as u32, d2));
        }
    }
    best.map(|(idx, _)| idx)
}

fn path_polyline_length(pts: &[[f32; 3]]) -> f32 {
    pts.windows(2)
        .map(|w| {
            let dx = w[1][0] - w[0][0];
            let dy = w[1][1] - w[0][1];
            let dz = w[1][2] - w[0][2];
            (dx * dx + dy * dy + dz * dz).sqrt()
        })
        .sum()
}

/// Run Stage-A spatial validation (`NavMesh` reachability + `TrimeshBvh` sightlines).
pub fn validate_zone_spatial(
    bvh: &TrimeshBvh,
    nav: &NavMesh,
    terrain: &ZoneTerrainSpec,
    spec: &ZoneValidationSpec,
) -> ZoneValidationReport {
    validate_zone_spatial_with_ground(bvh, nav, &GroundSampler::Legacy(terrain), spec)
}

fn validate_zone_spatial_with_ground(
    bvh: &TrimeshBvh,
    nav: &NavMesh,
    ground: &GroundSampler<'_>,
    spec: &ZoneValidationSpec,
) -> ZoneValidationReport {
    let snap_z = |p: [f32; 3]| -> [f32; 3] {
        let (tz, _) = ground.sample_elevation_and_road(f64::from(p[0]), f64::from(p[1]));
        let ground_z = tz as f32;
        if p[2].abs() < 1e-4 && ground_z.abs() > 1e-4 {
            [p[0], p[1], ground_z]
        } else {
            p
        }
    };

    let entry = snap_z(spec.entry_anchor);
    let mut scratch = NavPathScratch::default();
    let mut poi_checks = Vec::with_capacity(spec.points_of_interest.len());
    let mut errors = Vec::new();

    for poi in &spec.points_of_interest {
        let target = snap_z(poi.position);
        let (reachable, waypoint_count, path_length) =
            match nav.find_path_into(entry, target, &mut scratch) {
                Some(path) if !path.is_empty() => (true, path.len(), path_polyline_length(path)),
                _ => (false, 0, 0.0),
            };
        if poi.require_reachable && !reachable {
            errors.push(format!(
                "POI '{}' ({}) at {:?} is unreachable from entry_anchor {:?}",
                poi.name, poi.kind, target, entry
            ));
        }
        poi_checks.push(ZonePoiCheck {
            name: poi.name.clone(),
            kind: poi.kind.clone(),
            position: target,
            require_reachable: poi.require_reachable,
            reachable,
            waypoint_count,
            path_length,
        });
    }

    let mut sightline_checks = Vec::with_capacity(spec.sightlines.len());
    for sl in &spec.sightlines {
        let a_ground = snap_z(sl.from);
        let b_ground = snap_z(sl.to);
        let from = [a_ground[0], a_ground[1], a_ground[2] + sl.eye_height];
        let to = [b_ground[0], b_ground[1], b_ground[2] + sl.eye_height];
        let delta = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        let dist = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        let (clear, hit_distance) = if dist > 1e-5 {
            let dir = [delta[0] / dist, delta[1] / dist, delta[2] / dist];
            match bvh.raycast(from, dir, dist) {
                Some(hit) => (false, Some(hit.t)),
                None => (true, None),
            }
        } else {
            (true, None)
        };
        let passed = clear == sl.must_be_clear;
        if !passed {
            errors.push(format!(
                "Sightline '{}' expected clear={} but got clear={} (hit_distance={:?})",
                sl.name, sl.must_be_clear, clear, hit_distance
            ));
        }
        sightline_checks.push(ZoneSightlineCheck {
            name: sl.name.clone(),
            from,
            to,
            expected_clear: sl.must_be_clear,
            clear,
            hit_distance,
            passed,
        });
    }

    ZoneValidationReport {
        passed: errors.is_empty(),
        entry_anchor: entry,
        poi_checks,
        sightline_checks,
        errors,
    }
}

// ============================================================================
// Main Declarative Zone Compiler Entrypoint
// ============================================================================

/// Compile a declarative [`ZoneManifest`] into a validated `MOLDPAK1` binary pack + reports.
pub fn compile_zone(manifest: &ZoneManifest) -> Result<CompiledZone, ModelError> {
    if manifest.name.is_empty() || manifest.name.chars().any(char::is_control) {
        return Err(invalid("ZoneManifest::name must be non-empty"));
    }
    manifest.trim_sheet.validate()?;

    // 1. Build terrain heightfield (either v0.4.0 chunked FBM+ridged + spline roads + splatmap,
    //    or legacy single-mesh ZoneTerrainSpec) and shared terrain PBR material(s).
    let mut pack_assets: Vec<PackAsset> = Vec::new();
    let mut scene_instances: Vec<PackSceneInstance> = Vec::new();

    let (
        terrain_mesh,
        ground_sampler,
        terrain_chunk_count,
        terrain_road_count,
        terrain_cliff_faces,
        terrain_max_road_slope_deg,
        terrain_splatmap_resolution,
        terrain_splatmap_bytes,
    ) = if let Some(ref hf_spec) = manifest.heightfield_terrain {
        let compiled_hf = compile_terrain(hf_spec, &manifest.road_splines)?;
        let field = CompiledTerrainField::build(hf_spec, &manifest.road_splines)?;

        let terrain_synth = synthesize_pbr_material(
            &compiled_hf.merged_mesh,
            &MaterialSynthOptions {
                preset: hf_spec.material_preset,
                resolution: manifest.terrain.texture_resolution.clamp(64, 512),
                seed: hf_spec.seed as u32,
                ..MaterialSynthOptions::default()
            },
        )?;
        let mut terrain_mat = Material {
            name: Some(format!("{}_terrain_mat", manifest.name)),
            ..Material::default()
        };
        let mut terrain_textures = EmbeddedTextures::new();
        apply_synthesized_maps_to_material(
            &mut terrain_mat,
            &format!("{}_terrain", manifest.name),
            &terrain_synth,
            &mut terrain_textures,
        );
        // Embed the normalized 4-channel RGBA splatmap PNG (`R=grass, G=dirt, B=cliff_rock, A=road_cobble`).
        let splat_uri = format!("{}_terrain_splatmap.png", manifest.name);
        terrain_textures.insert(splat_uri, compiled_hf.splatmap_png.clone());

        let cliff_mat = Material {
            name: Some(format!("{}_cliff_rock_triplanar", manifest.name)),
            base_color: [0.38, 0.36, 0.34, 1.0],
            metallic: 0.0,
            roughness: 0.92,
            ..Material::default()
        };
        let terrain_materials = BTreeMap::from([(0u32, terrain_mat), (1u32, cliff_mat)]);
        let empty_textures = EmbeddedTextures::new();

        for (idx, chunk) in compiled_hf.chunks.iter().enumerate() {
            let asset_name = format!("{}_{}", manifest.name, chunk.name);
            let tex_ref = if idx == 0 {
                &terrain_textures
            } else {
                &empty_textures
            };
            let chunk_asset = pack_asset_from_mesh(
                &asset_name,
                &chunk.mesh,
                &[],
                &[],
                &terrain_materials,
                tex_ref,
                None,
            )?;
            pack_assets.push(chunk_asset);
            scene_instances.push(frame_to_scene_instance(
                format!("{asset_name}_inst"),
                asset_name,
                "terrain",
                [0.0, 0.0, 0.0],
                0.0,
                1.0,
            ));
        }

        let metrics = compiled_hf.metrics;
        (
            compiled_hf.merged_mesh,
            GroundSampler::Heightfield(field),
            metrics.chunk_count,
            metrics.road_count,
            metrics.cliff_face_count,
            metrics.max_road_slope_deg,
            Some(metrics.splatmap_resolution),
            metrics.splatmap_png_bytes,
        )
    } else {
        let terrain_mesh = build_carved_terrain_mesh(&manifest.terrain)?;
        let terrain_synth = synthesize_pbr_material(
            &terrain_mesh,
            &MaterialSynthOptions {
                preset: manifest.terrain.material_preset,
                resolution: manifest.terrain.texture_resolution.clamp(64, 512),
                seed: manifest.terrain.noise_seed as u32,
                ..MaterialSynthOptions::default()
            },
        )?;
        let mut terrain_mat = Material {
            name: Some(format!("{}_terrain_mat", manifest.name)),
            ..Material::default()
        };
        let mut terrain_textures = EmbeddedTextures::new();
        apply_synthesized_maps_to_material(
            &mut terrain_mat,
            &format!("{}_terrain", manifest.name),
            &terrain_synth,
            &mut terrain_textures,
        );
        let terrain_materials = BTreeMap::from([(0u32, terrain_mat)]);
        let terrain_asset = pack_asset_from_mesh(
            &format!("{}_terrain", manifest.name),
            &terrain_mesh,
            &[],
            &[],
            &terrain_materials,
            &terrain_textures,
            None,
        )?;
        pack_assets.push(terrain_asset);
        scene_instances.push(frame_to_scene_instance(
            format!("{}_terrain_inst", manifest.name),
            format!("{}_terrain", manifest.name),
            "terrain",
            [0.0, 0.0, 0.0],
            0.0,
            1.0,
        ));
        (
            terrain_mesh,
            GroundSampler::Legacy(&manifest.terrain),
            1usize,
            manifest.terrain.roads.len(),
            0usize,
            0.0f32,
            None,
            0usize,
        )
    };
    let terrain_vertices = terrain_mesh.vertices.len();
    let terrain_triangles = terrain_mesh.faces.len();

    // 2. Build trim-sheet modular architectural pieces sharing 1 single material slot.
    let needed_kinds: Vec<ModularPieceKind> = manifest
        .structures
        .iter()
        .map(|s| s.piece)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let mut trim_sheet_material_slots = BTreeSet::new();
    let mut piece_meshes: BTreeMap<ModularPieceKind, PolyMesh> = BTreeMap::new();

    if !needed_kinds.is_empty() {
        let kit_opts = ModularKitOptions {
            grid_size: manifest.modular_kit.grid_size,
            wall_height: manifest.modular_kit.wall_height,
            wall_thickness: manifest.modular_kit.wall_thickness,
            pieces: needed_kinds.clone(),
            material_preset: manifest.modular_kit.material_preset,
            top_coat: manifest.modular_kit.top_coat,
            top_coat_amount: 0.3,
            texture_resolution: manifest.modular_kit.texture_resolution.clamp(64, 512),
            material_name: manifest.trim_sheet.name.clone(),
            scene_name: format!("{}_kit", manifest.name),
        };
        let kit_out = build_modular_kit(&kit_opts)?;
        let shared_slot = manifest.trim_sheet.material_slot;
        let shared_materials = BTreeMap::from([(shared_slot, kit_out.material.clone())]);
        let default_band = manifest.trim_sheet.bands[0].name.as_str();

        for piece in kit_out.pieces {
            let face_bands = auto_assign_architectural_bands(&piece.mesh, &manifest.trim_sheet);
            let (unwrapped, trim_rep) =
                unwrap_to_trim_sheet(&piece.mesh, &manifest.trim_sheet, &face_bands, default_band)?;
            trim_sheet_material_slots.insert(trim_rep.material_slot);
            let proto_name = format!("kit_{}", piece.kind.as_str());
            let asset = pack_asset_from_mesh(
                &proto_name,
                &unwrapped,
                &[],
                &[],
                &shared_materials,
                &kit_out.embedded_textures,
                None,
            )?;
            pack_assets.push(asset);
            piece_meshes.insert(piece.kind, unwrapped);
        }
    }

    // 3. Resolve socket-snapped modular structures & build merged static collision/navmesh world.
    let resolved_structures = resolve_structures(manifest, &ground_sampler)?;
    let mut merged_world = terrain_mesh.clone();

    let mut hlod_sources: Vec<(PolyMesh, Frame)> = Vec::new();
    for st in &resolved_structures {
        let proto_name = format!("kit_{}", st.piece.as_str());
        let frame = yaw_frame(st.translation, st.yaw_deg);
        if let Some(piece_mesh) = piece_meshes.get(&st.piece) {
            append_transformed_mesh(&mut merged_world, piece_mesh, &frame)?;
            hlod_sources.push((piece_mesh.clone(), frame));
        }
        scene_instances.push(frame_to_scene_instance(
            st.id.clone(),
            proto_name,
            "architecture",
            st.translation,
            st.yaw_deg,
            1.0,
        ));
    }
    rebuild_edges_with_boundary(&mut merged_world)?;

    // 4. Generate seeded scatter prototypes & instances (with wind vertex colors).
    let mut scatter_meshes: BTreeMap<ScatterPropKind, PolyMesh> = BTreeMap::new();
    let mut scatter_instances = 0usize;
    let mut first_scatter_mesh: Option<(String, PolyMesh)> = None;

    for layer in &manifest.scatter {
        let proto_name = format!("scatter_{}", layer.kind.as_str());
        if let std::collections::btree_map::Entry::Vacant(e) = scatter_meshes.entry(layer.kind) {
            let (prop_mesh, asset) = if let Some(species) = layer.kind.foliage_species() {
                let params = mesh_model::game::foliage::FoliageParams::for_species(
                    species,
                    manifest.seed ^ layer.seed,
                );
                let foliage = mesh_model::game::foliage::generate_foliage(&params)?;
                let mut lod1_mesh = foliage.lod1_mesh;
                let mut impostor_mesh = foliage.impostor_mesh;
                let mut prop_mesh = foliage.mesh;
                if !layer.wind_vertex_colors {
                    prop_mesh.game_attributes.colors.clear();
                    lod1_mesh.game_attributes.colors.clear();
                    impostor_mesh.game_attributes.colors.clear();
                }
                let extra_lods = vec![
                    (1usize, lod1_mesh, 0.25f32, 0.05f32),
                    (2usize, impostor_mesh, 0.08f32, 0.20f32),
                ];
                let asset = pack_botanical_foliage_asset(
                    &proto_name,
                    &prop_mesh,
                    &extra_lods,
                    &foliage.materials,
                    &foliage.embedded_textures,
                )?;
                (prop_mesh, asset)
            } else {
                let (prop_mesh, prop_mat) =
                    build_scatter_prop_mesh(layer.kind, layer.wind_vertex_colors)?;
                let mats = BTreeMap::from([(0u32, prop_mat)]);
                let asset = pack_asset_from_mesh(
                    &proto_name,
                    &prop_mesh,
                    &[],
                    &[],
                    &mats,
                    &EmbeddedTextures::new(),
                    None,
                )?;
                (prop_mesh, asset)
            };
            pack_assets.push(asset);
            if first_scatter_mesh.is_none() {
                first_scatter_mesh = Some((proto_name.clone(), prop_mesh.clone()));
            }
            e.insert(prop_mesh);
        }

        let mut rng = splitmix64(manifest.seed ^ layer.seed ^ 0xA5A5_5A5A);
        let mut placed_xy: Vec<[f32; 2]> = Vec::new();
        let min_dist_sq = layer.min_spacing.max(0.1).powi(2);
        let max_attempts = layer.count.saturating_mul(16).max(16);

        for _ in 0..max_attempts {
            if placed_xy.len() >= layer.count {
                break;
            }
            let x = f64::from(layer.min_xy[0])
                + rand_unit(&mut rng) * f64::from(layer.max_xy[0] - layer.min_xy[0]);
            let y = f64::from(layer.min_xy[1])
                + rand_unit(&mut rng) * f64::from(layer.max_xy[1] - layer.min_xy[1]);
            let (z, road_mask) = ground_sampler.sample_elevation_and_road(x, y);
            if layer.avoid_roads && road_mask > 0.15 {
                continue;
            }
            if ground_sampler.slope_deg(x, y) > layer.max_slope_deg {
                continue;
            }
            let p2 = [x as f32, y as f32];
            if placed_xy.iter().any(|q| {
                let dx = q[0] - p2[0];
                let dy = q[1] - p2[1];
                dx * dx + dy * dy < min_dist_sq
            }) {
                continue;
            }
            let yaw = (rand_unit(&mut rng) * 360.0) as f32;
            let scale = (f64::from(layer.scale_range[0])
                + rand_unit(&mut rng) * f64::from(layer.scale_range[1] - layer.scale_range[0]))
                as f32;
            let pos = [p2[0], p2[1], z as f32];
            scene_instances.push(frame_to_scene_instance(
                format!("{}_{}", layer.name, placed_xy.len()),
                proto_name.clone(),
                &layer.name,
                pos,
                yaw,
                scale,
            ));
            placed_xy.push(p2);
            scatter_instances += 1;
        }
    }

    // 5. Bake TrimeshBvh + Recast-style NavMesh + explicit OffMeshLinks.
    let bvh = bake_trimesh_bvh(&merged_world)?;
    let mut nav = bake_navmesh(&merged_world, &manifest.navmesh)?;
    let mut off_mesh_link_count = 0usize;
    for link in &manifest.off_mesh_links {
        if let (Some(start_poly), Some(end_poly)) = (
            nearest_poly_index(&nav, link.start),
            nearest_poly_index(&nav, link.end),
        ) {
            nav.off_mesh_links.push(OffMeshLink {
                start: link.start,
                end: link.end,
                start_poly,
                end_poly,
                radius: link.radius.max(0.1),
                bidirectional: link.bidirectional,
                cost_multiplier: link.cost_multiplier.max(0.05),
                flags: link.flags,
            });
            off_mesh_link_count += 1;
        }
    }

    // 6. Optional chunk HLOD & octahedral impostor baking.
    let mut hlod_triangles = None;
    if let Some(hlod_opts) = &manifest.hlod
        && !hlod_sources.is_empty()
    {
        let refs: Vec<(&PolyMesh, Frame)> =
            hlod_sources.iter().map(|(m, f)| (m, f.clone())).collect();
        let hlod_mesh = bake_chunk_hlod(&refs, hlod_opts)?;
        hlod_triangles = Some(hlod_mesh.faces.len());
        let hlod_asset = pack_proxy_mesh_as_asset(
            &format!("{}_hlod", manifest.name),
            &hlod_mesh,
            Material {
                name: Some(format!("{}_hlod_mat", manifest.name)),
                ..Material::default()
            },
        )?;
        pack_assets.push(hlod_asset);
    }

    let mut impostor_atlas_size = None;
    if let Some(imp_opts) = &manifest.impostor
        && let Some((prop_name, prop_mesh)) = &first_scatter_mesh
    {
        let impostor = bake_octahedral_impostor(prop_mesh, imp_opts)?;
        impostor_atlas_size = Some([impostor.atlas_width, impostor.atlas_height]);
        let imp_asset = pack_proxy_mesh_as_asset(
            &format!("{prop_name}_impostor"),
            &impostor.billboard_mesh,
            Material {
                name: Some(format!("{prop_name}_impostor_mat")),
                double_sided: true,
                ..Material::default()
            },
        )?;
        pack_assets.push(imp_asset);
    }

    // 7. Assemble MOLDPAK1 via MoldPackBuilder (with optional KTX2 BC1/BC4/BC5 compression).
    let scene_bounds = compute_mesh_bounds(&merged_world);
    let mut world_data = WorldPhysicsNav::default();
    world_data.trimesh_bvhs.insert(manifest.name.clone(), bvh);
    world_data.navmeshes.insert(manifest.name.clone(), nav);

    let mut builder = MoldPackBuilder::new();
    for asset in pack_assets {
        builder.add_asset(asset);
    }
    builder.add_scene(PackScene {
        name: manifest.name.clone(),
        bounds: scene_bounds,
        instances: scene_instances,
    });
    builder.with_world_data(world_data);

    let compressed_texture_count = if manifest.compress_textures_ktx2 {
        builder.compress_textures_ktx2()?
    } else {
        0
    };
    let pack_bytes = builder.to_bytes()?;
    let header = MoldPack::inspect_header(&pack_bytes).map_err(|e| invalid(e.to_string()))?;

    // 8. Run built-in Stage-A spatial validation (NavMesh reachability + TrimeshBvh sightlines).
    let bvh_ref = &builder.world_data.trimesh_bvhs[&manifest.name];
    let nav_ref = &builder.world_data.navmeshes[&manifest.name];
    let validation =
        validate_zone_spatial_with_ground(bvh_ref, nav_ref, &ground_sampler, &manifest.validation);

    let report = ZoneCompileReport {
        zone_name: manifest.name.clone(),
        pack_bytes_len: pack_bytes.len(),
        pack_flags: header.flags,
        asset_count: builder.pack.assets.len(),
        scene_instance_count: builder.pack.scenes[0].instances.len(),
        terrain_vertices,
        terrain_triangles,
        terrain_chunk_count,
        terrain_road_count,
        terrain_cliff_faces,
        terrain_max_road_slope_deg,
        terrain_splatmap_resolution,
        terrain_splatmap_bytes,
        bvh_triangles: bvh_ref.indices.len(),
        navmesh_polys: nav_ref.polys.len(),
        navmesh_portals: nav_ref.portals.len(),
        off_mesh_link_count,
        hlod_triangles,
        impostor_atlas_size,
        compressed_texture_count,
        trim_sheet_material_slots,
        resolved_structures,
        scatter_instances,
        validation,
    };

    Ok(CompiledZone {
        pack_bytes,
        pack: builder.pack,
        world_data: builder.world_data,
        compressed_textures: builder.compressed_textures,
        preview_mesh: merged_world,
        report,
    })
}
