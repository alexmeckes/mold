//! Phase 12 flat world-building MCP verbs (`build_architecture`, `build_foliage`, `build_terrain`).
use super::*;
use mesh_model::{
    branch_network::{BranchNetworkArm, BranchNetworkParams, BranchNetworkStation},
    building_roof::{BuildingRoofParams, RoofFootprint, RoofStyle},
    frond::{FrondParams, LeafletArrangement},
    game::{
        CableStyle, CatenaryCableOptions, FoliageCardAsset, FoliageCardKind, FoliageCardOptions,
        GameOperation, HeightfieldDiagonal, MaterialPreset, ModularKitOptions, ModularPieceKind,
        Surface, TiledTerrainOptions, TopCoatKind, build_catenary_cable, build_foliage_cards,
        build_modular_kit, build_tiled_terrain,
    },
    leaf_blade::{LeafBladeParams, LeafStation, LeafTip},
    moldpack::{MOLDPAK_FLAG_INDEXED, MoldPack},
    plant_rosette::{PlantRosetteParams, RosetteBlade},
    root_flare::{RootFlareLobe, RootFlareParams},
    stair_flights::{StairFlightsParams, StairTurn},
    stairs::StairsParams,
    terrain_corridor::TerrainCorridorParams,
    terrain_footprint::TerrainFootprintParams,
    terrain_grade::TerrainGradeParams,
    terrain_network::{
        TerrainNetworkNode, TerrainNetworkParams, TerrainRoundedTurn, TerrainSectionKnot,
    },
    terrain_strip::TerrainStripParams,
    vcolor::{CarveKind, CarvePathOptions, VertexColorMode, carve_heightfield_path},
    wall_path::{WallOpening, WallOpeningPosition, WallPathParams},
};
use mesh_world::{ZoneManifest, compile_zone};
use std::f64::consts::{PI, TAU};
use std::path::Path;

pub(super) fn is_world_tool(name: &str) -> bool {
    matches!(
        name,
        "build_architecture" | "build_foliage" | "build_terrain"
    )
}

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "build_architecture",
            "Build architectural solid geometry: orthogonal 'wall' paths with optional door/window openings, straight 'stairs', two-flight 'stair_flights', pitched 'roof' solids (gable, shed, hip, or L-shaped joined_wings), gravity-sagging 'catenary_cable' (smooth_tube or chain_links), or a grid-snapping 1-draw-call 'modular_kit' (wall, archway, doorway, corner, floor_tile, pillar, stairs) sharing synthesized trim-sheet PBR textures with optional indexed MOLDPAK1 & single-draw-call GLB export.",
            architecture_tool_schema(),
            false,
        ),
        tool_def(
            "build_foliage",
            "Build procedural botanical geometry: planar 3-arm 'tree_fork' branch network, 'leaf' blade sheet, 'frond' with paired/alternating leaflets, 'rosette' plant cluster, 'root_flare' buttress, or alpha-cutout 'foliage_cards' (grass_tuft, fern_cluster, leaf_sprig, bush_cluster) with embedded RGBA PNG texture and MASK material.",
            foliage_tool_schema(),
            false,
        ),
        tool_def(
            "build_terrain",
            "Create a 'heightfield' terrain mesh (flat, rolling_hills, ridge, valley, or explicit heights), generate seam-matched N x M streaming 'tiled_heightfield' chunks, compile a full declarative ZoneManifest ('compile_zone' with carved roads/foundations/terraces/openings, trim-sheet modular kits, socket snapping, TrimeshBvh, NavMesh, KTX2, and Stage-A validation), or apply terrain site operations ('strip', 'grade', 'corridor', 'footprint', or 'carve_path').",
            terrain_tool_schema(),
            false,
        ),
    ]
}

fn architecture_tool_schema() -> Value {
    let mut props = Map::new();
    let part_a = json!({
        "kind": {
            "type": "string",
            "enum": ["wall", "stairs", "stair_flights", "roof", "catenary_cable", "modular_kit"],
            "description": "Architectural element to construct."
        },
        "nodes": {
            "type": "array",
            "minItems": 2,
            "maxItems": 16,
            "items": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2
            },
            "description": "Ordered 2D [x, y] wall centerline nodes for kind='wall'."
        },
        "segments": {
            "type": "array",
            "minItems": 1,
            "maxItems": 24,
            "items": {
                "type": "array",
                "items": { "type": "integer", "minimum": 0 },
                "minItems": 2,
                "maxItems": 2
            },
            "description": "Optional [a, b] node index pairs for kind='wall'; auto-connects sequentially when omitted."
        },
        "closed": {
            "type": "boolean",
            "default": false,
            "description": "Close the sequential wall loop (n-1 -> 0) when 'segments' is omitted."
        },
        "thickness": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Wall thickness (default 0.3) or roof slab thickness (default 0.25)."
        },
        "base_elevation": {
            "type": "number",
            "default": 0.0,
            "description": "Wall bottom Z elevation for kind='wall'."
        },
        "top_elevation": {
            "type": "number",
            "description": "Wall top Z elevation for kind='wall' (defaults to base_elevation + height)."
        },
        "height": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Wall height (default 3.0) or stair rise (default 2.5) when top/end_elevation is omitted."
        },
        "openings": {
            "type": "array",
            "maxItems": 16,
            "description": "Optional rectangular door/window openings for kind='wall'.",
            "items": {
                "type": "object",
                "properties": {
                    "segment": { "type": "integer", "minimum": 0, "default": 0 },
                    "position_fraction": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                    "position_distance": { "type": "number" },
                    "width": { "type": "number", "exclusiveMinimum": 0.0 },
                    "sill": { "type": "number", "minimum": 0.0, "default": 0.0 },
                    "height": { "type": "number", "exclusiveMinimum": 0.0 }
                },
                "required": ["width", "height"],
                "additionalProperties": false
            }
        },
        "origin": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 2,
            "maxItems": 2,
            "default": [0.0, 0.0],
            "description": "2D [x, y] start origin for stairs or stair_flights."
        },
        "direction": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 2,
            "maxItems": 2,
            "default": [1.0, 0.0],
            "description": "2D [dx, dy] run direction for stairs or stair_flights."
        },
        "start_elevation": { "type": "number", "default": 0.0 },
        "end_elevation": { "type": "number", "description": "Upper landing Z elevation (defaults to start_elevation + height)." },
        "width": { "type": "number", "exclusiveMinimum": 0.0, "default": 1.5 },
        "riser_count": { "type": "integer", "minimum": 1, "maximum": 29, "default": 8 },
        "flight_riser_counts": {
            "type": "array",
            "items": { "type": "integer", "minimum": 1, "maximum": 32 },
            "minItems": 2,
            "maxItems": 2,
            "default": [4, 4],
            "description": "Two-flight riser counts [n1, n2] for kind='stair_flights'."
        },
        "turn": {
            "type": "string",
            "enum": ["left_quarter", "right_quarter", "left_half", "right_half"],
            "default": "left_quarter",
            "description": "Landing turn direction for kind='stair_flights'."
        },
        "tread_depth": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.3 },
        "bottom_elevation": { "type": "number", "description": "Solid underside Z elevation (defaults to start_elevation - 0.5)." },
        "start_landing": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.8 },
        "end_landing": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.8 }
    });
    let part_b = json!({
        "style": {
            "type": "string",
            "enum": ["gable", "shed", "hip", "smooth_tube", "chain_links"],
            "description": "Roof profile style for kind='roof' (gable, shed, hip; default gable) or cable style for kind='catenary_cable' (smooth_tube, chain_links; default smooth_tube)."
        },
        "min": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 2,
            "maxItems": 2,
            "default": [0.0, 0.0],
            "description": "Footprint minimum XY corner for kind='roof'."
        },
        "size": {
            "type": "array",
            "items": { "type": "number", "exclusiveMinimum": 0.0 },
            "minItems": 2,
            "maxItems": 2,
            "default": [8.0, 6.0],
            "description": "Rectangular footprint [width, depth] for kind='roof'."
        },
        "joined_wings": {
            "type": "object",
            "description": "Optional L-shaped joined gable wings footprint for kind='roof'.",
            "properties": {
                "main_length": { "type": "number", "exclusiveMinimum": 0.0 },
                "main_depth": { "type": "number", "exclusiveMinimum": 0.0 },
                "wing_width": { "type": "number", "exclusiveMinimum": 0.0 },
                "wing_length": { "type": "number", "exclusiveMinimum": 0.0 }
            },
            "required": ["main_length", "main_depth", "wing_width", "wing_length"],
            "additionalProperties": false
        },
        "eave_height": { "type": "number", "default": 3.0 },
        "pitch": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.5 },
        "overhang": { "type": "number", "minimum": 0.0, "default": 0.4 },
        "start": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "default": [-2.0, 0.0, 2.0],
            "description": "3D [x, y, z] start anchor for kind='catenary_cable'."
        },
        "end": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "default": [2.0, 0.0, 2.0],
            "description": "3D [x, y, z] end anchor for kind='catenary_cable'."
        },
        "sag": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 50.0,
            "default": 0.6,
            "description": "Midpoint gravity sag drop along -Z for kind='catenary_cable'."
        },
        "radius": {
            "type": "number",
            "minimum": 0.0001,
            "maximum": 5.0,
            "default": 0.04,
            "description": "Tube radius or chain link thickness for kind='catenary_cable'."
        },
        "cable_segments": {
            "type": "integer",
            "minimum": 4,
            "maximum": 64,
            "default": 16,
            "description": "Longitudinal curve subdivisions or link count (4..=64) for kind='catenary_cable'."
        },
        "radial_sides": {
            "type": "integer",
            "minimum": 3,
            "maximum": 16,
            "default": 8,
            "description": "Cross-section radial sides (3..=16) for smooth_tube kind='catenary_cable'."
        },
        "capped": {
            "type": "boolean",
            "default": true,
            "description": "Close tube ends with triangle fans for kind='catenary_cable'."
        },
        "replace": {
            "type": "boolean",
            "default": false,
            "description": "Replace existing document mesh (true) or append alongside existing geometry (false, default) for kind='catenary_cable'."
        },
        "material": { "type": "integer", "minimum": 0, "default": 0 },
        "output_prefix": { "type": "string" },
        "prepare_only": { "type": "boolean", "default": false },
        "expected_revision": { "type": "integer", "minimum": 0 },
        "request_id": { "type": "string" },
        "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
    });
    let part_c = json!({
        "grid_size": {
            "type": "number",
            "minimum": 0.5,
            "maximum": 16.0,
            "default": 2.0,
            "description": "Horizontal XY snapping grid size in meters (0.5..=16.0) for kind='modular_kit'."
        },
        "wall_height": {
            "type": "number",
            "minimum": 1.0,
            "maximum": 16.0,
            "default": 3.0,
            "description": "Wall & archway height in meters (1.0..=16.0) for kind='modular_kit'."
        },
        "wall_thickness": {
            "type": "number",
            "minimum": 0.05,
            "maximum": 2.0,
            "default": 0.35,
            "description": "Wall thickness in meters (0.05..=2.0, < grid_size * 0.45) for kind='modular_kit'."
        },
        "pieces": {
            "type": "array",
            "minItems": 1,
            "maxItems": 7,
            "items": {
                "type": "string",
                "enum": ["wall", "archway", "doorway", "corner", "floor_tile", "pillar", "stairs"]
            },
            "description": "Subset of modular piece kinds to generate for kind='modular_kit' (defaults to all 7)."
        },
        "material_preset": {
            "type": "string",
            "enum": ["painted_metal", "brushed_metal", "weathered_stone", "wood_grain", "concrete", "scifi_panel"],
            "default": "weathered_stone",
            "description": "Procedural PBR trim-sheet preset for kind='modular_kit'."
        },
        "top_coat": {
            "description": "Optional directional top-coat weathering layer ('snow', 'moss', 'dust', 'rust_streaks', 'none', or null) for kind='modular_kit'.",
            "oneOf": [
                { "type": "string", "enum": ["snow", "moss", "dust", "rust_streaks", "none"] },
                { "type": "null" }
            ]
        },
        "top_coat_amount": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "default": 0.35,
            "description": "Top-coat blend intensity (0.0..=1.0) for kind='modular_kit'."
        },
        "texture_resolution": {
            "type": "integer",
            "minimum": 64,
            "maximum": 1024,
            "default": 128,
            "description": "Shared trim-sheet PBR texture resolution in pixels (64..=1024) for kind='modular_kit'."
        },
        "material_name": {
            "type": "string",
            "default": "modular_kit_trim",
            "description": "Shared slot-0 PBR material name for kind='modular_kit'."
        },
        "scene_name": {
            "type": "string",
            "default": "modular_kit_layout",
            "description": "Packed courtyard scene name for kind='modular_kit'."
        },
        "export_moldpack_path": {
            "type": "string",
            "description": "Optional filesystem path to atomically write an indexed MOLDPAK1 streaming pack for kind='modular_kit'."
        },
        "export_glb_path": {
            "type": "string",
            "description": "Optional filesystem path to atomically write a 1-draw-call bundled .glb for kind='modular_kit'."
        }
    });
    if let Value::Object(m) = part_a {
        props.extend(m);
    }
    if let Value::Object(m) = part_b {
        props.extend(m);
    }
    if let Value::Object(m) = part_c {
        props.extend(m);
    }
    json!({
        "type": "object",
        "properties": Value::Object(props),
        "required": ["kind"],
        "additionalProperties": false
    })
}

fn terrain_tool_schema() -> Value {
    let mut props = Map::new();
    let part_a = json!({
        "kind": {
            "type": "string",
            "enum": ["heightfield", "tiled_heightfield", "compile_zone", "strip", "grade", "corridor", "footprint", "carve_path"],
            "description": "Terrain creation, declarative zone compilation ('compile_zone'), or site-work operation."
        },
        "target": {
            "type": "string",
            "description": "Optional face selection/output role for strip/grade/corridor/footprint; auto-selects upward-facing terrain faces (nz > 0.1) when omitted."
        },
        "size": {
            "type": "array",
            "items": { "type": "number", "exclusiveMinimum": 0.0 },
            "minItems": 2,
            "maxItems": 2,
            "default": [16.0, 16.0],
            "description": "XY terrain extents [width, depth] for kind='heightfield'."
        },
        "divisions": {
            "type": "array",
            "items": { "type": "integer", "minimum": 1, "maximum": 32 },
            "minItems": 2,
            "maxItems": 2,
            "default": [10, 10],
            "description": "XY grid cell divisions [nx, ny] (each 1..=32) for kind='heightfield'."
        },
        "heights": {
            "type": "array",
            "items": { "type": "number" },
            "description": "Optional explicit row-major vertex heights ((nx+1)*(ny+1)) for kind='heightfield'."
        },
        "preset": {
            "type": "string",
            "enum": ["flat", "rolling_hills", "ridge", "valley"],
            "default": "rolling_hills",
            "description": "Procedural elevation preset when 'heights' is omitted."
        },
        "amplitude": { "type": "number", "default": 1.2 },
        "solid": { "type": "boolean", "default": false, "description": "Extrude a closed solid base below the heightfield when 'base' is omitted." },
        "base": { "type": "number", "description": "Optional explicit solid base Z elevation below all heightfield vertices." },
        "origin": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "default": [0.0, 0.0, 0.0],
            "description": "Center [x, y, z] of the terrain heightfield (default [0, 0, 0] spans [-width/2..width/2, -depth/2..depth/2])."
        },
        "path": {
            "type": "array",
            "minItems": 2,
            "items": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2
            },
            "description": "2D XY polyline points for kind='strip'."
        },
        "width": { "type": "number", "exclusiveMinimum": 0.0, "description": "Strip width (default 1.0) or corridor width (default 1.2)." },
        "thickness": { "type": "number", "exclusiveMinimum": 0.0, "description": "Optional solid thickness for kind='strip' or 'corridor'." },
        "vertical_offset": { "type": "number", "description": "Vertical Z offset (default 0.05 for strip, 0.0 for corridor/footprint)." },
        "miter_limit": { "type": "number", "minimum": 1.0, "default": 4.0 },
        "footprint": {
            "type": "array",
            "minItems": 3,
            "items": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2
            },
            "description": "CCW 2D polygon vertices for kind='grade' (convex, 3..=16) or kind='footprint' (3..=32)."
        },
        "transition": {
            "type": "array",
            "minItems": 3,
            "items": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2
            },
            "description": "Optional outer transition CCW polygon for kind='grade'; auto-scaled around centroid when omitted."
        },
        "transition_margin": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "default": 1.5,
            "description": "Outward margin used to auto-scale 'footprint' around its centroid when 'transition' is omitted."
        }
    });
    let part_b = json!({
        "elevation": { "type": "number", "description": "Constant target elevation z0 for kind='grade' (shorthand for plane=[z0, 0, 0])." },
        "plane": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "description": "Target grading plane [z0, dx, dy] for kind='grade'."
        },
        "max_displacement": { "type": "number", "exclusiveMinimum": 0.0, "default": 10.0 },
        "points": {
            "type": "array",
            "minItems": 2,
            "maxItems": 16,
            "items": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2
            },
            "description": "2D XY centerline points for kind='corridor'."
        },
        "elevations": {
            "type": "array",
            "minItems": 2,
            "maxItems": 16,
            "items": { "type": "number" },
            "description": "Absolute centerline Z elevations matching 'points' for kind='corridor'."
        },
        "turn_radius": { "type": "number", "exclusiveMinimum": 0.0, "description": "Optional rounded turn radius (> width/2) for non-collinear interior corridor bends." },
        "turn_segments": { "type": "integer", "minimum": 1, "maximum": 16, "default": 4 },
        "top_elevation": { "type": "number", "description": "Constant top Z elevation for kind='footprint' (shorthand for top_plane=[z0, 0, 0])." },
        "top_plane": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "description": "Top plane [z0, dx, dy] for kind='footprint'."
        },
        "carve_kind": {
            "type": "string",
            "enum": ["road", "river", "plateau"],
            "default": "road",
            "description": "Carving profile kind for kind='carve_path'."
        },
        "path_points": {
            "type": "array",
            "minItems": 1,
            "items": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 2,
                "maxItems": 2
            },
            "description": "2D XY polyline/center points [[x, y], ...] for kind='carve_path'."
        },
        "path_width": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Carved path/plateau width for kind='carve_path'."
        },
        "bank_falloff": {
            "type": "number",
            "minimum": 0.0,
            "description": "Smooth bank transition width outside path_width for kind='carve_path'."
        },
        "depth": {
            "type": "number",
            "description": "Carve depth for kind='carve_path' (e.g. river channel or road recess depth)."
        },
        "target_elevation": {
            "type": "number",
            "description": "Optional explicit target Z elevation for kind='carve_path' (e.g. road grade or plateau height)."
        },
        "paint_vertex_colors": {
            "type": "boolean",
            "default": true,
            "description": "Paint terrain splat COLOR_0 vertex colors along the carved path for kind='carve_path'."
        },
        "material": { "type": "integer", "minimum": 0, "default": 0 },
        "output_prefix": { "type": "string" },
        "prepare_only": { "type": "boolean", "default": false },
        "expected_revision": { "type": "integer", "minimum": 0 },
        "request_id": { "type": "string" },
        "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
    });
    let part_c = json!({
        "zone_manifest": {
            "type": "object",
            "description": "Optional declarative ZoneManifest JSON object for kind='compile_zone' (defaults to ZoneManifest::ribstone_reach_sample() when omitted)."
        },
        "export_report_path": {
            "type": "string",
            "description": "Optional filesystem path to write the JSON ZoneCompileReport for kind='compile_zone'."
        },
        "tiles_x": {
            "type": "integer",
            "minimum": 1,
            "maximum": 16,
            "default": 2,
            "description": "Number of streaming terrain tiles along X (1..=16) for kind='tiled_heightfield'."
        },
        "tiles_y": {
            "type": "integer",
            "minimum": 1,
            "maximum": 16,
            "default": 2,
            "description": "Number of streaming terrain tiles along Y (1..=16) for kind='tiled_heightfield'."
        },
        "tile_size": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "maximum": 1024.0,
            "default": 8.0,
            "description": "World-space XY width and depth of each square tile in meters for kind='tiled_heightfield'."
        },
        "subdivisions_per_tile": {
            "type": "integer",
            "minimum": 2,
            "maximum": 64,
            "default": 8,
            "description": "Grid cell subdivisions per tile edge (2..=64) for kind='tiled_heightfield'."
        },
        "height_scale": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1024.0,
            "default": 1.6,
            "description": "Procedural fBM + ridge elevation scale in meters for kind='tiled_heightfield'."
        },
        "seed": {
            "type": "integer",
            "minimum": 0,
            "default": 42,
            "description": "Deterministic world-space terrain noise seed for kind='tiled_heightfield'."
        },
        "path_depth": {
            "type": "number",
            "default": 0.85,
            "description": "Spline carving depth for kind='tiled_heightfield'."
        },
        "path_bank_slope": {
            "type": "number",
            "minimum": 0.0,
            "default": 0.75,
            "description": "Smooth bank transition slope for spline carving in kind='tiled_heightfield'."
        },
        "vertex_color_mode": {
            "description": "Continuous COLOR_0 vertex color mode across tile borders ('ambient_occlusion', 'curvature', 'terrain_splat', 'packed_utility', 'none', or null; default 'terrain_splat') for kind='tiled_heightfield'.",
            "oneOf": [
                { "type": "string", "enum": ["ambient_occlusion", "curvature", "terrain_splat", "packed_utility", "none"] },
                { "type": "null" }
            ]
        },
        "material_preset": {
            "type": "string",
            "enum": ["painted_metal", "brushed_metal", "weathered_stone", "wood_grain", "concrete", "scifi_panel"],
            "default": "weathered_stone",
            "description": "Shared tileable procedural PBR material preset for kind='tiled_heightfield'."
        },
        "top_coat": {
            "description": "Optional directional top-coat layer ('snow', 'moss', 'dust', 'rust_streaks', 'none', or null) for kind='tiled_heightfield'.",
            "oneOf": [
                { "type": "string", "enum": ["snow", "moss", "dust", "rust_streaks", "none"] },
                { "type": "null" }
            ]
        },
        "texture_resolution": {
            "type": "integer",
            "minimum": 64,
            "maximum": 1024,
            "default": 128,
            "description": "Shared PBR texture resolution in pixels (64..=1024) for kind='tiled_heightfield'."
        },
        "lod_ratios": {
            "type": "array",
            "maxItems": 8,
            "items": { "type": "number", "minimum": 0.05, "exclusiveMaximum": 1.0 },
            "default": [0.5],
            "description": "Optional per-tile QEM LOD reduction ratios (each in [0.05, 1.0)) for kind='tiled_heightfield'."
        },
        "build_colliders": {
            "type": "boolean",
            "default": true,
            "description": "Generate per-tile UCX convex collision hulls inside the MOLDPAK1 pack for kind='tiled_heightfield'."
        },
        "scene_name": {
            "type": "string",
            "default": "tiled_terrain",
            "description": "Streaming PackScene name inside MOLDPAK1 for kind='tiled_heightfield'."
        },
        "export_moldpack_path": {
            "type": "string",
            "description": "Optional filesystem path to atomically write the indexed MOLDPAK1 streaming terrain pack for kind='tiled_heightfield'."
        }
    });
    if let Value::Object(m) = part_a {
        props.extend(m);
    }
    if let Value::Object(m) = part_b {
        props.extend(m);
    }
    if let Value::Object(m) = part_c {
        props.extend(m);
    }
    json!({
        "type": "object",
        "properties": Value::Object(props),
        "required": ["kind"],
        "additionalProperties": false
    })
}

fn foliage_tool_schema() -> Value {
    let mut props = Map::new();
    let part_a = json!({
        "kind": {
            "type": "string",
            "enum": ["tree_fork", "leaf", "frond", "rosette", "root_flare", "foliage_cards"],
            "description": "Botanical structure to construct."
        },
        "origin": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, 0.0] },
        "trunk_height": { "type": "number", "exclusiveMinimum": 0.0, "default": 3.0 },
        "branch_height": { "type": "number", "exclusiveMinimum": 0.0, "default": 2.5 },
        "branch_spread": { "type": "number", "exclusiveMinimum": 0.0, "default": 2.2 },
        "trunk_radius": { "type": "number", "exclusiveMinimum": 0.0, "description": "Trunk radius (default 0.25 for tree_fork, 0.4 for root_flare)." },
        "tip_radius": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.10 },
        "radial_segments": { "type": "integer", "minimum": 4, "maximum": 128, "description": "Radial ring segments (even 4..=16 default 8 for tree_fork; 8..=128 default 16 for root_flare)." },
        "collar_segments": { "type": "integer", "minimum": 1, "maximum": 8, "default": 3 },
        "stations": {
            "type": "array",
            "minItems": 2,
            "maxItems": 64,
            "description": "Optional explicit leaf blade stations for kind='leaf'.",
            "items": {
                "type": "object",
                "properties": {
                    "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "width": { "type": "number", "minimum": 0.0 },
                    "camber": { "type": "number", "default": 0.0 },
                    "twist": { "type": "number", "default": 0.0 }
                },
                "required": ["position", "width"],
                "additionalProperties": false
            }
        },
        "length": { "type": "number", "exclusiveMinimum": 0.0, "description": "Blade length (default 1.2 for leaf) or frond rachis length (default 4.0 for frond)." },
        "width": { "type": "number", "exclusiveMinimum": 0.0, "description": "Max blade width (default 0.5 for leaf, 0.14 for rosette)." },
        "camber": { "type": "number", "description": "Center ridge height (default 0.06 for leaf)." },
        "twist": { "type": "number", "description": "Axial twist in radians (default 0.1 for leaf, 0.0 for rosette)." },
        "tip": { "type": "string", "enum": ["pointed", "rounded"], "default": "pointed" },
        "up": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, 1.0] },
        "direction": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 1.0, 0.0], "description": "Forward direction for kind='frond'." }
    });
    let part_b = json!({
        "arch": { "type": "number", "default": 0.25 },
        "rachis_width": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.12 },
        "leaflet_pairs": { "type": "integer", "minimum": 1, "maximum": 16, "default": 4 },
        "arrangement": { "type": "string", "enum": ["paired", "alternating"], "default": "paired" },
        "leaflet_length": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.9 },
        "leaflet_width": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.35 },
        "taper": { "type": "number", "exclusiveMinimum": 0.0, "maximum": 1.0, "default": 0.5 },
        "forward_angle": { "type": "number", "default": 0.15, "description": "Leaflet forward angle in radians for kind='frond'." },
        "leaflet_camber": { "type": "number", "default": 0.05 },
        "base_radius": { "type": "number", "exclusiveMinimum": 0.0, "description": "Base radius (default 0.12 for rosette, 0.85 for root_flare)." },
        "blade_count": { "type": "integer", "minimum": 2, "maximum": 16, "default": 5 },
        "height": { "type": "number", "exclusiveMinimum": 0.0, "description": "Blade height (default 0.8 for rosette) or buttress height (default 2.0 for root_flare)." },
        "lean": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.35 },
        "curl": { "type": "number", "default": 0.06 },
        "segments": { "type": "integer", "minimum": 2, "maximum": 32, "default": 6, "description": "Even blade segments (2..=32) for kind='rosette'." },
        "lobe_count": { "type": "integer", "minimum": 0, "maximum": 16, "default": 4 },
        "lobe_reach": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.65 },
        "height_segments": { "type": "integer", "minimum": 1, "maximum": 16, "default": 4 },
        "cap_top": { "type": "boolean", "default": true },
        "rotation": { "type": "number", "default": 0.0, "description": "Base rotation in radians for kind='root_flare'." },
        "material": { "type": "integer", "minimum": 0, "default": 0 },
        "output_prefix": { "type": "string" },
        "prepare_only": { "type": "boolean", "default": false },
        "expected_revision": { "type": "integer", "minimum": 0 },
        "request_id": { "type": "string" },
        "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
    });
    let part_c = json!({
        "card_kind": {
            "type": "string",
            "enum": ["grass_tuft", "fern_cluster", "leaf_sprig", "bush_cluster"],
            "default": "grass_tuft",
            "description": "Alpha-cutout botanical silhouette preset for kind='foliage_cards'."
        },
        "card_count": {
            "type": "integer",
            "minimum": 1,
            "maximum": 12,
            "default": 4,
            "description": "Number of radially fanned curved cards (1..=12) for kind='foliage_cards'."
        },
        "card_width": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "default": 0.6,
            "description": "Radial width of each card for kind='foliage_cards'."
        },
        "card_height": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "default": 0.7,
            "description": "Height of each card for kind='foliage_cards'."
        },
        "texture_resolution": {
            "type": "integer",
            "minimum": 64,
            "maximum": 512,
            "default": 128,
            "description": "Square RGBA PNG alpha-mask resolution in pixels (64..=512) for kind='foliage_cards'."
        },
        "seed": {
            "type": "integer",
            "minimum": 0,
            "default": 1,
            "description": "Deterministic procedural variation seed for kind='foliage_cards'."
        },
        "base_color": {
            "type": "array",
            "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
            "minItems": 3,
            "maxItems": 3,
            "description": "Optional linear [r, g, b] tint override in 0..=1 for kind='foliage_cards'."
        },
        "replace": {
            "type": "boolean",
            "default": true,
            "description": "Replace existing document mesh (true, default) or append (false) for kind='foliage_cards'."
        }
    });
    if let Value::Object(m) = part_a {
        props.extend(m);
    }
    if let Value::Object(m) = part_b {
        props.extend(m);
    }
    if let Value::Object(m) = part_c {
        props.extend(m);
    }
    json!({
        "type": "object",
        "properties": Value::Object(props),
        "required": ["kind"],
        "additionalProperties": false
    })
}

pub(super) fn compile_world_verb(
    content: &Content,
    verb: &str,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    match verb {
        "build_architecture" => compile_build_architecture(args),
        "build_foliage" => compile_build_foliage(args),
        "build_terrain" => compile_build_terrain(content, args),
        other => Err(format!("unknown world modeling verb {other:?}").into()),
    }
}

fn optional_vec2_f64(obj: &Map<String, Value>, key: &str) -> Result<Option<[f64; 2]>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let arr: [f64; 2] = serde_json::from_value(v.clone())
                .map_err(|e| format!("field {key:?} must be a [x, y] numeric array: {e}"))?;
            if arr.iter().any(|x| !x.is_finite()) {
                return Err(format!("field {key:?} must contain finite numbers").into());
            }
            Ok(Some(arr))
        }
    }
}

fn parse_points_2d(args: &Map<String, Value>, key: &str, min_len: usize) -> Result<Vec<[f64; 2]>> {
    let val = args
        .get(key)
        .filter(|v| !v.is_null())
        .ok_or_else(|| format!("missing required {key:?} array of [x, y] points"))?;
    let pts: Vec<[f64; 2]> = serde_json::from_value(val.clone())
        .map_err(|e| format!("field {key:?} must be an array of [x, y] points: {e}"))?;
    if pts.len() < min_len {
        return Err(format!(
            "field {key:?} requires at least {min_len} points (got {})",
            pts.len()
        )
        .into());
    }
    if pts.iter().flatten().any(|v| !v.is_finite()) {
        return Err(format!("field {key:?} must contain finite coordinates").into());
    }
    Ok(pts)
}

fn compile_build_architecture(args: &Map<String, Value>) -> Result<CompiledVerb> {
    let kind = require_str(args, "kind")?;
    let material = optional_u32(args, "material")?.unwrap_or(0);
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let mut extra = Map::new();
    extra.insert("kind".into(), json!(kind));

    let operation = match kind {
        "wall" => {
            let mut nodes = parse_points_2d(args, "nodes", 2)?;
            let closed = optional_bool(args, "closed", false)?;
            let segments: Vec<[u32; 2]> = match args.get("segments").filter(|v| !v.is_null()) {
                Some(v) => serde_json::from_value(v.clone()).map_err(|e| {
                    format!("build_architecture 'segments' must be [[a, b], ...]: {e}")
                })?,
                None => {
                    if closed && nodes.len() >= 4 && nodes.first() == nodes.last() {
                        nodes.pop();
                    }
                    let n = nodes.len();
                    if closed && n < 3 {
                        return Err("closed wall path requires at least 3 distinct nodes".into());
                    }
                    let mut segs = Vec::with_capacity(if closed { n } else { n - 1 });
                    for i in 0..n - 1 {
                        segs.push([i as u32, (i + 1) as u32]);
                    }
                    if closed {
                        segs.push([(n - 1) as u32, 0]);
                    }
                    segs
                }
            };

            let thickness = optional_f64(args, "thickness")?.unwrap_or(0.3);
            let base_elevation = optional_f64(args, "base_elevation")?.unwrap_or(0.0);
            let top_elevation = match optional_f64(args, "top_elevation")? {
                Some(top) => top,
                None => base_elevation + optional_f64(args, "height")?.unwrap_or(3.0),
            };

            let mut openings = Vec::new();
            if let Some(openings_val) = args.get("openings").filter(|v| !v.is_null()) {
                let arr = openings_val
                    .as_array()
                    .ok_or("build_architecture 'openings' must be an array")?;
                for (idx, item) in arr.iter().enumerate() {
                    let obj = item
                        .as_object()
                        .ok_or_else(|| format!("openings[{idx}] must be an object"))?;
                    let segment = optional_u32(obj, "segment")?.unwrap_or(0);
                    let frac = optional_f64(obj, "position_fraction")?;
                    let dist = optional_f64(obj, "position_distance")?;
                    let position = match (frac, dist) {
                        (Some(_), Some(_)) => {
                            return Err(format!(
                                "openings[{idx}] accepts either 'position_fraction' or 'position_distance', not both"
                            )
                            .into());
                        }
                        (Some(value), None) => WallOpeningPosition::Fraction { value },
                        (None, Some(value)) => WallOpeningPosition::Distance { value },
                        (None, None) => WallOpeningPosition::Fraction { value: 0.5 },
                    };
                    let width = require_f64(obj, "width")?;
                    let sill = optional_f64(obj, "sill")?.unwrap_or(0.0);
                    let height = require_f64(obj, "height")?;
                    openings.push(WallOpening {
                        segment,
                        position,
                        width,
                        sill,
                        height,
                    });
                }
            }

            extra.insert("node_count".into(), json!(nodes.len()));
            extra.insert("segment_count".into(), json!(segments.len()));
            extra.insert("opening_count".into(), json!(openings.len()));
            Operation::WallPath {
                params: WallPathParams {
                    nodes,
                    segments,
                    thickness,
                    base_elevation,
                    top_elevation,
                    openings,
                    material,
                },
            }
        }
        "stairs" => {
            let origin = optional_vec2_f64(args, "origin")?.unwrap_or([0.0, 0.0]);
            let direction = optional_vec2_f64(args, "direction")?.unwrap_or([1.0, 0.0]);
            let start_elevation = optional_f64(args, "start_elevation")?.unwrap_or(0.0);
            let end_elevation = match optional_f64(args, "end_elevation")? {
                Some(end) => end,
                None => start_elevation + optional_f64(args, "height")?.unwrap_or(2.5),
            };
            let width = optional_f64(args, "width")?.unwrap_or(1.5);
            let riser_count = optional_u32(args, "riser_count")?.unwrap_or(8);
            let tread_depth = optional_f64(args, "tread_depth")?.unwrap_or(0.3);
            let bottom_elevation =
                optional_f64(args, "bottom_elevation")?.unwrap_or(start_elevation - 0.5);
            let start_landing = optional_f64(args, "start_landing")?.unwrap_or(0.8);
            let end_landing = optional_f64(args, "end_landing")?.unwrap_or(0.8);

            extra.insert("riser_count".into(), json!(riser_count));
            extra.insert("width".into(), json!(width));
            Operation::Stairs {
                params: StairsParams {
                    origin,
                    direction,
                    start_elevation,
                    end_elevation,
                    width,
                    riser_count,
                    tread_depth,
                    bottom_elevation,
                    start_landing,
                    end_landing,
                    material,
                },
            }
        }
        "stair_flights" => {
            let origin = optional_vec2_f64(args, "origin")?.unwrap_or([0.0, 0.0]);
            let direction = optional_vec2_f64(args, "direction")?.unwrap_or([1.0, 0.0]);
            let start_elevation = optional_f64(args, "start_elevation")?.unwrap_or(0.0);
            let end_elevation = match optional_f64(args, "end_elevation")? {
                Some(end) => end,
                None => start_elevation + optional_f64(args, "height")?.unwrap_or(2.5),
            };
            let width = optional_f64(args, "width")?.unwrap_or(1.5);
            let flight_riser_counts: [u32; 2] =
                match args.get("flight_riser_counts").filter(|v| !v.is_null()) {
                    Some(v) => serde_json::from_value(v.clone()).map_err(|e| {
                        format!("field \"flight_riser_counts\" must be [n1, n2]: {e}")
                    })?,
                    None => [4, 4],
                };
            let tread_depth = optional_f64(args, "tread_depth")?.unwrap_or(0.3);
            let bottom_elevation =
                optional_f64(args, "bottom_elevation")?.unwrap_or(start_elevation - 0.5);
            let start_landing = optional_f64(args, "start_landing")?.unwrap_or(0.8);
            let end_landing = optional_f64(args, "end_landing")?.unwrap_or(0.8);
            let turn_str = optional_str(args, "turn")?.unwrap_or("left_quarter");
            let turn = match turn_str {
                "left_quarter" => StairTurn::LeftQuarter,
                "right_quarter" => StairTurn::RightQuarter,
                "left_half" => StairTurn::LeftHalf,
                "right_half" => StairTurn::RightHalf,
                other => {
                    return Err(format!(
                        "invalid stair_flights turn {other:?}; expected left_quarter, right_quarter, left_half, or right_half"
                    )
                    .into());
                }
            };

            extra.insert("flight_riser_counts".into(), json!(flight_riser_counts));
            extra.insert("turn".into(), json!(turn_str));
            Operation::StairFlights {
                params: StairFlightsParams {
                    origin,
                    direction,
                    start_elevation,
                    end_elevation,
                    width,
                    flight_riser_counts,
                    tread_depth,
                    bottom_elevation,
                    start_landing,
                    end_landing,
                    turn,
                    material,
                },
            }
        }
        "roof" => {
            let style_str = optional_str(args, "style")?.unwrap_or("gable");
            let style = match style_str {
                "gable" => RoofStyle::Gable,
                "shed" => RoofStyle::Shed,
                "hip" => RoofStyle::Hip,
                other => {
                    return Err(format!(
                        "invalid roof style {other:?}; expected gable, shed, or hip"
                    )
                    .into());
                }
            };
            let min = optional_vec2_f64(args, "min")?.unwrap_or([0.0, 0.0]);
            let footprint =
                if let Some(wings_val) = args.get("joined_wings").filter(|v| !v.is_null()) {
                    let wings = wings_val
                        .as_object()
                        .ok_or("build_architecture 'joined_wings' must be an object")?;
                    RoofFootprint::JoinedWings {
                        min,
                        main_length: require_f64(wings, "main_length")?,
                        main_depth: require_f64(wings, "main_depth")?,
                        wing_width: require_f64(wings, "wing_width")?,
                        wing_length: require_f64(wings, "wing_length")?,
                    }
                } else {
                    let size = optional_vec2_f64(args, "size")?.unwrap_or([8.0, 6.0]);
                    RoofFootprint::Rectangle { min, size }
                };
            let eave_height = optional_f64(args, "eave_height")?.unwrap_or(3.0);
            let pitch = optional_f64(args, "pitch")?.unwrap_or(0.5);
            let thickness = optional_f64(args, "thickness")?.unwrap_or(0.25);
            let overhang = optional_f64(args, "overhang")?.unwrap_or(0.4);

            extra.insert("style".into(), json!(style_str));
            Operation::BuildingRoof {
                params: BuildingRoofParams {
                    footprint,
                    style,
                    eave_height,
                    pitch,
                    thickness,
                    overhang,
                    material,
                },
            }
        }
        "catenary_cable" => {
            let defaults = CatenaryCableOptions::default();
            let start = match optional_vec3_f64(args, "start")? {
                Some(v) => to_f32_vec3(v, "catenary_cable start")?,
                None => defaults.start,
            };
            let end = match optional_vec3_f64(args, "end")? {
                Some(v) => to_f32_vec3(v, "catenary_cable end")?,
                None => defaults.end,
            };
            let sag = match optional_f64(args, "sag")? {
                Some(v) => {
                    let f = v as f32;
                    if !f.is_finite() {
                        return Err("catenary_cable 'sag' exceeds finite f32 range".into());
                    }
                    f
                }
                None => defaults.sag,
            };
            let radius = match optional_f64(args, "radius")? {
                Some(v) => {
                    let f = v as f32;
                    if !f.is_finite() {
                        return Err("catenary_cable 'radius' exceeds finite f32 range".into());
                    }
                    f
                }
                None => defaults.radius,
            };
            let segments = optional_u32(args, "cable_segments")?.unwrap_or(defaults.segments);
            let radial_sides = optional_u32(args, "radial_sides")?.unwrap_or(defaults.radial_sides);
            let style_str = optional_str(args, "style")?.unwrap_or("smooth_tube");
            let style = match style_str {
                "smooth_tube" => CableStyle::SmoothTube,
                "chain_links" => CableStyle::ChainLinks,
                other => {
                    return Err(format!(
                        "invalid catenary_cable style {other:?}; expected smooth_tube or chain_links"
                    )
                    .into());
                }
            };
            let capped = optional_bool(args, "capped", defaults.capped)?;
            let replace = optional_bool(args, "replace", false)?;

            let opts = CatenaryCableOptions {
                start,
                end,
                sag,
                radius,
                segments,
                radial_sides,
                style,
                capped,
            };
            let mut cable_mesh = build_catenary_cable(&opts)?;
            if material != 0 {
                for face in cable_mesh.faces.values_mut() {
                    face.material = material;
                }
            }

            extra.insert("style".into(), json!(style_str));
            extra.insert("cable_segments".into(), json!(segments));
            extra.insert("radial_sides".into(), json!(radial_sides));
            extra.insert("sag".into(), json!(sag));
            extra.insert("radius".into(), json!(radius));
            extra.insert("capped".into(), json!(capped));
            extra.insert("replace".into(), json!(replace));
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(cable_mesh),
                replace,
                allow_self_intersections: false,
            })
        }
        "modular_kit" => {
            let opts = parse_modular_kit_options(args)?;
            let output = build_modular_kit(&opts)?;
            let piece_names: Vec<String> = output.pieces.iter().map(|p| p.name.clone()).collect();
            extra.insert("grid_size".into(), json!(opts.grid_size));
            extra.insert("piece_count".into(), json!(output.pieces.len()));
            extra.insert("piece_names".into(), json!(piece_names));
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(output.showcase_mesh),
                replace: true,
                allow_self_intersections: false,
            })
        }
        other => {
            return Err(format!(
                "invalid build_architecture kind {other:?}; expected wall, stairs, stair_flights, roof, catenary_cable, or modular_kit"
            )
            .into());
        }
    };

    Ok(CompiledVerb {
        commands: vec![DocumentCommand::Operation {
            operation,
            output_prefix,
        }],
        extra_metadata: extra,
    })
}

fn compile_build_foliage(args: &Map<String, Value>) -> Result<CompiledVerb> {
    let kind = require_str(args, "kind")?;
    let origin = optional_vec3_f64(args, "origin")?.unwrap_or([0.0, 0.0, 0.0]);
    let material = optional_u32(args, "material")?.unwrap_or(0);
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let mut extra = Map::new();
    extra.insert("kind".into(), json!(kind));

    let operation = match kind {
        "tree_fork" => {
            let trunk_height = optional_f64(args, "trunk_height")?.unwrap_or(3.0);
            let branch_height = optional_f64(args, "branch_height")?.unwrap_or(2.5);
            let branch_spread = optional_f64(args, "branch_spread")?.unwrap_or(2.2);
            let trunk_radius = optional_f64(args, "trunk_radius")?.unwrap_or(0.25);
            let tip_radius = optional_f64(args, "tip_radius")?.unwrap_or(0.10);
            let radial_segments = optional_u32(args, "radial_segments")?.unwrap_or(8);
            let collar_segments = optional_u32(args, "collar_segments")?.unwrap_or(3);

            if trunk_height <= 0.0
                || branch_height <= 0.0
                || branch_spread <= 0.0
                || trunk_radius <= 0.0
                || tip_radius <= 0.0
            {
                return Err(
                    "build_foliage(kind='tree_fork') dimensions and radii must be positive".into(),
                );
            }
            if !(4..=16).contains(&radial_segments) || !radial_segments.is_multiple_of(2) {
                return Err(
                    "build_foliage(kind='tree_fork') 'radial_segments' must be even in 4..=16"
                        .into(),
                );
            }
            if !(1..=8).contains(&collar_segments) {
                return Err(
                    "build_foliage(kind='tree_fork') 'collar_segments' must be in 1..=8".into(),
                );
            }

            let min_mouth = 2.0 * trunk_radius;
            if trunk_height <= min_mouth * 1.02 {
                return Err(format!(
                    "build_foliage(kind='tree_fork') requires trunk_height ({trunk_height}) > 2 * trunk_radius ({min_mouth})"
                )
                .into());
            }

            let half_spread = 0.5 * branch_spread;
            let diag = half_spread.hypot(branch_height);
            if diag <= min_mouth * 1.02 {
                return Err(format!(
                    "build_foliage(kind='tree_fork') branch reach ({diag:.3}) must exceed 2 * trunk_radius ({min_mouth:.3}); increase branch_height or branch_spread"
                )
                .into());
            }

            // Pick a dyadic fraction p / q so mouth distance >= 2 * trunk_radius with exact
            // rational collinearity of (junction, st[0], st[1]) in f64 (via f32-snapped steps).
            let mut chosen: Option<(u32, u32)> = None;
            for q in [2u32, 4, 8, 16, 32, 64] {
                let p = ((min_mouth * 1.02 / diag) * f64::from(q)).ceil() as u32;
                let p = p.max(1);
                if p < q {
                    chosen = Some((p, q));
                    break;
                }
            }
            let (p_mul, q_mul) = chosen.ok_or(
                "build_foliage(kind='tree_fork') branch reach is too close to 2 * trunk_radius",
            )?;

            let cx = f64::from(origin[0] as f32);
            let cy = f64::from(origin[1] as f32);
            let bottom_z = f64::from(origin[2] as f32);
            let cz = f64::from((origin[2] + trunk_height) as f32);
            let step_x = f64::from((half_spread / f64::from(q_mul)) as f32);
            let step_z = f64::from((branch_height / f64::from(q_mul)) as f32);

            let mouth_down = (2.25 * trunk_radius).min(0.5 * (min_mouth + (cz - bottom_z)));
            let mouth_z = cz - mouth_down;
            if mouth_z <= bottom_z {
                return Err(
                    "build_foliage(kind='tree_fork') trunk_height is too small for junction collar"
                        .into(),
                );
            }

            let arm_trunk = BranchNetworkArm {
                stations: vec![
                    BranchNetworkStation {
                        center: [cx, mouth_z],
                        radius: trunk_radius,
                    },
                    BranchNetworkStation {
                        center: [cx, bottom_z],
                        radius: trunk_radius,
                    },
                ],
            };
            let arm_right = BranchNetworkArm {
                stations: vec![
                    BranchNetworkStation {
                        center: [
                            cx + f64::from(p_mul) * step_x,
                            cz + f64::from(p_mul) * step_z,
                        ],
                        radius: trunk_radius,
                    },
                    BranchNetworkStation {
                        center: [
                            cx + f64::from(q_mul) * step_x,
                            cz + f64::from(q_mul) * step_z,
                        ],
                        radius: tip_radius,
                    },
                ],
            };
            let arm_left = BranchNetworkArm {
                stations: vec![
                    BranchNetworkStation {
                        center: [
                            cx - f64::from(p_mul) * step_x,
                            cz + f64::from(p_mul) * step_z,
                        ],
                        radius: trunk_radius,
                    },
                    BranchNetworkStation {
                        center: [
                            cx - f64::from(q_mul) * step_x,
                            cz + f64::from(q_mul) * step_z,
                        ],
                        radius: tip_radius,
                    },
                ],
            };

            extra.insert("radial_segments".into(), json!(radial_segments));
            extra.insert("collar_segments".into(), json!(collar_segments));
            Operation::BranchNetwork {
                params: BranchNetworkParams {
                    junction: [cx, cy, cz],
                    junction_radius: trunk_radius,
                    collar_segments,
                    radial_segments,
                    arms: [arm_trunk, arm_right, arm_left],
                    material,
                },
            }
        }
        "leaf" => {
            let up = optional_vec3_f64(args, "up")?.unwrap_or([0.0, 0.0, 1.0]);
            let tip_str = optional_str(args, "tip")?.unwrap_or("pointed");
            let tip = match tip_str {
                "pointed" => LeafTip::Pointed,
                "rounded" => LeafTip::Rounded,
                other => {
                    return Err(
                        format!("invalid leaf tip {other:?}; expected pointed or rounded").into(),
                    );
                }
            };

            let stations: Vec<LeafStation> = if let Some(st_val) =
                args.get("stations").filter(|v| !v.is_null())
            {
                let arr = st_val
                    .as_array()
                    .ok_or("build_foliage(kind='leaf') 'stations' must be an array")?;
                let mut parsed = Vec::with_capacity(arr.len());
                for (idx, item) in arr.iter().enumerate() {
                    let obj = item
                        .as_object()
                        .ok_or_else(|| format!("stations[{idx}] must be an object"))?;
                    parsed.push(LeafStation {
                        position: parse_vec3_f64(obj, "position")?,
                        width: require_f64(obj, "width")?,
                        camber: optional_f64(obj, "camber")?.unwrap_or(0.0),
                        twist: optional_f64(obj, "twist")?.unwrap_or(0.0),
                    });
                }
                parsed
            } else {
                let length = optional_f64(args, "length")?.unwrap_or(1.2);
                let width = optional_f64(args, "width")?.unwrap_or(0.5);
                let camber = optional_f64(args, "camber")?.unwrap_or(0.06);
                let twist = optional_f64(args, "twist")?.unwrap_or(0.1);
                if length <= 0.0 || width <= 0.0 {
                    return Err(
                        "build_foliage(kind='leaf') 'length' and 'width' must be positive".into(),
                    );
                }
                let unit_up = normalize_f64(up, "leaf up")?;
                let dir = if unit_up[1].abs() > 0.95 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                };
                let profile: [(f64, f64, f64); 5] = match tip {
                    LeafTip::Pointed => [
                        (0.0, 0.18, 0.30),
                        (0.25, 0.78, 0.85),
                        (0.50, 1.00, 1.00),
                        (0.75, 0.62, 0.65),
                        (1.00, 0.00, 0.00),
                    ],
                    LeafTip::Rounded => [
                        (0.0, 0.18, 0.30),
                        (0.25, 0.78, 0.85),
                        (0.50, 1.00, 1.00),
                        (0.75, 0.75, 0.75),
                        (1.00, 0.35, 0.35),
                    ],
                };
                profile
                    .into_iter()
                    .map(|(t, w_scale, c_scale)| LeafStation {
                        position: [
                            origin[0] + dir[0] * length * t,
                            origin[1] + dir[1] * length * t,
                            origin[2] + dir[2] * length * t,
                        ],
                        width: width * w_scale,
                        camber: camber * c_scale,
                        twist: twist * t,
                    })
                    .collect()
            };

            extra.insert("station_count".into(), json!(stations.len()));
            extra.insert("tip".into(), json!(tip_str));
            Operation::LeafBlade {
                params: LeafBladeParams {
                    stations,
                    up,
                    tip,
                    material,
                },
            }
        }
        "frond" => {
            let direction = optional_vec3_f64(args, "direction")?.unwrap_or([0.0, 1.0, 0.0]);
            let up = optional_vec3_f64(args, "up")?.unwrap_or([0.0, 0.0, 1.0]);
            let length = optional_f64(args, "length")?.unwrap_or(4.0);
            let arch = optional_f64(args, "arch")?.unwrap_or(0.25);
            let rachis_width = optional_f64(args, "rachis_width")?.unwrap_or(0.12);
            let leaflet_pairs = optional_u32(args, "leaflet_pairs")?.unwrap_or(4);
            let arr_str = optional_str(args, "arrangement")?.unwrap_or("paired");
            let arrangement = match arr_str {
                "paired" => LeafletArrangement::Paired,
                "alternating" => LeafletArrangement::Alternating,
                other => {
                    return Err(format!(
                        "invalid frond arrangement {other:?}; expected paired or alternating"
                    )
                    .into());
                }
            };
            let leaflet_length = optional_f64(args, "leaflet_length")?.unwrap_or(0.9);
            let leaflet_width = optional_f64(args, "leaflet_width")?.unwrap_or(0.35);
            let taper = optional_f64(args, "taper")?.unwrap_or(0.5);
            let forward_angle = optional_f64(args, "forward_angle")?.unwrap_or(0.15);
            let leaflet_camber = optional_f64(args, "leaflet_camber")?.unwrap_or(0.05);

            if !(1..=16).contains(&leaflet_pairs) {
                return Err("build_foliage(kind='frond') 'leaflet_pairs' must be in 1..=16".into());
            }
            if length <= 0.0 || rachis_width <= 0.0 || leaflet_length <= 0.0 || leaflet_width <= 0.0
            {
                return Err("build_foliage(kind='frond') dimensions must be positive".into());
            }

            let start_fraction = 0.15_f64;
            let end_fraction = 0.85_f64;
            let count = match arrangement {
                LeafletArrangement::Paired => leaflet_pairs as usize,
                LeafletArrangement::Alternating => 2 * leaflet_pairs as usize,
            };
            let end_clearance = 2.0 * start_fraction.min(1.0 - end_fraction) * length;
            let spacing = if count > 1 {
                (end_fraction - start_fraction) * length / (count - 1) as f64
            } else {
                end_clearance
            };
            let max_root_span = (0.65 * spacing).min(0.65 * end_clearance);
            let root_span = (0.5 * leaflet_width).min(max_root_span).max(1e-4);

            extra.insert("leaflet_pairs".into(), json!(leaflet_pairs));
            extra.insert("arrangement".into(), json!(arr_str));
            Operation::Frond {
                params: FrondParams {
                    origin,
                    direction,
                    up,
                    length,
                    arch,
                    rachis_width,
                    leaflet_pairs,
                    arrangement,
                    start_fraction,
                    end_fraction,
                    leaflet_length,
                    leaflet_width,
                    root_span,
                    forward_angle,
                    leaflet_camber,
                    taper,
                    material,
                },
            }
        }
        "rosette" => {
            let base_radius = optional_f64(args, "base_radius")?.unwrap_or(0.12);
            let blade_count = optional_u32(args, "blade_count")?.unwrap_or(5);
            let height = optional_f64(args, "height")?.unwrap_or(0.8);
            let lean = optional_f64(args, "lean")?.unwrap_or(0.35);
            let curl = optional_f64(args, "curl")?.unwrap_or(0.06);
            let width = optional_f64(args, "width")?.unwrap_or(0.14);
            let segments = optional_u32(args, "segments")?.unwrap_or(6);
            let camber = optional_f64(args, "camber")?.unwrap_or(0.15 * width);
            let twist = optional_f64(args, "twist")?.unwrap_or(0.0);

            if !(2..=16).contains(&blade_count) {
                return Err("build_foliage(kind='rosette') 'blade_count' must be in 2..=16".into());
            }
            if !(2..=32).contains(&segments) || !segments.is_multiple_of(2) {
                return Err(
                    "build_foliage(kind='rosette') 'segments' must be even in 2..=32".into(),
                );
            }

            let spread = (0.35 * PI / f64::from(blade_count)).min(0.4);
            let blades: Vec<RosetteBlade> = (0..blade_count)
                .map(|i| RosetteBlade {
                    angle: TAU * f64::from(i) / f64::from(blade_count),
                    spread,
                    lean,
                    height,
                    curl,
                    width,
                    camber,
                    twist,
                })
                .collect();

            extra.insert("blade_count".into(), json!(blade_count));
            extra.insert("segments".into(), json!(segments));
            Operation::PlantRosette {
                params: PlantRosetteParams {
                    origin,
                    base_radius,
                    segments,
                    blades,
                    material,
                },
            }
        }
        "root_flare" => {
            let height = optional_f64(args, "height")?.unwrap_or(2.0);
            let trunk_radius = optional_f64(args, "trunk_radius")?.unwrap_or(0.4);
            let base_radius = optional_f64(args, "base_radius")?.unwrap_or(0.85);
            let lobe_count = optional_u32(args, "lobe_count")?.unwrap_or(4);
            let lobe_reach = optional_f64(args, "lobe_reach")?.unwrap_or(0.65);
            let radial_segments = optional_u32(args, "radial_segments")?.unwrap_or(16);
            let height_segments = optional_u32(args, "height_segments")?.unwrap_or(4);
            let cap_top = optional_bool(args, "cap_top", true)?;
            let rotation = optional_f64(args, "rotation")?.unwrap_or(0.0);

            if lobe_count > 16 {
                return Err(
                    "build_foliage(kind='root_flare') 'lobe_count' must be in 0..=16".into(),
                );
            }
            if !(8..=128).contains(&radial_segments) {
                return Err(
                    "build_foliage(kind='root_flare') 'radial_segments' must be in 8..=128".into(),
                );
            }
            if !(1..=16).contains(&height_segments) {
                return Err(
                    "build_foliage(kind='root_flare') 'height_segments' must be in 1..=16".into(),
                );
            }

            let min_width = TAU / f64::from(radial_segments);
            let lobes: Vec<RootFlareLobe> = if lobe_count == 0 {
                Vec::new()
            } else {
                let angular_width = (PI / f64::from(lobe_count)).clamp(min_width * 1.05, PI);
                (0..lobe_count)
                    .map(|i| RootFlareLobe {
                        angle: TAU * f64::from(i) / f64::from(lobe_count),
                        reach: lobe_reach,
                        angular_width,
                    })
                    .collect()
            };

            extra.insert("lobe_count".into(), json!(lobe_count));
            extra.insert("radial_segments".into(), json!(radial_segments));
            Operation::RootFlare {
                params: RootFlareParams {
                    origin,
                    height,
                    trunk_radius,
                    base_radius,
                    rotation,
                    radial_segments,
                    height_segments,
                    lobes,
                    cap_top,
                    material,
                },
            }
        }
        "foliage_cards" => {
            let (opts, card_kind_str, replace) = parse_foliage_card_options(args)?;
            let asset = build_foliage_cards_with_origin(&opts, origin, material)?;
            extra.insert("card_kind".into(), json!(card_kind_str));
            extra.insert("card_count".into(), json!(asset.card_count));
            extra.insert("alpha_coverage".into(), json!(asset.alpha_coverage));
            extra.insert("texture_resolution".into(), json!(opts.texture_resolution));
            extra.insert("replace".into(), json!(replace));
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(asset.mesh),
                replace,
                allow_self_intersections: false,
            })
        }
        other => {
            return Err(format!(
                "invalid build_foliage kind {other:?}; expected tree_fork, leaf, frond, rosette, root_flare, or foliage_cards"
            )
            .into());
        }
    };

    Ok(CompiledVerb {
        commands: vec![DocumentCommand::Operation {
            operation,
            output_prefix,
        }],
        extra_metadata: extra,
    })
}

fn resolve_terrain_faces(content: &Content, args: &Map<String, Value>) -> Result<Vec<FaceId>> {
    match optional_str(args, "target")? {
        Some(name) if name != "all" && name != "$all" => resolve_target_faces(content, Some(name)),
        _ => {
            if content.mesh.faces.is_empty() {
                return Err(
                    "build_terrain site operations require an existing terrain mesh; create one first with build_terrain(kind='heightfield')"
                        .into(),
                );
            }
            let mut upward = Vec::new();
            for &fid in content.mesh.faces.keys() {
                if let Ok(n) = face_normal_f64(&content.mesh, fid)
                    && n[2] > 0.1
                {
                    upward.push(fid);
                }
            }
            if upward.is_empty() {
                return Err(
                    "build_terrain found no upward-facing terrain faces (nz > 0.1); specify 'target' or build a heightfield first"
                        .into(),
                );
            }
            Ok(upward)
        }
    }
}

fn compile_build_terrain(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let kind = require_str(args, "kind")?;
    let material = optional_u32(args, "material")?.unwrap_or(0);
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let mut extra = Map::new();
    extra.insert("kind".into(), json!(kind));

    let operation = match kind {
        "heightfield" => {
            let size_f64 = optional_vec2_f64(args, "size")?.unwrap_or([16.0, 16.0]);
            if size_f64[0] <= 0.0 || size_f64[1] <= 0.0 {
                return Err("build_terrain(kind='heightfield') 'size' must be positive".into());
            }
            let size = [size_f64[0] as f32, size_f64[1] as f32];
            if !size[0].is_finite() || !size[1].is_finite() {
                return Err(
                    "build_terrain(kind='heightfield') 'size' exceeds finite f32 range".into(),
                );
            }

            let divisions: [u32; 2] = match args.get("divisions").filter(|v| !v.is_null()) {
                Some(v) => serde_json::from_value(v.clone())
                    .map_err(|e| format!("field \"divisions\" must be [nx, ny]: {e}"))?,
                None => [10, 10],
            };
            if divisions.iter().any(|n| !(1..=32).contains(n)) {
                return Err(
                    "build_terrain(kind='heightfield') 'divisions' must be in 1..=32".into(),
                );
            }
            let nx = divisions[0] as usize;
            let ny = divisions[1] as usize;
            let expected_len = (nx + 1) * (ny + 1);

            let heights: Vec<f32> = if let Some(h_val) =
                args.get("heights").filter(|v| !v.is_null())
            {
                let raw: Vec<f64> = serde_json::from_value(h_val.clone())
                    .map_err(|e| format!("field \"heights\" must be an array of numbers: {e}"))?;
                if raw.len() != expected_len {
                    return Err(format!(
                        "build_terrain(kind='heightfield') expected {expected_len} heights for divisions {divisions:?}, got {}",
                        raw.len()
                    )
                    .into());
                }
                let mut out = Vec::with_capacity(raw.len());
                for (idx, h) in raw.into_iter().enumerate() {
                    let hf = h as f32;
                    if !h.is_finite() || !hf.is_finite() {
                        return Err(format!("heights[{idx}] must be finite").into());
                    }
                    out.push(hf);
                }
                out
            } else {
                let preset = optional_str(args, "preset")?.unwrap_or("rolling_hills");
                let amplitude = optional_f64(args, "amplitude")?.unwrap_or(1.2);
                extra.insert("preset".into(), json!(preset));
                let mut out = Vec::with_capacity(expected_len);
                for y in 0..=ny {
                    let v = y as f64 / ny as f64;
                    for x in 0..=nx {
                        let u = x as f64 / nx as f64;
                        let h = match preset {
                            "flat" => 0.0,
                            "rolling_hills" => {
                                amplitude
                                    * (0.55 * (u * TAU).sin() * (v * PI).sin()
                                        + 0.30 * ((2.0 * u + v) * PI).cos()
                                        + 0.15 * (v * TAU).cos())
                            }
                            "ridge" => {
                                let d = (u - 0.5).abs() * 2.0;
                                amplitude * (1.0 - d * d).max(0.0) * (0.85 + 0.15 * (v * TAU).cos())
                            }
                            "valley" => {
                                let d = (u - 0.5) * 2.0;
                                amplitude * (d * d) * (0.85 + 0.15 * (v * PI).sin())
                            }
                            other => {
                                return Err(format!(
                                    "invalid heightfield preset {other:?}; expected flat, rolling_hills, ridge, or valley"
                                )
                                .into());
                            }
                        };
                        out.push(h as f32);
                    }
                }
                out
            };

            let min_height = heights.iter().copied().fold(f32::INFINITY, f32::min);
            let solid = optional_bool(args, "solid", false)?;
            let base = match optional_f64(args, "base")? {
                Some(b) => {
                    let bf = b as f32;
                    if !bf.is_finite() {
                        return Err("heightfield 'base' exceeds finite f32 range".into());
                    }
                    Some(bf)
                }
                None if solid => Some(min_height - 1.5),
                None => None,
            };

            let origin = to_f32_vec3(
                optional_vec3_f64(args, "origin")?.unwrap_or([0.0, 0.0, 0.0]),
                "heightfield origin",
            )?;

            extra.insert("divisions".into(), json!(divisions));
            extra.insert("solid".into(), json!(base.is_some()));
            Operation::Game(GameOperation::Create {
                surface: Surface::Heightfield {
                    size,
                    divisions,
                    heights,
                    diagonal: HeightfieldDiagonal::SouthwestNortheast,
                    base,
                },
                origin,
                material,
            })
        }
        "strip" => {
            let faces = resolve_terrain_faces(content, args)?;
            let path = parse_points_2d(args, "path", 2)?;
            let width = optional_f64(args, "width")?.unwrap_or(1.0);
            let thickness = optional_f64(args, "thickness")?;
            let vertical_offset = optional_f64(args, "vertical_offset")?
                .unwrap_or_else(|| thickness.map_or(0.05, |t| t + 0.05));
            let miter_limit = optional_f64(args, "miter_limit")?.unwrap_or(4.0);

            extra.insert("terrain_faces".into(), json!(faces.len()));
            extra.insert("path_points".into(), json!(path.len()));
            Operation::TerrainStrip {
                faces,
                params: TerrainStripParams {
                    path,
                    width,
                    thickness,
                    vertical_offset,
                    miter_limit,
                },
            }
        }
        "grade" => {
            let faces = resolve_terrain_faces(content, args)?;
            let footprint = parse_points_2d(args, "footprint", 3)?;
            let transition = if args.get("transition").is_some_and(|v| !v.is_null()) {
                parse_points_2d(args, "transition", 3)?
            } else {
                let margin = optional_f64(args, "transition_margin")?.unwrap_or(1.5);
                if margin <= 0.0 {
                    return Err(
                        "build_terrain(kind='grade') 'transition_margin' must be positive".into(),
                    );
                }
                let n = footprint.len() as f64;
                let cx = footprint.iter().map(|p| p[0]).sum::<f64>() / n;
                let cy = footprint.iter().map(|p| p[1]).sum::<f64>() / n;
                let avg_radius = footprint
                    .iter()
                    .map(|p| (p[0] - cx).hypot(p[1] - cy))
                    .sum::<f64>()
                    / n;
                let scale = 1.0 + margin / avg_radius.max(1e-6);
                footprint
                    .iter()
                    .map(|p| [cx + (p[0] - cx) * scale, cy + (p[1] - cy) * scale])
                    .collect()
            };

            let plane_opt = optional_vec3_f64(args, "plane")?;
            let elev_opt = optional_f64(args, "elevation")?;
            let plane = match (plane_opt, elev_opt) {
                (Some(_), Some(_)) => {
                    return Err(
                        "build_terrain(kind='grade') accepts either 'plane' or 'elevation', not both"
                            .into(),
                    );
                }
                (Some(p), None) => p,
                (None, Some(z0)) => [z0, 0.0, 0.0],
                (None, None) => [0.0, 0.0, 0.0],
            };
            let max_displacement = optional_f64(args, "max_displacement")?.unwrap_or(10.0);

            extra.insert("terrain_faces".into(), json!(faces.len()));
            extra.insert("footprint_vertices".into(), json!(footprint.len()));
            extra.insert("plane".into(), json!(plane));
            Operation::TerrainGrade {
                faces,
                params: TerrainGradeParams {
                    footprint,
                    transition,
                    plane,
                    max_displacement,
                },
            }
        }
        "corridor" => {
            let faces = resolve_terrain_faces(content, args)?;
            let points = parse_points_2d(args, "points", 2)?;
            if points.len() > 16 {
                return Err(
                    "build_terrain(kind='corridor') supports 2..=16 centerline points".into(),
                );
            }
            let elev_val = args
                .get("elevations")
                .filter(|v| !v.is_null())
                .ok_or("build_terrain(kind='corridor') requires 'elevations' array")?;
            let elevations: Vec<f64> = serde_json::from_value(elev_val.clone())
                .map_err(|e| format!("field \"elevations\" must be an array of numbers: {e}"))?;
            if elevations.len() != points.len() {
                return Err(format!(
                    "build_terrain(kind='corridor') 'elevations' length ({}) must match 'points' length ({})",
                    elevations.len(),
                    points.len()
                )
                .into());
            }
            if elevations.iter().any(|z| !z.is_finite()) {
                return Err("corridor 'elevations' must contain finite numbers".into());
            }

            let width = optional_f64(args, "width")?.unwrap_or(1.2);
            if width <= 0.0 {
                return Err("build_terrain(kind='corridor') 'width' must be positive".into());
            }
            let thickness = optional_f64(args, "thickness")?;
            let vertical_offset = optional_f64(args, "vertical_offset")?.unwrap_or(0.0);
            let turn_radius_opt = optional_f64(args, "turn_radius")?;
            let turn_segments = optional_u32(args, "turn_segments")?.unwrap_or(4);

            let n = points.len();
            let mut nodes = Vec::with_capacity(n);
            for (i, &point) in points.iter().enumerate() {
                let turn = if i > 0 && i + 1 < n {
                    let dx0 = point[0] - points[i - 1][0];
                    let dy0 = point[1] - points[i - 1][1];
                    let len0 = dx0.hypot(dy0);
                    let dx1 = points[i + 1][0] - point[0];
                    let dy1 = points[i + 1][1] - point[1];
                    let len1 = dx1.hypot(dy1);
                    if len0 > 1e-8 && len1 > 1e-8 {
                        let u = [dx0 / len0, dy0 / len0];
                        let v = [dx1 / len1, dy1 / len1];
                        let phi = (u[0] * v[1] - u[1] * v[0])
                            .atan2(u[0] * v[0] + u[1] * v[1])
                            .abs();
                        if phi > 1e-6 {
                            let min_edge = len0.min(len1);
                            let half_tan = (phi * 0.5).tan();
                            let max_safe = if half_tan > 1e-6 {
                                (0.35 * min_edge) / half_tan
                            } else {
                                width * 1.25
                            };
                            let radius = match turn_radius_opt {
                                Some(r) => r,
                                None => (width * 1.25).min(max_safe).max(width * 0.55),
                            };
                            Some(TerrainRoundedTurn {
                                radius,
                                segments: turn_segments,
                            })
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                nodes.push(TerrainNetworkNode { point, width, turn });
            }

            let edges: Vec<[usize; 2]> = (0..n - 1).map(|i| [i, i + 1]).collect();
            let profile = vec![
                TerrainSectionKnot {
                    fraction: -1.0,
                    height: 0.0,
                },
                TerrainSectionKnot {
                    fraction: 0.0,
                    height: 0.0,
                },
                TerrainSectionKnot {
                    fraction: 1.0,
                    height: 0.0,
                },
            ];

            extra.insert("terrain_faces".into(), json!(faces.len()));
            extra.insert("point_count".into(), json!(n));
            extra.insert("width".into(), json!(width));
            Operation::TerrainCorridor {
                faces,
                params: TerrainCorridorParams {
                    network: TerrainNetworkParams {
                        nodes,
                        edges,
                        profile,
                        vertical_offset,
                        thickness,
                        junction: None,
                    },
                    elevations,
                },
            }
        }
        "footprint" => {
            let faces = resolve_terrain_faces(content, args)?;
            let footprint = parse_points_2d(args, "footprint", 3)?;
            let top_plane_opt = optional_vec3_f64(args, "top_plane")?;
            let top_elev_opt = optional_f64(args, "top_elevation")?;
            let top_plane = match (top_plane_opt, top_elev_opt) {
                (Some(_), Some(_)) => {
                    return Err(
                        "build_terrain(kind='footprint') accepts either 'top_plane' or 'top_elevation', not both"
                            .into(),
                    );
                }
                (Some(p), None) => p,
                (None, Some(z0)) => [z0, 0.0, 0.0],
                (None, None) => {
                    return Err(
                        "build_terrain(kind='footprint') requires 'top_elevation' or 'top_plane'"
                            .into(),
                    );
                }
            };
            let vertical_offset = optional_f64(args, "vertical_offset")?.unwrap_or(0.0);

            extra.insert("terrain_faces".into(), json!(faces.len()));
            extra.insert("footprint_vertices".into(), json!(footprint.len()));
            extra.insert("top_plane".into(), json!(top_plane));
            Operation::TerrainFootprint {
                faces,
                params: TerrainFootprintParams {
                    footprint,
                    top_plane,
                    vertical_offset,
                    material,
                },
            }
        }
        "carve_path" => {
            if content.mesh.faces.is_empty() || content.mesh.vertices.is_empty() {
                return Err(
                    "build_terrain(kind='carve_path') requires an existing terrain mesh; create one first with build_terrain(kind='heightfield')"
                        .into(),
                );
            }
            let carve_kind_str = optional_str(args, "carve_kind")?.unwrap_or("road");
            let carve_kind = match carve_kind_str {
                "road" => CarveKind::Road,
                "river" => CarveKind::River,
                "plateau" => CarveKind::Plateau,
                other => {
                    return Err(format!(
                        "invalid carve_path carve_kind {other:?}; expected road, river, or plateau"
                    )
                    .into());
                }
            };
            let raw_points = parse_points_2d(args, "path_points", 1)?;
            let mut points = Vec::with_capacity(raw_points.len());
            for (idx, p) in raw_points.into_iter().enumerate() {
                let pf = [p[0] as f32, p[1] as f32];
                if !pf[0].is_finite() || !pf[1].is_finite() {
                    return Err(
                        format!("carve_path path_points[{idx}] exceeds finite f32 range").into(),
                    );
                }
                points.push(pf);
            }
            let mut opts = CarvePathOptions {
                kind: carve_kind,
                points,
                ..CarvePathOptions::default()
            };
            if let Some(w) = optional_f64(args, "path_width")? {
                let wf = w as f32;
                if !wf.is_finite() || wf <= 0.0 {
                    return Err(
                        "build_terrain(kind='carve_path') 'path_width' must be finite and positive"
                            .into(),
                    );
                }
                opts.width = wf;
            }
            if let Some(b) = optional_f64(args, "bank_falloff")? {
                let bf = b as f32;
                if !bf.is_finite() || bf < 0.0 {
                    return Err(
                        "build_terrain(kind='carve_path') 'bank_falloff' must be finite and >= 0"
                            .into(),
                    );
                }
                opts.bank_falloff = bf;
            }
            if let Some(d) = optional_f64(args, "depth")? {
                let df = d as f32;
                if !df.is_finite() {
                    return Err(
                        "build_terrain(kind='carve_path') 'depth' exceeds finite f32 range".into(),
                    );
                }
                opts.depth = df;
            }
            if let Some(z) = optional_f64(args, "target_elevation")? {
                let zf = z as f32;
                if !zf.is_finite() {
                    return Err(
                        "build_terrain(kind='carve_path') 'target_elevation' exceeds finite f32 range"
                            .into(),
                    );
                }
                opts.target_elevation = Some(zf);
            }
            opts.paint_vertex_colors =
                optional_bool(args, "paint_vertex_colors", opts.paint_vertex_colors)?;

            let report = carve_heightfield_path(&content.mesh, &opts)?;
            extra.insert("carve_kind".into(), json!(carve_kind_str));
            extra.insert(
                "modified_vertices".into(),
                json!(report.stats.modified_vertices),
            );
            extra.insert("min_delta_z".into(), json!(report.stats.min_delta_z));
            extra.insert("max_delta_z".into(), json!(report.stats.max_delta_z));
            extra.insert(
                "painted_vertex_colors".into(),
                json!(report.stats.painted_vertex_colors),
            );
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(report.mesh),
                replace: true,
                allow_self_intersections: false,
            })
        }
        "tiled_heightfield" => {
            let opts = parse_tiled_terrain_options(args)?;
            let output = build_tiled_terrain(&opts)?;
            let tile_names: Vec<String> = output.tiles.iter().map(|t| t.name.clone()).collect();
            extra.insert("tiles_x".into(), json!(opts.tiles_x));
            extra.insert("tiles_y".into(), json!(opts.tiles_y));
            extra.insert("tile_count".into(), json!(output.tiles.len()));
            extra.insert("tile_names".into(), json!(tile_names));
            extra.insert("total_vertices".into(), json!(output.total_vertices));
            extra.insert("total_triangles".into(), json!(output.total_triangles));
            extra.insert(
                "max_seam_pos_error".into(),
                json!(output.max_seam_pos_error),
            );
            extra.insert(
                "max_seam_color_error".into(),
                json!(output.max_seam_color_error),
            );
            Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(output.combined_preview_mesh),
                replace: true,
                allow_self_intersections: false,
            })
        }
        other => {
            return Err(format!(
                "invalid build_terrain kind {other:?}; expected heightfield, tiled_heightfield, strip, grade, corridor, footprint, or carve_path"
            )
            .into());
        }
    };

    Ok(CompiledVerb {
        commands: vec![DocumentCommand::Operation {
            operation,
            output_prefix,
        }],
        extra_metadata: extra,
    })
}

fn optional_rgb_f32_world(args: &Map<String, Value>, key: &str) -> Result<Option<[f32; 3]>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let arr: [f64; 3] = serde_json::from_value(v.clone())
                .map_err(|e| format!("field {key:?} must be a [r, g, b] array in 0..=1: {e}"))?;
            if arr
                .iter()
                .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
            {
                return Err(format!(
                    "field {key:?} components must be finite numbers in 0.0..=1.0"
                )
                .into());
            }
            Ok(Some([arr[0] as f32, arr[1] as f32, arr[2] as f32]))
        }
    }
}

fn parse_foliage_card_options(
    args: &Map<String, Value>,
) -> Result<(FoliageCardOptions, &'static str, bool)> {
    let defaults = FoliageCardOptions::default();
    let card_kind_str = optional_str(args, "card_kind")?.unwrap_or("grass_tuft");
    let (card_kind, canonical_kind) = match card_kind_str {
        "grass_tuft" => (FoliageCardKind::GrassTuft, "grass_tuft"),
        "fern_cluster" => (FoliageCardKind::FernCluster, "fern_cluster"),
        "leaf_sprig" => (FoliageCardKind::LeafSprig, "leaf_sprig"),
        "bush_cluster" => (FoliageCardKind::BushCluster, "bush_cluster"),
        other => {
            return Err(format!(
                "invalid foliage_cards card_kind {other:?}; expected grass_tuft, fern_cluster, leaf_sprig, or bush_cluster"
            )
            .into());
        }
    };
    let card_count = optional_u32(args, "card_count")?.unwrap_or(defaults.card_count);
    let width = match optional_f64(args, "card_width")? {
        Some(v) => {
            let f = v as f32;
            if !f.is_finite() || f <= 0.0 {
                return Err(
                    "build_foliage(kind='foliage_cards') 'card_width' must be finite and positive"
                        .into(),
                );
            }
            f
        }
        None => defaults.width,
    };
    let height = match optional_f64(args, "card_height")? {
        Some(v) => {
            let f = v as f32;
            if !f.is_finite() || f <= 0.0 {
                return Err(
                    "build_foliage(kind='foliage_cards') 'card_height' must be finite and positive"
                        .into(),
                );
            }
            f
        }
        None => defaults.height,
    };
    let arch = match optional_f64(args, "arch")? {
        Some(v) => {
            let f = v as f32;
            if !f.is_finite() {
                return Err(
                    "build_foliage(kind='foliage_cards') 'arch' exceeds finite f32 range".into(),
                );
            }
            f
        }
        None => defaults.arch,
    };
    let texture_resolution =
        optional_u32(args, "texture_resolution")?.unwrap_or(defaults.texture_resolution);
    let seed = optional_u64(args, "seed")?.unwrap_or(defaults.seed);
    let base_color = optional_rgb_f32_world(args, "base_color")?;
    let replace = optional_bool(args, "replace", true)?;

    Ok((
        FoliageCardOptions {
            kind: card_kind,
            card_count,
            width,
            height,
            arch,
            texture_resolution,
            seed,
            base_color,
        },
        canonical_kind,
        replace,
    ))
}

fn build_foliage_cards_with_origin(
    opts: &FoliageCardOptions,
    origin: [f64; 3],
    material: u32,
) -> Result<FoliageCardAsset> {
    let mut asset = build_foliage_cards(opts)?;
    if origin != [0.0, 0.0, 0.0] {
        for pos in asset.mesh.vertices.values_mut() {
            for k in 0..3 {
                let shifted = (f64::from(pos[k]) + origin[k]) as f32;
                if !shifted.is_finite() {
                    return Err(
                        "build_foliage(kind='foliage_cards') shifted vertex exceeds finite f32"
                            .into(),
                    );
                }
                pos[k] = shifted;
            }
        }
    }
    if material != 0 {
        for face in asset.mesh.faces.values_mut() {
            face.material = material;
        }
    }
    Ok(asset)
}

fn prune_unused_world_textures(mesh: &PolyMesh, assets: &mut mesh_document::GameAssetState) {
    let used_slots: BTreeSet<u32> = mesh.faces.values().map(|face| face.material).collect();
    let referenced_uris: BTreeSet<String> = assets
        .materials
        .iter()
        .filter(|(slot, _)| used_slots.contains(slot))
        .flat_map(|(_, mat)| {
            [
                &mat.base_color_texture,
                &mat.metallic_roughness_texture,
                &mat.normal_texture,
                &mat.occlusion_texture,
            ]
        })
        .flatten()
        .map(|tex| tex.uri.clone())
        .collect();
    assets
        .embedded_textures
        .retain(|uri, _| referenced_uris.contains(uri));
}

pub(super) fn call_build_foliage(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let is_cards = optional_str(args, "kind")? == Some("foliage_cards");
    let prepare_only = optional_bool(args, "prepare_only", false)?;
    if !is_cards || prepare_only {
        return execute_compiled_verb(session, "build_foliage", args);
    }

    require_ordinary_mode(session, "build_foliage")?;
    let detail = match optional_str(args, "detail")? {
        None | Some("compact") => ResponseDetail::Compact,
        Some("full") => ResponseDetail::Full,
        Some(other) => {
            return Err(
                format!("invalid detail {other:?}; expected \"compact\" or \"full\"").into(),
            );
        }
    };
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("build_foliage"));
    let origin = optional_vec3_f64(args, "origin")?.unwrap_or([0.0, 0.0, 0.0]);
    let material = optional_u32(args, "material")?.unwrap_or(0);
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let (opts, card_kind_str, replace) = parse_foliage_card_options(args)?;
    let asset = build_foliage_cards_with_origin(&opts, origin, material)?;
    let card_count = asset.card_count;
    let alpha_coverage = asset.alpha_coverage;
    let mat = asset.material;
    let embedded_textures = asset.embedded_textures;
    let texture_uris: Vec<String> = embedded_textures.keys().cloned().collect();

    let mat_name = mat
        .name
        .clone()
        .unwrap_or_else(|| format!("foliage_{card_kind_str}"));
    let mat_name_for_assets = mat_name.clone();
    let mut res = session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(asset.mesh),
                    replace,
                    allow_self_intersections: false,
                }),
                output_prefix,
            }],
            false,
            detail,
            |new_mesh, _rev, assets| {
                if replace {
                    assets.clear();
                } else {
                    assets.lods.clear();
                    assets.colliders.clear();
                }
                assets.materials.insert(material, mat);
                assets.material_names.insert(mat_name_for_assets, material);
                for (uri, bytes) in embedded_textures {
                    assets.embedded_textures.insert(uri, bytes);
                }
                prune_unused_world_textures(new_mesh, assets);
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    if let Some(obj) = res.as_object_mut() {
        obj.entry("kind").or_insert_with(|| json!("foliage_cards"));
        obj.entry("card_kind")
            .or_insert_with(|| json!(card_kind_str));
        obj.entry("card_count").or_insert_with(|| json!(card_count));
        obj.entry("alpha_coverage")
            .or_insert_with(|| json!(alpha_coverage));
        obj.entry("texture_resolution")
            .or_insert_with(|| json!(opts.texture_resolution));
        obj.entry("material_slot")
            .or_insert_with(|| json!(material));
        obj.entry("material_name")
            .or_insert_with(|| json!(mat_name));
        obj.entry("embedded_textures")
            .or_insert_with(|| json!(texture_uris));
        obj.entry("replace").or_insert_with(|| json!(replace));
    }

    Ok(ToolSuccess::Json(res))
}

fn parse_world_material_preset(raw: &str) -> Result<MaterialPreset> {
    match raw {
        "painted_metal" => Ok(MaterialPreset::PaintedMetal),
        "brushed_metal" => Ok(MaterialPreset::BrushedMetal),
        "weathered_stone" => Ok(MaterialPreset::WeatheredStone),
        "wood_grain" => Ok(MaterialPreset::WoodGrain),
        "concrete" => Ok(MaterialPreset::Concrete),
        "scifi_panel" => Ok(MaterialPreset::ScifiPanel),
        other => Err(format!(
            "invalid material_preset {other:?}; expected painted_metal, brushed_metal, weathered_stone, wood_grain, concrete, or scifi_panel"
        )
        .into()),
    }
}

fn parse_world_top_coat(raw: &str) -> Result<Option<TopCoatKind>> {
    match raw {
        "none" => Ok(None),
        "snow" => Ok(Some(TopCoatKind::Snow)),
        "moss" => Ok(Some(TopCoatKind::Moss)),
        "dust" => Ok(Some(TopCoatKind::Dust)),
        "rust_streaks" => Ok(Some(TopCoatKind::RustStreaks)),
        other => Err(format!(
            "invalid top_coat {other:?}; expected snow, moss, dust, rust_streaks, or none"
        )
        .into()),
    }
}

fn parse_world_vertex_color_mode(raw: &str) -> Result<Option<VertexColorMode>> {
    match raw {
        "none" => Ok(None),
        "ambient_occlusion" => Ok(Some(VertexColorMode::AmbientOcclusion)),
        "curvature" => Ok(Some(VertexColorMode::Curvature)),
        "terrain_splat" => Ok(Some(VertexColorMode::TerrainSplat)),
        "packed_utility" => Ok(Some(VertexColorMode::PackedUtility)),
        other => Err(format!(
            "invalid vertex_color_mode {other:?}; expected ambient_occlusion, curvature, terrain_splat, packed_utility, or none"
        )
        .into()),
    }
}

fn parse_world_carve_kind(raw: &str) -> Result<CarveKind> {
    match raw {
        "road" => Ok(CarveKind::Road),
        "river" => Ok(CarveKind::River),
        "plateau" => Ok(CarveKind::Plateau),
        other => {
            Err(format!("invalid carve_kind {other:?}; expected road, river, or plateau").into())
        }
    }
}

fn parse_modular_piece_kind(raw: &str) -> Result<ModularPieceKind> {
    match raw {
        "wall" => Ok(ModularPieceKind::Wall),
        "archway" => Ok(ModularPieceKind::Archway),
        "doorway" => Ok(ModularPieceKind::Doorway),
        "corner" => Ok(ModularPieceKind::Corner),
        "floor_tile" => Ok(ModularPieceKind::FloorTile),
        "pillar" => Ok(ModularPieceKind::Pillar),
        "stairs" => Ok(ModularPieceKind::Stairs),
        other => Err(format!(
            "invalid modular_kit piece {other:?}; expected wall, archway, doorway, corner, floor_tile, pillar, or stairs"
        )
        .into()),
    }
}

fn optional_finite_f32_world(args: &Map<String, Value>, key: &str) -> Result<Option<f32>> {
    match optional_f64(args, key)? {
        None => Ok(None),
        Some(v) => {
            let f = v as f32;
            if !f.is_finite() {
                return Err(format!("field {key:?} exceeds finite f32 range").into());
            }
            Ok(Some(f))
        }
    }
}

fn parse_tiled_terrain_options(args: &Map<String, Value>) -> Result<TiledTerrainOptions> {
    let mut opts = TiledTerrainOptions::default();
    if let Some(v) = optional_u32(args, "tiles_x")? {
        opts.tiles_x = v;
    }
    if let Some(v) = optional_u32(args, "tiles_y")? {
        opts.tiles_y = v;
    }
    if let Some(v) = optional_finite_f32_world(args, "tile_size")? {
        opts.tile_size = v;
    }
    if let Some(v) = optional_u32(args, "subdivisions_per_tile")? {
        opts.subdivisions_per_tile = v;
    }
    if let Some(v) = optional_finite_f32_world(args, "height_scale")? {
        opts.height_scale = v;
    }
    if let Some(v) = optional_u64(args, "seed")? {
        opts.seed = v;
    }
    if let Some(origin) = optional_vec3_f64(args, "origin")? {
        opts.origin = to_f32_vec3(origin, "tiled_heightfield origin")?;
    }
    if let Some(carve_str) = optional_str(args, "carve_kind")? {
        opts.carve_kind = Some(parse_world_carve_kind(carve_str)?);
    }
    if let Some(raw_pts) = args.get("path_points").filter(|v| !v.is_null()) {
        let parsed: Vec<[f64; 2]> = serde_json::from_value(raw_pts.clone())
            .map_err(|e| format!("field \"path_points\" must be an array of [x, y] points: {e}"))?;
        let mut pts = Vec::with_capacity(parsed.len());
        for (idx, p) in parsed.into_iter().enumerate() {
            if !p[0].is_finite() || !p[1].is_finite() {
                return Err(format!("path_points[{idx}] must contain finite coordinates").into());
            }
            let pf = [p[0] as f32, p[1] as f32];
            if !pf[0].is_finite() || !pf[1].is_finite() {
                return Err(format!("path_points[{idx}] exceeds finite f32 range").into());
            }
            pts.push(pf);
        }
        opts.path_points = pts;
    } else if opts.carve_kind.is_some() {
        let half_w = 0.5 * (opts.tiles_x as f32) * opts.tile_size;
        let half_h = 0.5 * (opts.tiles_y as f32) * opts.tile_size;
        opts.path_points = vec![
            [opts.origin[0] - half_w * 0.9, opts.origin[1] - half_h * 0.3],
            [opts.origin[0], opts.origin[1] + half_h * 0.12],
            [opts.origin[0] + half_w * 0.9, opts.origin[1] + half_h * 0.3],
        ];
    }
    if let Some(v) = optional_finite_f32_world(args, "path_width")? {
        opts.path_width = v;
    }
    if let Some(v) = optional_finite_f32_world(args, "path_depth")? {
        opts.path_depth = v;
    }
    if let Some(v) = optional_finite_f32_world(args, "path_bank_slope")? {
        opts.path_bank_slope = v;
    }
    match args.get("vertex_color_mode") {
        None => {}
        Some(Value::Null) => opts.vertex_color_mode = None,
        Some(_) => {
            if let Some(mode_str) = optional_str(args, "vertex_color_mode")? {
                opts.vertex_color_mode = parse_world_vertex_color_mode(mode_str)?;
            }
        }
    }
    if let Some(preset_str) = optional_str(args, "material_preset")? {
        opts.material_preset = parse_world_material_preset(preset_str)?;
    }
    match args.get("top_coat") {
        None => {}
        Some(Value::Null) => opts.top_coat = None,
        Some(_) => {
            if let Some(coat_str) = optional_str(args, "top_coat")? {
                opts.top_coat = parse_world_top_coat(coat_str)?;
            }
        }
    }
    if let Some(v) = optional_u32(args, "texture_resolution")? {
        opts.texture_resolution = v;
    }
    if let Some(raw_lods) = args.get("lod_ratios").filter(|v| !v.is_null()) {
        let parsed: Vec<f64> = serde_json::from_value(raw_lods.clone())
            .map_err(|e| format!("field \"lod_ratios\" must be an array of numbers: {e}"))?;
        let mut ratios = Vec::with_capacity(parsed.len());
        for (idx, r) in parsed.into_iter().enumerate() {
            let rf = r as f32;
            if !r.is_finite() || !rf.is_finite() {
                return Err(format!("lod_ratios[{idx}] must be finite").into());
            }
            ratios.push(rf);
        }
        opts.lod_ratios = ratios;
    }
    opts.build_colliders = optional_bool(args, "build_colliders", opts.build_colliders)?;
    if let Some(name) = optional_str(args, "scene_name")? {
        opts.scene_name = name.trim().to_owned();
    }
    Ok(opts)
}

fn parse_modular_kit_options(args: &Map<String, Value>) -> Result<ModularKitOptions> {
    let mut opts = ModularKitOptions::default();
    if let Some(v) = optional_finite_f32_world(args, "grid_size")? {
        opts.grid_size = v;
    }
    if let Some(v) = optional_finite_f32_world(args, "wall_height")? {
        opts.wall_height = v;
    }
    if let Some(v) = optional_finite_f32_world(args, "wall_thickness")? {
        opts.wall_thickness = v;
    }
    if let Some(raw_pieces) = args.get("pieces").filter(|v| !v.is_null()) {
        let arr = raw_pieces
            .as_array()
            .ok_or("build_architecture(kind='modular_kit') 'pieces' must be an array of strings")?;
        let mut parsed = Vec::with_capacity(arr.len());
        for (idx, item) in arr.iter().enumerate() {
            let s = item
                .as_str()
                .ok_or_else(|| format!("pieces[{idx}] must be a piece kind string"))?;
            parsed.push(parse_modular_piece_kind(s)?);
        }
        opts.pieces = parsed;
    }
    if let Some(preset_str) = optional_str(args, "material_preset")? {
        opts.material_preset = parse_world_material_preset(preset_str)?;
    }
    match args.get("top_coat") {
        None => {}
        Some(Value::Null) => opts.top_coat = None,
        Some(_) => {
            if let Some(coat_str) = optional_str(args, "top_coat")? {
                opts.top_coat = parse_world_top_coat(coat_str)?;
            }
        }
    }
    if let Some(v) = optional_finite_f32_world(args, "top_coat_amount")? {
        opts.top_coat_amount = v;
    }
    if let Some(v) = optional_u32(args, "texture_resolution")? {
        opts.texture_resolution = v;
    }
    if let Some(name) = optional_str(args, "material_name")? {
        opts.material_name = name.trim().to_owned();
    }
    if let Some(name) = optional_str(args, "scene_name")? {
        opts.scene_name = name.trim().to_owned();
    }
    Ok(opts)
}

fn parse_world_detail(args: &Map<String, Value>) -> Result<ResponseDetail> {
    match optional_str(args, "detail")? {
        None | Some("compact") => Ok(ResponseDetail::Compact),
        Some("full") => Ok(ResponseDetail::Full),
        Some(other) => {
            Err(format!("invalid detail {other:?}; expected \"compact\" or \"full\"").into())
        }
    }
}

fn write_world_moldpack(pack: &MoldPack, path: &str) -> Result<Value> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("export_moldpack_path must be non-empty".into());
    }
    let bytes = pack.to_bytes()?;
    let hdr = MoldPack::inspect_header(&bytes)?;
    super::super::tools::write_bytes_atomic(Path::new(trimmed), &bytes)?;
    Ok(json!({
        "path": trimmed,
        "bytes": bytes.len(),
        "indexed": (hdr.flags & MOLDPAK_FLAG_INDEXED) != 0,
        "content_hash": format!("{:016x}", hdr.content_hash),
        "asset_count": hdr.asset_count,
        "scene_count": hdr.scene_count,
    }))
}

fn call_build_terrain(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let kind = optional_str(args, "kind")?;
    let prepare_only = optional_bool(args, "prepare_only", false)?;
    if kind == Some("compile_zone") && !prepare_only {
        return call_compile_zone(session, args);
    }
    let is_tiled = kind == Some("tiled_heightfield");
    if !is_tiled || prepare_only {
        return execute_compiled_verb(session, "build_terrain", args);
    }

    require_ordinary_mode(session, "build_terrain")?;
    let detail = parse_world_detail(args)?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("build_terrain"));
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let opts = parse_tiled_terrain_options(args)?;
    let output = build_tiled_terrain(&opts)?;

    let tile_names: Vec<String> = output.tiles.iter().map(|t| t.name.clone()).collect();
    let tile_count = output.tiles.len();
    let total_vertices = output.total_vertices;
    let total_triangles = output.total_triangles;
    let max_seam_pos_error = output.max_seam_pos_error;
    let max_seam_color_error = output.max_seam_color_error;
    let texture_uris: Vec<String> = output.embedded_textures.keys().cloned().collect();

    let moldpack_summary = match optional_str(args, "export_moldpack_path")? {
        Some(path) => Some(write_world_moldpack(&output.pack, path)?),
        None => None,
    };

    let mat_name = output
        .material
        .name
        .clone()
        .unwrap_or_else(|| format!("{}_material", opts.scene_name));
    let out_mat = output.material;
    let out_tex = output.embedded_textures;
    let mut res = session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(output.combined_preview_mesh),
                    replace: true,
                    allow_self_intersections: false,
                }),
                output_prefix,
            }],
            false,
            detail,
            |_mesh, _rev, assets| {
                assets.clear();
                assets.materials.insert(0, out_mat);
                assets.material_names.insert(mat_name, 0);
                assets.embedded_textures = out_tex;
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    if let Some(obj) = res.as_object_mut() {
        obj.insert("status".into(), json!("ok"));
        obj.insert("kind".into(), json!("tiled_heightfield"));
        obj.insert("tiles_x".into(), json!(opts.tiles_x));
        obj.insert("tiles_y".into(), json!(opts.tiles_y));
        obj.insert("tile_count".into(), json!(tile_count));
        obj.insert("tile_names".into(), json!(tile_names));
        obj.insert("total_vertices".into(), json!(total_vertices));
        obj.insert("total_triangles".into(), json!(total_triangles));
        obj.insert("max_seam_pos_error".into(), json!(max_seam_pos_error));
        obj.insert("max_seam_color_error".into(), json!(max_seam_color_error));
        obj.insert("embedded_textures".into(), json!(texture_uris));
        if let Some(mp) = moldpack_summary {
            obj.insert("moldpack".into(), mp);
        }
    }

    Ok(ToolSuccess::Json(res))
}

fn call_compile_zone(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "build_terrain")?;
    let detail = parse_world_detail(args)?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("build_terrain"));
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let manifest: ZoneManifest = match args.get("zone_manifest") {
        Some(v) if !v.is_null() => serde_json::from_value(v.clone())
            .map_err(|e| format!("invalid zone_manifest JSON: {e}"))?,
        _ => ZoneManifest::ribstone_reach_sample(),
    };
    let compiled = compile_zone(&manifest)?;

    let pack_path = optional_str(args, "export_moldpack_path")?.map(str::to_owned);
    if let Some(ref path) = pack_path {
        let p = Path::new(path);
        if let Some(parent) = p.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(p, &compiled.pack_bytes)?;
    }
    let report_path = optional_str(args, "export_report_path")?.map(str::to_owned);
    if let Some(ref path) = report_path {
        let p = Path::new(path);
        if let Some(parent) = p.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(p, serde_json::to_string_pretty(&compiled.report)?)?;
    }

    let report_val = serde_json::to_value(&compiled.report)?;
    let mut res = session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(compiled.preview_mesh),
                    replace: true,
                    allow_self_intersections: true,
                }),
                output_prefix,
            }],
            false,
            detail,
            |_mesh, _rev, assets| {
                assets.clear();
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    if let Some(obj) = res.as_object_mut() {
        obj.insert("status".into(), json!("ok"));
        obj.insert("kind".into(), json!("compile_zone"));
        obj.insert("zone_report".into(), report_val);
        if let Some(path) = pack_path {
            obj.insert("export_moldpack_path".into(), json!(path));
        }
        if let Some(path) = report_path {
            obj.insert("export_report_path".into(), json!(path));
        }
    }
    Ok(ToolSuccess::Json(res))
}

fn call_build_architecture(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let is_kit = optional_str(args, "kind")? == Some("modular_kit");
    let prepare_only = optional_bool(args, "prepare_only", false)?;
    if !is_kit || prepare_only {
        return execute_compiled_verb(session, "build_architecture", args);
    }

    require_ordinary_mode(session, "build_architecture")?;
    let detail = parse_world_detail(args)?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("build_architecture"));
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let opts = parse_modular_kit_options(args)?;
    let output = build_modular_kit(&opts)?;

    let piece_names: Vec<String> = output.pieces.iter().map(|p| p.name.clone()).collect();
    let piece_count = output.pieces.len();
    let texture_uris: Vec<String> = output.embedded_textures.keys().cloned().collect();

    let moldpack_summary = match optional_str(args, "export_moldpack_path")? {
        Some(path) => Some(write_world_moldpack(&output.pack, path)?),
        None => None,
    };

    let glb_bytes = match optional_str(args, "export_glb_path")? {
        Some(path) => {
            let trimmed = path.trim();
            if trimmed.is_empty() {
                return Err("export_glb_path must be non-empty".into());
            }
            super::super::tools::write_bytes_atomic(
                Path::new(trimmed),
                &output.single_draw_call_glb,
            )?;
            Some(output.single_draw_call_glb.len())
        }
        None => None,
    };

    let mat_name = output
        .material
        .name
        .clone()
        .unwrap_or_else(|| opts.material_name.clone());
    let out_mat = output.material;
    let out_tex = output.embedded_textures;
    let mut res = session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(output.showcase_mesh),
                    replace: true,
                    allow_self_intersections: false,
                }),
                output_prefix,
            }],
            false,
            detail,
            |_mesh, _rev, assets| {
                assets.clear();
                assets.materials.insert(0, out_mat);
                assets.material_names.insert(mat_name, 0);
                assets.embedded_textures = out_tex;
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    if let Some(obj) = res.as_object_mut() {
        obj.insert("status".into(), json!("ok"));
        obj.insert("kind".into(), json!("modular_kit"));
        obj.insert("grid_size".into(), json!(opts.grid_size));
        obj.insert("piece_count".into(), json!(piece_count));
        obj.insert("piece_names".into(), json!(piece_names));
        obj.insert("embedded_textures".into(), json!(texture_uris));
        if let Some(bytes) = glb_bytes {
            obj.insert("glb_bytes".into(), json!(bytes));
        }
        if let Some(mp) = moldpack_summary {
            obj.insert("moldpack".into(), mp);
        }
    }

    Ok(ToolSuccess::Json(res))
}

pub(super) fn call_world_tool(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    match name {
        "build_architecture" => call_build_architecture(session, args),
        "build_foliage" => call_build_foliage(session, args),
        "build_terrain" => call_build_terrain(session, args),
        other => Err(format!("unknown world modeling tool {other:?}").into()),
    }
}
