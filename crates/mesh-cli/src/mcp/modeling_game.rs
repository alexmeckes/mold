//! High-level game-asset, shading, baking & deformation MCP verbs
//! (`assign_material`, `unwrap_and_pack_uvs`, `generate_lods`, `build_collision_hull`, `deform_mesh`, `set_auto_smooth`, `bake_pbr_maps`).
use super::*;
use mesh_model::FaceShading;
use mesh_model::{
    collision::{AutoCollisionMode, VhacdOptions, decompose_convex_vhacd, fit_collision},
    deform::{Deformation, LatticeOutside},
    game::{
        Edit as GameEdit, ExtendedBakeOptions, GameOperation, HighPolySource, HighToLowBakeOptions,
        MAX_BAKE_SIZE, Projection as UvProjection,
        bake::{BakeOptions, bake_extended_maps, bake_procedural_maps},
        bake_high_to_low,
        derived::{
            LodAssessmentOptions, LodMethod, LodOptions, assess_lods, lod_chain_with_options,
            simplify_skinned_mesh,
        },
        export::{AlphaMode, Material, TextureReference},
        uv::{SmartUvOptions, inspect_smart_uv_report, smart_unwrap_and_pack},
    },
    shading::auto_smooth_edges,
    shrink_fatten::NormalMode,
    vcolor::{VertexColorMode, VertexColorOptions, bake_vertex_colors},
};

pub(super) fn is_game_tool(name: &str) -> bool {
    matches!(
        name,
        "assign_material"
            | "unwrap_and_pack_uvs"
            | "generate_lods"
            | "build_collision_hull"
            | "deform_mesh"
            | "set_auto_smooth"
            | "bake_pbr_maps"
            | "build_foliage"
    )
}

pub(super) fn is_compiled_game_verb(name: &str) -> bool {
    matches!(
        name,
        "assign_material" | "unwrap_and_pack_uvs" | "deform_mesh" | "set_auto_smooth"
    )
}

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "assign_material",
            "Register a named PBR material (base_color, metallic, roughness, emissive, alpha_mode, textures) on the session and atomically assign its material slot to target faces ('all', '$role'/selection, or explicit face IDs).",
            json!({
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Material name (e.g. 'painted_steel', 'rubber_grip'). Reuses existing slot if already registered."
                    },
                    "target": {
                        "type": "string",
                        "default": "all",
                        "description": "Face target: 'all' (default), a '$role' output, or named face selection. Mutually exclusive with 'faces'."
                    },
                    "faces": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 1 },
                        "minItems": 1,
                        "description": "Explicit face IDs to assign. Mutually exclusive with 'target'."
                    },
                    "slot": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Optional explicit material slot ID; auto-allocated when omitted."
                    },
                    "base_color": {
                        "type": "array",
                        "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                        "minItems": 3,
                        "maxItems": 4,
                        "default": [0.8, 0.8, 0.8, 1.0],
                        "description": "Linear [r, g, b] or [r, g, b, a] base color factor in 0..=1."
                    },
                    "metallic": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 1.0,
                        "default": 0.0
                    },
                    "roughness": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 1.0,
                        "default": 0.5
                    },
                    "emissive": {
                        "type": "array",
                        "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                        "minItems": 3,
                        "maxItems": 3,
                        "default": [0.0, 0.0, 0.0],
                        "description": "Linear [r, g, b] emissive factor in 0..=1."
                    },
                    "emissive_strength": {
                        "type": "number",
                        "minimum": 0.0,
                        "description": "Optional HDR emissive multiplier >= 0 (emits KHR_materials_emissive_strength when set)."
                    },
                    "double_sided": {
                        "type": "boolean",
                        "default": false
                    },
                    "alpha_mode": {
                        "type": "string",
                        "enum": ["opaque", "mask", "blend"],
                        "default": "opaque"
                    },
                    "alpha_cutoff": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 1.0,
                        "description": "Alpha cutoff threshold in 0..=1 (used with alpha_mode='mask')."
                    },
                    "base_color_texture": {
                        "type": "string",
                        "description": "Optional URI for base color texture (tex_coord=0)."
                    },
                    "metallic_roughness_texture": {
                        "type": "string",
                        "description": "Optional URI for metallic-roughness texture (tex_coord=0)."
                    },
                    "normal_texture": {
                        "type": "string",
                        "description": "Optional URI for normal map texture (tex_coord=0)."
                    },
                    "normal_scale": {
                        "type": "number",
                        "minimum": 0.0,
                        "description": "Optional normal map strength scale (>= 0)."
                    },
                    "occlusion_texture": {
                        "type": "string",
                        "description": "Optional URI for ambient occlusion map texture (tex_coord=0)."
                    },
                    "occlusion_strength": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 1.0,
                        "description": "Optional occlusion map strength in 0..=1."
                    },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["name"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "unwrap_and_pack_uvs",
            "Generate and pack clean, non-overlapping UV0 or lightmap UV1 coordinates via smart angle-based unwrap+pack (default), seam-aware sparse CG LSCM + multi-angle raster packing ('lscm'), modular trim-sheet strip unwrapping ('trim_sheet'), box/planar/cylindrical projection, bounded conformal unwrap, or pack_only, and return a uv_report on commit.",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["smart", "lscm", "trim_sheet", "box", "planar", "cylindrical", "conformal", "pack_only"],
                        "default": "smart"
                    },
                    "trim_sheet": {
                        "type": "object",
                        "description": "Optional TrimSheetSpec JSON object for mode='trim_sheet' (defaults to TrimSheetSpec::medieval_stone_kit())."
                    },
                    "band": {
                        "type": "string",
                        "description": "Optional TrimBand name for mode='trim_sheet' (auto-assigns architectural bands by height/orientation when omitted)."
                    },
                    "channel": {
                        "type": "integer",
                        "enum": [0, 1],
                        "default": 0,
                        "description": "Target UV channel: 0 = primary UV0 (default), 1 = secondary lightmap UV1 (preserves UV0 bit-for-bit)."
                    },
                    "target": {
                        "type": "string",
                        "default": "all",
                        "description": "Face target: 'all' (default) or named face selection/output role."
                    },
                    "angle_limit_deg": {
                        "type": "number",
                        "minimum": 1.0,
                        "maximum": 89.0,
                        "default": 45.0,
                        "description": "Dihedral angle threshold in degrees for mode='smart'."
                    },
                    "auto_seam_dihedral_deg": {
                        "type": "number",
                        "minimum": 1.0,
                        "maximum": 179.0,
                        "description": "Optional dihedral angle threshold in degrees (1..=179) for automatic sharp-edge seam cuts in mode='lscm'."
                    },
                    "margin": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 0.25,
                        "default": 0.02,
                        "description": "UV island padding margin in UV units for mode='smart', 'lscm', or 'pack_only'."
                    },
                    "texel_density": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Optional target texel density (px/unit) for mode='smart' or 'lscm'."
                    },
                    "texture_size": {
                        "type": "integer",
                        "minimum": 64,
                        "maximum": 16384,
                        "default": 1024,
                        "description": "Reference texture resolution in pixels for smart UV packing and uv_report."
                    },
                    "axis": {
                        "type": "string",
                        "enum": ["x", "y", "z"],
                        "default": "z",
                        "description": "Projection axis for mode='planar' or 'cylindrical'."
                    },
                    "scale": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "default": 1.0,
                        "description": "UV projection scale for mode='box', 'planar', or 'cylindrical'."
                    },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "generate_lods",
            "Generate a decreasing chain of simplified LOD meshes (LOD1..LODn) via QEM, quad_aware, or midpoint reduction, assess distance and normal error against the source mesh, and cache them on the session for bundled GLB export.",
            json!({
                "type": "object",
                "properties": {
                    "ratios": {
                        "type": "array",
                        "items": {
                            "type": "number",
                            "exclusiveMinimum": 0.05,
                            "exclusiveMaximum": 0.99
                        },
                        "minItems": 1,
                        "maxItems": 8,
                        "description": "Strictly decreasing triangle reduction ratios in (0.05, 0.99), e.g. [0.5, 0.25]. Default [0.5, 0.25] when neither ratios nor targets is supplied."
                    },
                    "targets": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 4 },
                        "minItems": 1,
                        "maxItems": 8,
                        "description": "Strictly decreasing explicit triangle counts (mutually exclusive with 'ratios')."
                    },
                    "method": {
                        "type": "string",
                        "enum": ["qem", "quad_aware", "midpoint"],
                        "default": "qem"
                    },
                    "preserve_seams": {
                        "type": "boolean",
                        "default": true,
                        "description": "Pin UV seam edges during simplification."
                    },
                    "preserve_material_boundaries": {
                        "type": "boolean",
                        "default": true,
                        "description": "Weight attribute preservation across material/UV boundaries during QEM reduction."
                    },
                    "preserve_skin": {
                        "type": "boolean",
                        "description": "When the session has an active character rig, simplify using skin-preserving QEM (simplify_skinned_mesh) so normalized 4-bone weights stay valid across LODs (default true when rigged)."
                    },
                    "max_error": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Optional maximum vertex displacement / sampled distance error bound."
                    },
                    "expected_revision": { "type": "integer", "minimum": 0 }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "build_collision_hull",
            "Fit physics collision proxy geometry (convex_hull, box, obb, capsule, compound_convex, or clipped-mesh volumetric vhacd) to the active mesh and cache the colliders on the session for engine-ready GLB export.",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["convex_hull", "box", "obb", "capsule", "compound_convex", "vhacd"],
                        "default": "convex_hull"
                    },
                    "max_parts": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 32,
                        "default": 8,
                        "description": "Maximum convex parts for mode='compound_convex' or 'vhacd'."
                    },
                    "max_concavity": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 1.0,
                        "default": 0.03,
                        "description": "Target normalized volumetric concavity threshold in 0..=1 for mode='vhacd' (default 0.03)."
                    },
                    "resolution_splits": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 32,
                        "default": 8,
                        "description": "Candidate split quantiles sampled per axis in 1..=32 for mode='vhacd' (default 8)."
                    },
                    "max_hull_vertices": {
                        "type": "integer",
                        "minimum": 8,
                        "maximum": 64,
                        "default": 32,
                        "description": "Maximum vertices per fitted convex hull."
                    },
                    "min_thickness": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "default": 0.01,
                        "description": "Minimum collider thickness for thin or planar geometry."
                    },
                    "name_prefix": {
                        "type": "string",
                        "default": "asset",
                        "description": "Prefix for generated collider node names (e.g. UCX_<prefix>_01)."
                    },
                    "append": {
                        "type": "boolean",
                        "default": false,
                        "description": "Append to existing session colliders (true) instead of replacing them (false)."
                    },
                    "expected_revision": { "type": "integer", "minimum": 0 }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "deform_mesh",
            "Apply atomic 3D deformations (bend, twist, taper around x/y/z, spherize, shrink_fatten, lattice FFD), curved hard-surface detail stamping (mode='stamp_surface_details'), or Catmull-Clark multiresolution sculpting + displacement-to-normal baking (mode='multires_sculpt') in one transaction.",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["bend", "twist", "taper", "spherize", "shrink_fatten", "lattice", "stamp_surface_details", "multires_sculpt"]
                    },
                    "multires_levels": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 3,
                        "default": 2,
                        "description": "Catmull-Clark subdivision depth (1..=3, default 2) for mode='multires_sculpt'."
                    },
                    "multires_brushes": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 32,
                        "description": "Ordered list of MultiresBrushOp strokes ({kind, center, radius, strength, grab_delta?, noise_frequency?, noise_seed?, symmetry_x?}) for mode='multires_sculpt'.",
                        "items": { "type": "object" }
                    },
                    "bake_resolution": {
                        "type": "integer",
                        "minimum": 64,
                        "maximum": 4096,
                        "default": 256,
                        "description": "Optional tangent-space normal/height/AO bake resolution (64..=4096, default 256) for mode='multires_sculpt'."
                    },
                    "apply_high_res": {
                        "type": "boolean",
                        "default": false,
                        "description": "When true for mode='multires_sculpt', replace the session mesh with the evaluated high-res mesh; when false (default), keep level-0 mesh and embed baked normal/height/AO PNG maps onto session materials."
                    },
                    "stamp_kind": {
                        "type": "string",
                        "enum": ["rivet", "hex_bolt", "rune_plate", "bevel_trim", "buckle", "strap", "panel_seam", "molding"],
                        "description": "Procedural detail geometry archetype for mode='stamp_surface_details'."
                    },
                    "placement": {
                        "type": "object",
                        "description": "Placement specification for mode='stamp_surface_details': {kind:'face_barycentric', anchors:[...]} | {kind:'world_points', points:[...]} | {kind:'edge_loop', vertices:[...], count} | {kind:'geodesic_strip', start_point, end_point, count}."
                    },
                    "scale": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "default": 0.08,
                        "description": "Stamp width/diameter in model units for mode='stamp_surface_details'."
                    },
                    "height": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "default": 0.03,
                        "description": "Outward protrusion height along surface normal for mode='stamp_surface_details'."
                    },
                    "surface_offset": {
                        "type": "number",
                        "minimum": 0.0,
                        "default": 0.0005,
                        "description": "Small outward normal clearance for mode='stamp_surface_details'."
                    },
                    "material_slot": {
                        "type": "integer",
                        "minimum": 0,
                        "description": "Optional material slot assigned to stamped detail faces."
                    },
                    "selection_name": {
                        "type": "string",
                        "default": "stamped_details",
                        "description": "Named face selection registered for stamped detail faces."
                    },
                    "uv_scale": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "default": 1.0,
                        "description": "UV tile scale for stamped detail faces."
                    },
                    "axis": {
                        "type": "string",
                        "enum": ["x", "y", "z"],
                        "default": "z",
                        "description": "Deformation axis for bend, twist, or taper."
                    },
                    "angle_deg": {
                        "type": "number",
                        "description": "Total bend (+/-180) or twist (+/-3600) angle in degrees."
                    },
                    "factor": {
                        "type": "number",
                        "minimum": 0.01,
                        "maximum": 100.0,
                        "description": "End-to-end taper scale factor in 0.01..=100 for mode='taper'."
                    },
                    "origin": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Optional deformation center [x, y, z]; defaults to target bounding-box center."
                    },
                    "length": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Optional active interval length along axis for bend/twist/taper; defaults to target extent along axis."
                    },
                    "strength": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "maximum": 1.0,
                        "default": 0.5,
                        "description": "Blend strength in (0, 1] for mode='spherize'."
                    },
                    "radii": {
                        "type": "array",
                        "items": { "type": "number", "exclusiveMinimum": 0.0 },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Optional ellipsoid radii [rx, ry, rz] for mode='spherize'; defaults to target bbox half-extents."
                    },
                    "distance": {
                        "type": "number",
                        "description": "Signed normal offset distance (nonzero) for mode='shrink_fatten'."
                    },
                    "normal_mode": {
                        "type": "string",
                        "enum": ["area_weighted", "angle_weighted"],
                        "default": "area_weighted",
                        "description": "Vertex normal weighting for mode='shrink_fatten'."
                    },
                    "resolution": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 2, "maximum": 5 },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Lattice grid dimensions [nx, ny, nz] (each 2..=5) for mode='lattice'."
                    },
                    "control_points": {
                        "type": "array",
                        "items": {
                            "type": "array",
                            "items": { "type": "number" },
                            "minItems": 3,
                            "maxItems": 3
                        },
                        "description": "Absolute x-fastest lattice control point coordinates for mode='lattice'."
                    },
                    "min": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Optional lattice cage min corner [x, y, z]; defaults to target bbox min."
                    },
                    "max": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Optional lattice cage max corner [x, y, z]; defaults to target bbox max."
                    },
                    "outside": {
                        "type": "string",
                        "enum": ["reject", "keep"],
                        "default": "reject",
                        "description": "Handling for vertices outside the lattice cage."
                    },
                    "auto_triangulate": {
                        "type": "boolean",
                        "default": true,
                        "description": "Automatically triangulate ordinary quads/polygons without quad diagonals before deforming in the same atomic transaction."
                    },
                    "target": {
                        "type": "string",
                        "default": "all",
                        "description": "Vertex/face selection or output role name, or 'all' (default)."
                    },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["mode"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "set_auto_smooth",
            "Set smooth shading on target faces and automatically mark edges with dihedral angle above angle_deg sharp (crease=1.0) and softer edges smooth (crease=0.0) while preserving existing UV seams.",
            json!({
                "type": "object",
                "properties": {
                    "angle_deg": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 180.0,
                        "default": 35.0,
                        "description": "Dihedral angle threshold in degrees (0..=180, default 35.0); edges sharper than this threshold become hard creases."
                    },
                    "target": {
                        "type": "string",
                        "default": "all",
                        "description": "Face target: 'all' (default), a '$role' output, or named face selection. Mutually exclusive with 'faces'."
                    },
                    "faces": {
                        "type": "array",
                        "items": { "type": "integer", "minimum": 1 },
                        "minItems": 1,
                        "description": "Explicit face IDs to auto-smooth. Mutually exclusive with 'target'."
                    },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "bake_pbr_maps",
            "Bake procedural or high-to-low ambient occlusion (baked_ao.png), curvature (baked_curvature.png), and tangent-space normal (baked_normal.png) PNG maps from UV0 geometry into the session's embedded texture cache, optionally attaching AO and normal maps to session materials, writing PNGs to output_dir, and/or baking per-corner COLOR_0 vertex colors (ambient_occlusion, curvature, terrain_splat, packed_utility) with optional vertex_colors_only=true. Also supports action='capture_high_poly' / 'clear_high_poly' and high-to-low baking via use_high_poly=true or high_poly_checkpoint.",
            bake_pbr_maps_schema(),
            false,
        ),
    ]
}

fn bake_pbr_maps_schema() -> Value {
    let mut props = Map::new();
    let part_a = json!({
        "action": {
            "type": "string",
            "enum": ["bake", "capture_high_poly", "clear_high_poly", "remix_asset"],
            "default": "bake",
            "description": "Action to perform: 'bake' PBR maps (default), 'capture_high_poly' to snapshot the current mesh as the session high-poly source, 'clear_high_poly' to release it, or 'remix_asset' to run the full one-command remix pipeline (repair/simplify/quad-retopo/UV/high-to-low bake/auto-rig/LODs/VHACD/KTX2)."
        },
        "use_high_poly": {
            "type": "boolean",
            "default": false,
            "description": "When true (with action='bake'), bake high-to-low normal, AO, and curvature maps from the captured session high-poly mesh onto the active low-poly mesh."
        },
        "high_poly_checkpoint": {
            "type": "string",
            "description": "Optional path to a GEOMBIN1 (.gbin) binary checkpoint on disk to use as the high-poly source for high-to-low baking."
        },
        "cage_distance": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Optional outward cage offset distance along low-poly normals for high-to-low ray baking."
        },
        "max_ray_distance": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Optional maximum ray projection distance for high-to-low baking."
        },
        "resolution": {
            "type": "integer",
            "minimum": 64,
            "maximum": 4096,
            "default": 256,
            "description": "Square texture map resolution in pixels (64..=4096, default 256)."
        },
        "ssaa_2x2": {
            "type": "boolean",
            "default": false,
            "description": "Enable 2x2 supersampling antialiasing (4 sub-texel samples averaged per texel) via the extended studio baker."
        },
        "ao_samples": {
            "type": "integer",
            "minimum": 4,
            "maximum": 64,
            "default": 16,
            "description": "Hemisphere ray sample count per texel/vertex for ambient occlusion (4..=64, default 16)."
        },
        "ao_radius": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Optional maximum AO occlusion ray distance in model units."
        },
        "bake_ao": {
            "type": "boolean",
            "default": true,
            "description": "Bake ambient occlusion map ('baked_ao.png')."
        },
        "bake_curvature": {
            "type": "boolean",
            "default": true,
            "description": "Bake signed mean curvature map ('baked_curvature.png')."
        },
        "bake_normal": {
            "type": "boolean",
            "default": true,
            "description": "Bake tangent-space normal map ('baked_normal.png')."
        },
        "dilation_px": {
            "type": "integer",
            "minimum": 0,
            "maximum": 16,
            "default": 4,
            "description": "UV island gutter dilation radius in pixels (0..=16, default 4)."
        }
    });
    let part_b = json!({
        "occlusion_strength": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "default": 1.0,
            "description": "Occlusion strength factor in 0..=1 when attaching baked_ao.png to materials."
        },
        "normal_scale": {
            "type": "number",
            "minimum": 0.0,
            "default": 1.0,
            "description": "Normal scale factor (>= 0) when attaching baked_normal.png to materials."
        },
        "attach_to_materials": {
            "type": "boolean",
            "default": true,
            "description": "Automatically attach baked_ao.png and baked_normal.png to all session materials (creating a default_pbr material at slot 0 if none exist)."
        },
        "output_dir": {
            "type": "string",
            "description": "Optional directory path to also write baked_ao.png, baked_curvature.png, and baked_normal.png to disk."
        },
        "vertex_color_mode": {
            "type": "string",
            "enum": ["ambient_occlusion", "curvature", "terrain_splat", "packed_utility"],
            "description": "Optional per-corner COLOR_0 vertex-color baking mode (ambient_occlusion, curvature, terrain_splat, or packed_utility)."
        },
        "vertex_colors_only": {
            "type": "boolean",
            "default": false,
            "description": "When true alongside vertex_color_mode, bake only COLOR_0 vertex colors without baking 2D UV PNG textures (works even without UV0)."
        },
        "curvature_gain": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Optional curvature contrast gain multiplier for vertex_color_mode='curvature' or 'packed_utility'."
        },
        "snow_height": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "description": "Optional normalized elevation fraction in 0.0..=1.0 for snow splat weight in vertex_color_mode='terrain_splat'."
        },
        "rock_slope_threshold": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "description": "Optional slope threshold in 0..=1 for rock splat weight in vertex_color_mode='terrain_splat'."
        },
        "use_gpu": {
            "type": "boolean",
            "default": false,
            "description": "When true, dispatch BVH2 ray-traced ambient occlusion via mesh_gpu::GpuAoBaker (action='bake') or high-to-low normal/AO/height/thickness baking via mesh_gpu::GpuHighToLowBaker (action='remix_asset'). Returns an explicit error if no GPU adapter is available (never silently falls back to CPU)."
        },
        "asset_name": {
            "type": "string",
            "description": "Optional asset name for action='remix_asset' (default 'remixed_asset')."
        },
        "repair_voxel_resolution": {
            "type": "integer",
            "minimum": 12,
            "maximum": 128,
            "description": "Optional voxel shrinkwrap repair grid resolution (12..=128) for action='remix_asset'."
        },
        "target_triangles": {
            "type": "integer",
            "minimum": 12,
            "description": "Optional target LOD0 triangle budget (>= 12) for action='remix_asset'."
        },
        "quad_retopo": {
            "type": "boolean",
            "default": false,
            "description": "When true with action='remix_asset', apply 4-RoSy quad-dominant retopology to LOD0."
        },
        "uv_mode": {
            "type": "string",
            "enum": ["lscm", "smart", "preserve"],
            "default": "lscm",
            "description": "UV0 unwrap mode for action='remix_asset'."
        },
        "bake_maps": {
            "type": "boolean",
            "default": true,
            "description": "When true with action='remix_asset', bake high-to-low PBR maps onto LOD0 UV0."
        },
        "auto_rig_preset": {
            "type": "string",
            "enum": ["biped", "hero_biped", "spine_chain", "hinge"],
            "description": "Optional volumetric voxel-heat auto-rig skeleton preset for action='remix_asset'."
        },
        "lod_ratios": {
            "type": "array",
            "items": { "type": "number", "exclusiveMinimum": 0.05, "exclusiveMaximum": 0.99 },
            "maxItems": 8,
            "description": "Optional strictly decreasing LOD triangle ratios in (0.05, 0.99) for action='remix_asset'."
        },
        "build_vhacd_colliders": {
            "type": "boolean",
            "default": false,
            "description": "When true with action='remix_asset', build clipped-mesh volumetric VHACD convex colliders."
        },
        "texture_compression": {
            "type": "string",
            "enum": ["ktx2_bc7", "ktx2_bc1", "none"],
            "default": "ktx2_bc7",
            "description": "KTX2 block texture compression mode for action='remix_asset' MOLDPAK1 output."
        },
        "export_moldpack_path": {
            "type": "string",
            "description": "Optional filesystem path to write the compiled MOLDPAK1 archive for action='remix_asset'."
        },
        "export_glb_path": {
            "type": "string",
            "description": "Optional filesystem path to write the compiled GLB archive for action='remix_asset'."
        },
        "expected_revision": { "type": "integer", "minimum": 0 }
    });
    if let Value::Object(m) = part_a {
        props.extend(m);
    }
    if let Value::Object(m) = part_b {
        props.extend(m);
    }
    json!({
        "type": "object",
        "properties": Value::Object(props),
        "additionalProperties": false
    })
}

pub(super) fn compile_game_verb(
    content: &Content,
    verb: &str,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    match verb {
        "assign_material" => compile_assign_material(content, args),
        "unwrap_and_pack_uvs" => compile_unwrap_and_pack_uvs(content, args),
        "deform_mesh" => compile_deform_mesh(content, args),
        "set_auto_smooth" => compile_set_auto_smooth(content, args),
        other => Err(format!("unknown compiled game modeling verb {other:?}").into()),
    }
}

pub(super) fn call_game_tool(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    match name {
        "assign_material" => call_assign_material(session, args),
        "unwrap_and_pack_uvs" => call_unwrap_and_pack_uvs(session, args),
        "generate_lods" => call_generate_lods(session, args),
        "build_collision_hull" => call_build_collision_hull(session, args),
        "deform_mesh" => {
            if optional_str(args, "mode")? == Some("multires_sculpt") {
                call_multires_sculpt_in_session(session, args)
            } else {
                execute_compiled_verb(session, name, args)
            }
        }
        "set_auto_smooth" => call_set_auto_smooth(session, args),
        "bake_pbr_maps" => call_bake_pbr_maps(session, args),
        "build_foliage" => super::world::call_build_foliage(session, args),
        other => Err(format!("unknown game modeling tool {other:?}").into()),
    }
}

fn parse_detail(args: &Map<String, Value>) -> Result<ResponseDetail> {
    match optional_str(args, "detail")? {
        None | Some("compact") => Ok(ResponseDetail::Compact),
        Some("full") => Ok(ResponseDetail::Full),
        Some(other) => {
            Err(format!("invalid detail {other:?}; expected \"compact\" or \"full\"").into())
        }
    }
}

fn parse_axis(raw: Option<&str>) -> Result<&'static str> {
    match raw.unwrap_or("z") {
        "x" | "X" => Ok("x"),
        "y" | "Y" => Ok("y"),
        "z" | "Z" => Ok("z"),
        other => Err(format!("invalid axis {other:?}; expected \"x\", \"y\", or \"z\"").into()),
    }
}

/// Exact right-handed 90-degree rotation mapping `axis` onto `+Z`, plus its exact inverse.
fn axis_to_z_pair(axis: &str) -> ([[f64; 3]; 3], [[f64; 3]; 3]) {
    match axis {
        // Rotate -90 deg around Y: (x, y, z) -> (-z, y, x), mapping +X -> +Z.
        "x" => (
            [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]],
            [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]],
        ),
        // Rotate +90 deg around X: (x, y, z) -> (x, -z, y), mapping +Y -> +Z.
        "y" => (
            [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
            [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
        ),
        _ => (
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        ),
    }
}

fn resolve_faces_for_game(
    content: &Content,
    args: &Map<String, Value>,
    tool: &str,
    allow_explicit_faces: bool,
) -> Result<(Vec<FaceId>, bool)> {
    let target_opt = optional_str(args, "target")?;
    let faces_opt = if allow_explicit_faces {
        parse_face_ids_arg(args)?
    } else {
        None
    };
    if target_opt.is_some() && faces_opt.is_some() {
        return Err(format!("{tool} accepts either 'target' or 'faces', not both").into());
    }
    if let Some(faces) = faces_opt {
        if faces.is_empty() {
            return Err(format!("{tool} 'faces' must be non-empty").into());
        }
        let unique: BTreeSet<FaceId> = faces.iter().copied().collect();
        let targeting_all =
            !content.mesh.faces.is_empty() && unique.len() == content.mesh.faces.len();
        return Ok((faces, targeting_all));
    }

    match target_opt {
        None | Some("all") | Some("$all") => {
            if content.mesh.faces.is_empty() {
                return Err(format!(
                    "{tool} requires a non-empty mesh; build geometry first with build_primitive or sketch_extrude"
                )
                .into());
            }
            Ok((content.mesh.faces.keys().copied().collect(), true))
        }
        Some(name) => {
            let faces = match resolve_target_faces(content, Some(name)) {
                Ok(f) => f,
                Err(_) => resolve_named_entities(content, name)?
                    .into_iter()
                    .filter_map(|e| match e {
                        EntityRef::Face(id) => Some(id),
                        _ => None,
                    })
                    .collect(),
            };
            if faces.is_empty() {
                return Err(format!(
                    "{tool} target {name:?} resolved zero faces; create a face selection with select_geometry or use 'all'"
                )
                .into());
            }
            let unique: BTreeSet<FaceId> = faces.iter().copied().collect();
            let targeting_all = unique.len() == content.mesh.faces.len();
            Ok((faces, targeting_all))
        }
    }
}

fn vertices_aabb_f64(mesh: &PolyMesh, vertices: &[VertexId]) -> Result<([f64; 3], [f64; 3])> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut found = false;
    for vid in vertices {
        let Some(&p) = mesh.vertices.get(vid) else {
            return Err(format!("vertex {} not found in mesh", vid.0).into());
        };
        found = true;
        for k in 0..3 {
            let v = f64::from(p[k]);
            min[k] = min[k].min(v);
            max[k] = max[k].max(v);
        }
    }
    if !found {
        return Err("target resolved zero vertices".into());
    }
    Ok((min, max))
}

fn faces_aabb_f64(mesh: &PolyMesh, faces: &[FaceId]) -> Result<([f64; 3], [f64; 3])> {
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut found = false;
    for fid in faces {
        let face = mesh
            .faces
            .get(fid)
            .ok_or_else(|| format!("face {} not found in mesh", fid.0))?;
        for vid in &face.vertices {
            let Some(&p) = mesh.vertices.get(vid) else {
                return Err(format!("vertex {} not found in mesh", vid.0).into());
            };
            found = true;
            for k in 0..3 {
                let v = f64::from(p[k]);
                min[k] = min[k].min(v);
                max[k] = max[k].max(v);
            }
        }
    }
    if !found {
        return Err("target resolved zero vertices".into());
    }
    Ok((min, max))
}

fn count_boundary_edges(mesh: &PolyMesh) -> usize {
    let mut incidence: BTreeMap<[VertexId; 2], usize> = BTreeMap::new();
    for face in mesh.faces.values() {
        if face.hole_starts.is_empty() && face.hole_names.is_empty() {
            let n = face.vertices.len();
            if (3..=64).contains(&n) {
                for i in 0..n {
                    let j = if i + 1 == n { 0 } else { i + 1 };
                    *incidence
                        .entry(edge_key([face.vertices[i], face.vertices[j]]))
                        .or_insert(0) += 1;
                }
            }
        } else if let Ok(rings) = face.rings() {
            for ring in rings {
                let n = ring.len();
                for i in 0..n {
                    let j = if i + 1 == n { 0 } else { i + 1 };
                    *incidence.entry(edge_key([ring[i], ring[j]])).or_insert(0) += 1;
                }
            }
        }
    }
    incidence.values().filter(|&&c| c == 1).count()
}

struct ParsedMaterialSpec {
    name: String,
    material: Material,
    summary_json: Value,
}

fn parse_unit_f32(args: &Map<String, Value>, key: &str, default: f64) -> Result<f32> {
    let val = optional_f64(args, key)?.unwrap_or(default);
    if !(0.0..=1.0).contains(&val) {
        return Err(format!("field {key:?} must be in 0.0..=1.0 (got {val})").into());
    }
    Ok(val as f32)
}

fn parse_texture_ref(args: &Map<String, Value>, key: &str) -> Result<Option<TextureReference>> {
    let Some(uri) = optional_str(args, key)? else {
        return Ok(None);
    };
    if uri.is_empty() || uri.len() > 4096 || uri.chars().any(char::is_control) {
        return Err(format!(
            "field {key:?} must be a non-empty URI (<= 4096 chars, no control chars)"
        )
        .into());
    }
    Ok(Some(TextureReference {
        uri: uri.to_owned(),
        tex_coord: 0,
    }))
}

fn parse_material_spec(args: &Map<String, Value>) -> Result<ParsedMaterialSpec> {
    let raw_name = require_str(args, "name")?.trim();
    if raw_name.is_empty() || raw_name.len() > 128 {
        return Err("assign_material 'name' must be a non-empty string (<= 128 chars)".into());
    }
    let name = raw_name.to_owned();

    let base_color: [f32; 4] = match args.get("base_color") {
        None | Some(Value::Null) => [0.8, 0.8, 0.8, 1.0],
        Some(v) => {
            let arr: Vec<f64> = serde_json::from_value(v.clone())
                .map_err(|e| format!("field \"base_color\" must be [r,g,b] or [r,g,b,a]: {e}"))?;
            if !matches!(arr.len(), 3 | 4) {
                return Err("field \"base_color\" must have 3 or 4 components in 0..=1".into());
            }
            if arr
                .iter()
                .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
            {
                return Err("field \"base_color\" components must be finite and in 0..=1".into());
            }
            [
                arr[0] as f32,
                arr[1] as f32,
                arr[2] as f32,
                arr.get(3).copied().unwrap_or(1.0) as f32,
            ]
        }
    };

    let metallic = parse_unit_f32(args, "metallic", 0.0)?;
    let roughness = parse_unit_f32(args, "roughness", 0.5)?;

    let emissive: [f32; 3] = match args.get("emissive") {
        None | Some(Value::Null) => [0.0, 0.0, 0.0],
        Some(v) => {
            let arr: [f64; 3] = serde_json::from_value(v.clone())
                .map_err(|e| format!("field \"emissive\" must be [r, g, b]: {e}"))?;
            if arr
                .iter()
                .any(|x| !x.is_finite() || !(0.0..=1.0).contains(x))
            {
                return Err("field \"emissive\" components must be finite and in 0..=1".into());
            }
            [arr[0] as f32, arr[1] as f32, arr[2] as f32]
        }
    };

    let emissive_strength = match optional_f64(args, "emissive_strength")? {
        Some(v) => {
            if !v.is_finite() || v < 0.0 {
                return Err(format!(
                    "field \"emissive_strength\" must be finite and >= 0 (got {v})"
                )
                .into());
            }
            let s = v as f32;
            if !s.is_finite() {
                return Err("field \"emissive_strength\" exceeds finite f32 range".into());
            }
            Some(s)
        }
        None => None,
    };

    let double_sided = optional_bool(args, "double_sided", false)?;

    let (alpha_mode, alpha_mode_str) = match optional_str(args, "alpha_mode")?.unwrap_or("opaque") {
        "opaque" => (AlphaMode::Opaque, "opaque"),
        "mask" => (AlphaMode::Mask, "mask"),
        "blend" => (AlphaMode::Blend, "blend"),
        other => {
            return Err(format!(
                "invalid alpha_mode {other:?}; expected \"opaque\", \"mask\", or \"blend\""
            )
            .into());
        }
    };

    let alpha_cutoff = match optional_f64(args, "alpha_cutoff")? {
        Some(v) => {
            if !(0.0..=1.0).contains(&v) {
                return Err(format!("field \"alpha_cutoff\" must be in 0..=1 (got {v})").into());
            }
            Some(v as f32)
        }
        None => (alpha_mode == AlphaMode::Mask).then_some(0.5),
    };

    let base_color_texture = parse_texture_ref(args, "base_color_texture")?;
    let metallic_roughness_texture = parse_texture_ref(args, "metallic_roughness_texture")?;
    let normal_texture = parse_texture_ref(args, "normal_texture")?;
    let occlusion_texture = parse_texture_ref(args, "occlusion_texture")?;

    let normal_scale = match optional_f64(args, "normal_scale")? {
        Some(v) => {
            if v < 0.0 {
                return Err(format!("field \"normal_scale\" must be >= 0 (got {v})").into());
            }
            let s = v as f32;
            if !s.is_finite() {
                return Err("field \"normal_scale\" exceeds finite f32 range".into());
            }
            Some(s)
        }
        None => None,
    };

    let occlusion_strength = match optional_f64(args, "occlusion_strength")? {
        Some(v) => {
            if !(0.0..=1.0).contains(&v) {
                return Err(
                    format!("field \"occlusion_strength\" must be in 0..=1 (got {v})").into(),
                );
            }
            Some(v as f32)
        }
        None => None,
    };

    let summary_json = json!({
        "name": name,
        "base_color": base_color,
        "metallic": metallic,
        "roughness": roughness,
        "emissive": emissive,
        "emissive_strength": emissive_strength,
        "double_sided": double_sided,
        "alpha_mode": alpha_mode_str,
        "alpha_cutoff": alpha_cutoff,
        "base_color_texture": base_color_texture.as_ref().map(|t| t.uri.as_str()),
        "metallic_roughness_texture": metallic_roughness_texture.as_ref().map(|t| t.uri.as_str()),
        "normal_texture": normal_texture.as_ref().map(|t| t.uri.as_str()),
        "normal_scale": normal_scale,
        "occlusion_texture": occlusion_texture.as_ref().map(|t| t.uri.as_str()),
        "occlusion_strength": occlusion_strength,
    });

    let material = Material {
        base_color,
        metallic,
        roughness,
        double_sided,
        alpha_mode: Some(alpha_mode),
        alpha_cutoff: alpha_cutoff.unwrap_or(0.5),
        base_color_texture,
        metallic_roughness_texture,
        normal_texture,
        occlusion_texture,
        name: Some(name.clone()),
        emissive_factor: emissive,
        emissive_strength,
        normal_scale,
        occlusion_strength,
        ..Material::default()
    };

    Ok(ParsedMaterialSpec {
        name,
        material,
        summary_json,
    })
}

fn compile_assign_material(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let parsed = parse_material_spec(args)?;
    let (faces, targeting_all) = resolve_faces_for_game(content, args, "assign_material", true)?;
    let slot = optional_u32(args, "slot")?.unwrap_or(if targeting_all { 0 } else { 1 });

    let mut extra = Map::new();
    extra.insert("slot".into(), json!(slot));
    extra.insert("name".into(), json!(parsed.name));
    extra.insert("assigned_faces".into(), json!(faces.len()));
    extra.insert("material".into(), parsed.summary_json);
    Ok(CompiledVerb {
        commands: vec![DocumentCommand::Operation {
            operation: Operation::SetMaterial {
                faces,
                material: slot,
            },
            output_prefix: None,
        }],
        extra_metadata: extra,
    })
}

fn call_assign_material(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "assign_material")?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;
    let detail = parse_detail(args)?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("assign_material"));

    let parsed = parse_material_spec(args)?;
    let (resolved_faces, targeting_all) =
        resolve_faces_for_game(session.document.content(), args, "assign_material", true)?;

    let slot = if let Some(explicit) = optional_u32(args, "slot")? {
        explicit
    } else if let Some(&existing) = session.material_names.get(&parsed.name) {
        existing
    } else if targeting_all {
        if session.materials.is_empty() {
            0
        } else {
            session
                .materials
                .keys()
                .copied()
                .max()
                .and_then(|m| m.checked_add(1))
                .ok_or("material slot counter exhausted")?
        }
    } else if session.materials.is_empty() {
        let slot_zero_in_use = session
            .document
            .mesh()
            .faces
            .values()
            .any(|f| f.material == 0);
        u32::from(slot_zero_in_use)
    } else {
        session
            .materials
            .keys()
            .copied()
            .max()
            .and_then(|m| m.checked_add(1))
            .ok_or("material slot counter exhausted")?
    };

    let assigned_faces = resolved_faces.len();
    let commands = vec![DocumentCommand::Operation {
        operation: Operation::SetMaterial {
            faces: resolved_faces,
            material: slot,
        },
        output_prefix: None,
    }];
    let prev_mesh = session
        .character_skin
        .as_ref()
        .map(|_| session.document.mesh().clone());
    let mut rig_preserved = false;
    let parsed_name = parsed.name.clone();
    let parsed_material = parsed.material;
    let _apply_result = session.apply_or_prepare_commands_with_assets(
        request_id,
        expected_revision,
        commands,
        false,
        detail,
        |new_mesh, new_rev, assets| {
            if let Some(prev) = prev_mesh.as_ref() {
                rig_preserved =
                    Session::preserve_character_skin_in_assets(prev, new_mesh, new_rev, assets);
            }
            assets
                .material_names
                .retain(|k, v| *v != slot || k == &parsed_name);
            assets.materials.insert(slot, parsed_material);
            assets.material_names.insert(parsed_name.clone(), slot);
            Ok(())
        },
    )?;

    let rev = session.document.revision();
    let mut payload = json!({
        "slot": slot,
        "name": parsed.name,
        "assigned_faces": assigned_faces,
        "total_materials": session.materials.len(),
        "material": parsed.summary_json,
        "current_revision": rev,
        "revision": rev,
        "document_id": session.document.id(),
    });
    if rig_preserved && let Some(obj) = payload.as_object_mut() {
        obj.insert("rig_preserved".into(), json!(true));
    }
    Ok(ToolSuccess::Json(payload))
}

fn compile_unwrap_and_pack_uvs(
    content: &Content,
    args: &Map<String, Value>,
) -> Result<CompiledVerb> {
    let (faces, _targeting_all) =
        resolve_faces_for_game(content, args, "unwrap_and_pack_uvs", false)?;
    let face_count = faces.len();
    let mode = optional_str(args, "mode")?.unwrap_or("smart");
    let channel = optional_u32(args, "channel")?.unwrap_or(0);
    if channel > 1 {
        return Err(format!(
            "unwrap_and_pack_uvs 'channel' must be 0 (UV0) or 1 (UV1) (got {channel})"
        )
        .into());
    }
    let texture_size = optional_u32(args, "texture_size")?.unwrap_or(1024);
    if !(64..=16384).contains(&texture_size) {
        return Err(format!(
            "unwrap_and_pack_uvs 'texture_size' must be in 64..=16384 (got {texture_size})"
        )
        .into());
    }

    let mut commands = Vec::new();
    let mut lscm_report_json: Option<Value> = None;
    match mode {
        "lscm" => {
            let margin = optional_f64(args, "margin")?.unwrap_or(0.01);
            if !(0.0..=0.25).contains(&margin) {
                return Err(format!(
                    "unwrap_and_pack_uvs 'margin' must be in 0..=0.25 (got {margin})"
                )
                .into());
            }
            let texel_density = match optional_f64(args, "texel_density")? {
                Some(td) => {
                    if td <= 0.0 {
                        return Err("unwrap_and_pack_uvs 'texel_density' must be positive".into());
                    }
                    let td_f32 = td as f32;
                    if !td_f32.is_finite() || td_f32 <= 0.0 {
                        return Err(
                            "unwrap_and_pack_uvs 'texel_density' exceeds finite positive f32"
                                .into(),
                        );
                    }
                    Some(td_f32)
                }
                None => None,
            };
            let auto_seam_dihedral_deg = match optional_f64(args, "auto_seam_dihedral_deg")? {
                Some(deg) => {
                    if !deg.is_finite() || !(1.0..=179.0).contains(&deg) {
                        return Err(format!(
                            "unwrap_and_pack_uvs 'auto_seam_dihedral_deg' must be in 1..=179 (got {deg})"
                        )
                        .into());
                    }
                    Some(deg as f32)
                }
                None => Some(65.0),
            };
            let lscm_opts = mesh_model::game::uv::lscm::LscmUnwrapOptions {
                channel: channel as u8,
                auto_seam_dihedral_deg,
                margin: margin as f32,
                texture_size,
                texel_density,
                ..Default::default()
            };
            let mut unwrapped = content.mesh.clone();
            let rep = if _targeting_all {
                mesh_model::game::uv::lscm::unwrap_lscm_and_pack_all(&mut unwrapped, &lscm_opts)?
            } else {
                mesh_model::game::uv::lscm::unwrap_lscm_and_pack(
                    &mut unwrapped,
                    &faces,
                    &lscm_opts,
                )?
            };
            lscm_report_json = Some(serde_json::to_value(&rep)?);
            commands.push(DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(unwrapped),
                    replace: true,
                    allow_self_intersections: false,
                }),
                output_prefix: None,
            });
        }
        "smart" => {
            if channel != 0 {
                return Err(
                    "unwrap_and_pack_uvs 'channel'=1 (UV1) requires mode='lscm', 'box', 'planar', 'cylindrical', 'conformal', or 'pack_only'"
                        .into(),
                );
            }
            let angle_limit = optional_f64(args, "angle_limit_deg")?.unwrap_or(45.0);
            if !(1.0..=89.0).contains(&angle_limit) {
                return Err(format!(
                    "unwrap_and_pack_uvs 'angle_limit_deg' must be in 1..=89 (got {angle_limit})"
                )
                .into());
            }
            let margin = optional_f64(args, "margin")?.unwrap_or(0.02);
            if !(0.0..=0.25).contains(&margin) {
                return Err(format!(
                    "unwrap_and_pack_uvs 'margin' must be in 0..=0.25 (got {margin})"
                )
                .into());
            }
            let texel_density = match optional_f64(args, "texel_density")? {
                Some(td) => {
                    if td <= 0.0 {
                        return Err("unwrap_and_pack_uvs 'texel_density' must be positive".into());
                    }
                    let td_f32 = td as f32;
                    if !td_f32.is_finite() || td_f32 <= 0.0 {
                        return Err(
                            "unwrap_and_pack_uvs 'texel_density' exceeds finite positive f32"
                                .into(),
                        );
                    }
                    Some(td_f32)
                }
                None => None,
            };
            commands.push(DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::Edit {
                    faces,
                    edit: GameEdit::SmartUnwrapPack {
                        angle_limit_deg: angle_limit as f32,
                        margin: margin as f32,
                        texel_density,
                        texture_size,
                    },
                }),
                output_prefix: None,
            });
        }
        "box" => {
            let scale = optional_f64(args, "scale")?.unwrap_or(1.0);
            if scale <= 0.0 {
                return Err("unwrap_and_pack_uvs 'scale' must be positive".into());
            }
            let scale_f32 = scale as f32;
            if !scale_f32.is_finite() || scale_f32 <= 0.0 {
                return Err("unwrap_and_pack_uvs 'scale' exceeds finite positive f32".into());
            }
            commands.push(DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::Edit {
                    faces,
                    edit: GameEdit::ProjectUv {
                        projection: UvProjection::Box { scale: scale_f32 },
                        channel,
                    },
                }),
                output_prefix: None,
            });
        }
        "planar" => {
            let scale = optional_f64(args, "scale")?.unwrap_or(1.0);
            if scale <= 0.0 {
                return Err("unwrap_and_pack_uvs 'scale' must be positive".into());
            }
            let scale_f32 = scale as f32;
            if !scale_f32.is_finite() || scale_f32 <= 0.0 {
                return Err("unwrap_and_pack_uvs 'scale' exceeds finite positive f32".into());
            }
            let axis = parse_axis(optional_str(args, "axis")?)?;
            let (lo, hi) = faces_aabb_f64(&content.mesh, &faces)?;
            let origin = to_f32_vec3(
                [
                    0.5 * (lo[0] + hi[0]),
                    0.5 * (lo[1] + hi[1]),
                    0.5 * (lo[2] + hi[2]),
                ],
                "planar UV origin",
            )?;
            let (u, v) = match axis {
                "x" => ([0.0, scale_f32, 0.0], [0.0, 0.0, scale_f32]),
                "y" => ([scale_f32, 0.0, 0.0], [0.0, 0.0, scale_f32]),
                _ => ([scale_f32, 0.0, 0.0], [0.0, scale_f32, 0.0]),
            };
            commands.push(DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::Edit {
                    faces,
                    edit: GameEdit::ProjectUv {
                        projection: UvProjection::Planar { origin, u, v },
                        channel,
                    },
                }),
                output_prefix: None,
            });
        }
        "cylindrical" => {
            let scale = optional_f64(args, "scale")?.unwrap_or(1.0);
            if scale <= 0.0 {
                return Err("unwrap_and_pack_uvs 'scale' must be positive".into());
            }
            let axis = parse_axis(optional_str(args, "axis")?)?;
            let (lo, hi) = faces_aabb_f64(&content.mesh, &faces)?;
            let center = [
                0.5 * (lo[0] + hi[0]),
                0.5 * (lo[1] + hi[1]),
                0.5 * (lo[2] + hi[2]),
            ];
            let (radial_span, axial_span) = match axis {
                "x" => ((hi[1] - lo[1]).max(hi[2] - lo[2]), hi[0] - lo[0]),
                "y" => ((hi[0] - lo[0]).max(hi[2] - lo[2]), hi[1] - lo[1]),
                _ => ((hi[0] - lo[0]).max(hi[1] - lo[1]), hi[2] - lo[2]),
            };
            let radius = ((0.5 * radial_span).max(1e-3) * scale).max(1e-4) as f32;
            let height = (axial_span.max(1e-3) / scale).max(1e-4) as f32;
            if !radius.is_finite() || radius <= 0.0 || !height.is_finite() || height <= 0.0 {
                return Err("cylindrical UV dimensions exceed finite positive f32".into());
            }
            if axis == "z" {
                let origin = to_f32_vec3(center, "cylindrical UV origin")?;
                commands.push(DocumentCommand::Operation {
                    operation: Operation::Game(GameOperation::Edit {
                        faces,
                        edit: GameEdit::ProjectUv {
                            projection: UvProjection::Cylindrical {
                                origin,
                                radius,
                                height,
                            },
                            channel,
                        },
                    }),
                    output_prefix: None,
                });
            } else {
                // Bit-exact signed permutation rotation around [0, 0, 0] aligns axis -> +Z
                // and restores original vertex positions identically in f32.
                let (rot, rot_inv) = axis_to_z_pair(axis);
                let rot_center = mat_mul_vec3(&rot, center);
                let origin = to_f32_vec3(rot_center, "cylindrical UV rotated origin")?;
                let all_vertices: Vec<VertexId> = content.mesh.vertices.keys().copied().collect();
                commands.push(DocumentCommand::Operation {
                    operation: Operation::Transform {
                        vertices: all_vertices.clone(),
                        matrix: to_f32_mat3(rot)?,
                        offset: [0.0, 0.0, 0.0],
                    },
                    output_prefix: None,
                });
                commands.push(DocumentCommand::Operation {
                    operation: Operation::Game(GameOperation::Edit {
                        faces,
                        edit: GameEdit::ProjectUv {
                            projection: UvProjection::Cylindrical {
                                origin,
                                radius,
                                height,
                            },
                            channel,
                        },
                    }),
                    output_prefix: None,
                });
                commands.push(DocumentCommand::Operation {
                    operation: Operation::Transform {
                        vertices: all_vertices,
                        matrix: to_f32_mat3(rot_inv)?,
                        offset: [0.0, 0.0, 0.0],
                    },
                    output_prefix: None,
                });
            }
        }
        "conformal" => {
            commands.push(DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::Edit {
                    faces,
                    edit: GameEdit::ConformalUv {
                        channel,
                        pins: Vec::new(),
                    },
                }),
                output_prefix: None,
            });
        }
        "pack_only" => {
            let margin = optional_f64(args, "margin")?.unwrap_or(0.02);
            if !(0.0..0.25).contains(&margin) {
                return Err(format!(
                    "unwrap_and_pack_uvs(mode='pack_only') requires 'margin' in [0.0, 0.25) (got {margin})"
                )
                .into());
            }
            commands.push(DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::Edit {
                    faces,
                    edit: GameEdit::PackUv {
                        padding: margin as f32,
                        channel,
                    },
                }),
                output_prefix: None,
            });
        }
        "trim_sheet" => {
            if channel != 0 {
                return Err(
                    "unwrap_and_pack_uvs(mode='trim_sheet') only supports channel=0 (UV0)".into(),
                );
            }
            let spec: mesh_world::TrimSheetSpec = match args.get("trim_sheet") {
                Some(v) if !v.is_null() => serde_json::from_value(v.clone())
                    .map_err(|e| format!("invalid trim_sheet spec: {e}"))?,
                _ => mesh_world::TrimSheetSpec::medieval_stone_kit(),
            };
            spec.validate().map_err(|e| e.to_string())?;
            let default_band = optional_str(args, "band")?
                .unwrap_or_else(|| spec.bands[0].name.as_str())
                .to_owned();
            let face_bands = if let Some(explicit_band) = optional_str(args, "band")? {
                faces
                    .iter()
                    .copied()
                    .map(|fid| (fid, explicit_band.to_owned()))
                    .collect()
            } else {
                mesh_world::auto_assign_architectural_bands(&content.mesh, &spec)
            };
            let (unwrapped, trim_rep) =
                mesh_world::unwrap_to_trim_sheet(&content.mesh, &spec, &face_bands, &default_band)
                    .map_err(|e| e.to_string())?;
            lscm_report_json = Some(serde_json::to_value(&trim_rep)?);
            commands.push(DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(unwrapped),
                    replace: true,
                    allow_self_intersections: true,
                }),
                output_prefix: None,
            });
        }
        other => {
            return Err(format!(
                "invalid unwrap_and_pack_uvs mode {other:?}; expected smart, lscm, trim_sheet, box, planar, cylindrical, conformal, or pack_only"
            )
            .into());
        }
    }

    let mut extra = Map::new();
    extra.insert("mode".into(), json!(mode));
    extra.insert("channel".into(), json!(channel));
    extra.insert("face_count".into(), json!(face_count));
    extra.insert("texture_size".into(), json!(texture_size));
    if let Some(rep_json) = lscm_report_json {
        extra.insert("lscm_uv_report".into(), rep_json);
    }
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn call_unwrap_and_pack_uvs(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "unwrap_and_pack_uvs")?;
    let prepare_only = optional_bool(args, "prepare_only", false)?;
    let texture_size = optional_u32(args, "texture_size")?.unwrap_or(1024);
    let resolved_faces = if !prepare_only {
        Some(
            resolve_faces_for_game(
                session.document.content(),
                args,
                "unwrap_and_pack_uvs",
                false,
            )?
            .0,
        )
    } else {
        None
    };

    let prev_mesh = if !prepare_only && session.character_skin.is_some() {
        Some(session.document.mesh().clone())
    } else {
        None
    };

    let mut outcome = execute_compiled_verb(session, "unwrap_and_pack_uvs", args)?;
    let rig_preserved = prev_mesh
        .as_ref()
        .is_some_and(|prev| session.preserve_character_skin_if_geometry_unchanged(prev));
    if let (Some(faces), ToolSuccess::Json(Value::Object(obj))) = (resolved_faces, &mut outcome) {
        let channel = optional_u32(args, "channel")?.unwrap_or(0);
        if let Some(lscm_rep) = obj.remove("lscm_uv_report") {
            obj.insert("uv_report".into(), lscm_rep);
        } else if channel == 1 {
            let report = mesh_model::game::uv::lscm::inspect_uv_channel_report(
                session.document.mesh(),
                &faces,
                1,
                texture_size,
            )?;
            obj.insert("uv_report".into(), serde_json::to_value(&report)?);
        } else {
            let report = inspect_smart_uv_report(session.document.mesh(), &faces, texture_size);
            obj.insert(
                "uv_report".into(),
                json!({
                    "chart_count": report.chart_count,
                    "seam_edge_count": report.seam_edge_count,
                    "utilization": report.utilization,
                    "min_texel_density": report.min_texel_density,
                    "max_texel_density": report.max_texel_density,
                    "density_ratio": report.density_ratio,
                    "overlap_count": report.overlap_count,
                    "out_of_tile_count": report.out_of_tile_count,
                }),
            );
        }
        if rig_preserved {
            obj.insert("rig_preserved".into(), json!(true));
        }
    }
    Ok(outcome)
}

fn call_generate_lods(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "generate_lods")?;
    if let Some(expected_revision) = optional_u64(args, "expected_revision")? {
        session.guard(expected_revision)?;
    }

    let source = session.document.mesh();
    if source.faces.is_empty() || source.vertices.is_empty() {
        return Err(
            "generate_lods requires a non-empty mesh; build geometry first before generating LODs"
                .into(),
        );
    }
    let source_revision = session.document.revision();
    let source_triangles: usize = source
        .faces
        .values()
        .map(|f| f.vertices.len().saturating_sub(2) + 2 * f.hole_starts.len())
        .sum();
    if source_triangles == 0 {
        return Err("generate_lods requires a mesh with at least 1 triangle".into());
    }

    let ratios_opt = args.get("ratios").filter(|v| !v.is_null());
    let targets_opt = args.get("targets").filter(|v| !v.is_null());
    if ratios_opt.is_some() && targets_opt.is_some() {
        return Err("generate_lods accepts either 'ratios' or 'targets', not both".into());
    }

    let targets: Vec<usize> = if let Some(tval) = targets_opt {
        let raw: Vec<u64> = serde_json::from_value(tval.clone())
            .map_err(|e| format!("field \"targets\" must be an array of positive integers: {e}"))?;
        if !(1..=8).contains(&raw.len()) {
            return Err(format!(
                "generate_lods 'targets' requires 1..=8 levels (got {})",
                raw.len()
            )
            .into());
        }
        let mut parsed = Vec::with_capacity(raw.len());
        for &n in &raw {
            let count = usize::try_from(n).map_err(|_| "LOD target exceeds usize")?;
            if count < 4 {
                return Err(format!("generate_lods target must be >= 4 (got {count})").into());
            }
            parsed.push(count);
        }
        if parsed.windows(2).any(|w| w[1] >= w[0]) {
            return Err("generate_lods 'targets' must be strictly decreasing".into());
        }
        parsed
    } else {
        let ratios: Vec<f64> = if let Some(rval) = ratios_opt {
            serde_json::from_value(rval.clone())
                .map_err(|e| format!("field \"ratios\" must be an array of numbers: {e}"))?
        } else {
            vec![0.5, 0.25]
        };
        if !(1..=8).contains(&ratios.len()) {
            return Err(format!(
                "generate_lods 'ratios' requires 1..=8 levels (got {})",
                ratios.len()
            )
            .into());
        }
        for &r in &ratios {
            if !r.is_finite() || r <= 0.05 || r >= 0.99 {
                return Err(format!(
                    "generate_lods ratios must be finite and in (0.05, 0.99) (got {r})"
                )
                .into());
            }
        }
        if ratios.windows(2).any(|w| w[1] >= w[0]) {
            return Err("generate_lods 'ratios' must be strictly decreasing".into());
        }

        let max_target = source_triangles.saturating_sub(1).max(4);
        let mut derived = Vec::with_capacity(ratios.len());
        for r in ratios {
            let raw = ((source_triangles as f64) * r).round() as usize;
            let clamped = raw.clamp(4, max_target);
            match derived.last().copied() {
                Some(prev) if clamped >= prev => {
                    if prev > 4 {
                        derived.push(prev - 1);
                    }
                }
                _ => derived.push(clamped),
            }
        }
        if derived.is_empty() {
            derived.push(source_triangles.clamp(1, 4));
        }
        derived
    };

    let method_str = optional_str(args, "method")?.unwrap_or("qem");
    let method = match method_str {
        "qem" => LodMethod::Qem,
        "quad_aware" => LodMethod::QuadAware,
        "midpoint" => LodMethod::Midpoint,
        other => {
            return Err(format!(
                "invalid generate_lods method {other:?}; expected \"qem\", \"quad_aware\", or \"midpoint\""
            )
            .into());
        }
    };

    let preserve_seams = optional_bool(args, "preserve_seams", true)?;
    let preserve_material_boundaries = optional_bool(args, "preserve_material_boundaries", true)?;
    let preserve_skin = optional_bool(args, "preserve_skin", session.character_skin.is_some())?;
    let max_error_opt = optional_f64(args, "max_error")?;
    if let Some(me) = max_error_opt
        && me <= 0.0
    {
        return Err("generate_lods 'max_error' must be positive".into());
    }

    if preserve_skin && let Some(active_skin) = session.character_skin.as_ref() {
        let mut stored_lods = Vec::with_capacity(targets.len());
        let mut rows = Vec::with_capacity(targets.len());
        for (idx, &target_triangles) in targets.iter().enumerate() {
            let level = idx + 1;
            let (mut lod_mesh, lod_skin) =
                simplify_skinned_mesh(source, active_skin, target_triangles, preserve_seams)?;
            let mut reunwrapped = false;
            if has_degenerate_uv0(&lod_mesh) {
                ensure_valid_lod_uvs(&mut lod_mesh);
                reunwrapped = true;
            }
            let actual_triangles = mesh_model::triangulate(&lod_mesh)?.mesh.triangles.len();
            let target_reached = actual_triangles <= target_triangles;
            let vertices = lod_mesh.vertices.len();
            let faces = lod_mesh.faces.len();
            let boundary_edges = count_boundary_edges(&lod_mesh);
            let reduction_ratio = (actual_triangles as f64) / (source_triangles as f64);

            stored_lods.push(crate::SessionLod {
                level,
                target_triangles,
                actual_triangles,
                mesh: lod_mesh,
                max_distance_error: 0.0,
                max_normal_error_deg: 0.0,
                source_revision,
            });
            rows.push(json!({
                "level": level,
                "target_triangles": target_triangles,
                "actual_triangles": actual_triangles,
                "target_reached": target_reached,
                "termination": if target_reached { "target_reached" } else { "exhausted" },
                "uv_reunwrapped": reunwrapped,
                "skinned": true,
                "skin_vertices": lod_skin.weights.len(),
                "skin_bones": lod_skin.bones.len(),
                "reduction_ratio": reduction_ratio,
                "vertices": vertices,
                "faces": faces,
                "boundary_edges": boundary_edges,
                "max_distance_error": 0.0,
                "max_normal_error_deg": 0.0,
            }));
        }
        let source_revision = session.commit_game_assets_update(|assets, next_rev| {
            for lod in &mut stored_lods {
                lod.source_revision = next_rev;
            }
            assets.lods = stored_lods;
            Ok(())
        })?;
        return Ok(ToolSuccess::Json(json!({
            "source_triangles": source_triangles,
            "source_revision": source_revision,
            "method": "skinned_qem",
            "preserve_seams": preserve_seams,
            "preserve_material_boundaries": preserve_material_boundaries,
            "skin_preserved": true,
            "lods": rows,
        })));
    }

    let default_diag = mesh_aabb(source).map_or(1.0, |(lo, hi)| {
        let dx = hi[0] - lo[0];
        let dy = hi[1] - lo[1];
        let dz = hi[2] - lo[2];
        (dx * dx + dy * dy + dz * dz).sqrt().max(1.0)
    });
    let simplify_max_error = max_error_opt.unwrap_or(default_diag) as f32;
    if !simplify_max_error.is_finite() || simplify_max_error <= 0.0 {
        return Err("generate_lods max_error exceeds finite positive f32".into());
    }

    let lod_options = LodOptions {
        method,
        attribute_weight: if preserve_material_boundaries {
            1.0
        } else {
            0.0
        },
        ..LodOptions::default()
    };

    let (quality_lods, uv_reunwrapped, assessments) =
        super::with_validated_session_mesh(session, || {
            let mut quality_lods = if preserve_seams {
                lod_chain_with_options(source, &targets, simplify_max_error, &lod_options)?
            } else {
                let relaxed_src = seam_relaxed_lod_source(source, preserve_material_boundaries);
                lod_chain_with_options(&relaxed_src, &targets, simplify_max_error, &lod_options)?
            };
            let mut uv_reunwrapped = vec![!preserve_seams; quality_lods.len()];

            if preserve_seams && quality_lods.iter().any(|q| !q.lod.target_reached) {
                let relaxed_src = seam_relaxed_lod_source(source, preserve_material_boundaries);
                if let Ok(relaxed_lods) =
                    lod_chain_with_options(&relaxed_src, &targets, simplify_max_error, &lod_options)
                {
                    for ((strict, relaxed), flag) in quality_lods
                        .iter_mut()
                        .zip(relaxed_lods)
                        .zip(uv_reunwrapped.iter_mut())
                    {
                        if !strict.lod.target_reached
                            && relaxed.lod.actual_triangles < strict.lod.actual_triangles
                        {
                            *strict = relaxed;
                            *flag = true;
                        }
                    }
                }
            }

            for (qlod, flag) in quality_lods.iter_mut().zip(uv_reunwrapped.iter_mut()) {
                if *flag || has_degenerate_uv0(&qlod.lod.mesh) {
                    ensure_valid_lod_uvs(&mut qlod.lod.mesh);
                    *flag = true;
                }
            }

            let assessment_opts = LodAssessmentOptions {
                quality: mesh_model::quality::Options::default(),
                maximum_sampled_distance: max_error_opt,
                maximum_sampled_normal_deviation_degrees: None,
            };
            let assessments = assess_lods(source, &quality_lods, &assessment_opts)?;
            Ok((quality_lods, uv_reunwrapped, assessments))
        })?;

    let mut stored_lods = Vec::with_capacity(quality_lods.len());
    let mut rows = Vec::with_capacity(quality_lods.len());

    for (idx, ((qlod, assessment), reunwrapped)) in quality_lods
        .into_iter()
        .zip(assessments)
        .zip(uv_reunwrapped)
        .enumerate()
    {
        let level = idx + 1;
        let target_triangles = qlod.lod.requested_triangles;
        let actual_triangles = qlod.lod.actual_triangles;
        let target_reached = qlod.lod.target_reached;
        let termination = qlod.lod.termination;
        let vertices = qlod.lod.mesh.vertices.len();
        let faces = qlod.lod.mesh.faces.len();
        let boundary_edges = count_boundary_edges(&qlod.lod.mesh);
        let max_distance_error = assessment
            .quality
            .reference
            .as_ref()
            .map_or(qlod.max_cluster_error, |r| r.maximum_sampled_distance);
        let max_normal_error_deg = assessment
            .quality
            .reference
            .as_ref()
            .map_or(0.0, |r| r.maximum_sampled_normal_deviation_degrees);
        let reduction_ratio = (actual_triangles as f64) / (source_triangles as f64);

        stored_lods.push(crate::SessionLod {
            level,
            target_triangles,
            actual_triangles,
            mesh: qlod.lod.mesh,
            max_distance_error: max_distance_error as f32,
            max_normal_error_deg: max_normal_error_deg as f32,
            source_revision,
        });

        rows.push(json!({
            "level": level,
            "target_triangles": target_triangles,
            "actual_triangles": actual_triangles,
            "target_reached": target_reached,
            "termination": termination,
            "uv_reunwrapped": reunwrapped,
            "reduction_ratio": reduction_ratio,
            "vertices": vertices,
            "faces": faces,
            "boundary_edges": boundary_edges,
            "max_distance_error": max_distance_error,
            "max_normal_error_deg": max_normal_error_deg,
        }));
    }

    let source_revision = session.commit_game_assets_update(|assets, next_rev| {
        for lod in &mut stored_lods {
            lod.source_revision = next_rev;
        }
        assets.lods = stored_lods;
        Ok(())
    })?;

    Ok(ToolSuccess::Json(json!({
        "source_triangles": source_triangles,
        "source_revision": source_revision,
        "method": method_str,
        "preserve_seams": preserve_seams,
        "preserve_material_boundaries": preserve_material_boundaries,
        "lods": rows,
    })))
}

fn seam_relaxed_lod_source(source: &PolyMesh, preserve_material_boundaries: bool) -> PolyMesh {
    let mut relaxed = source.clone();
    for edge in relaxed.edges.values_mut() {
        edge.seam = false;
        edge.crease = 0.0;
    }
    relaxed.game_attributes.uv1.clear();
    relaxed.game_attributes.colors.clear();
    for face in relaxed.faces.values_mut() {
        face.corner_uvs.fill([0.0, 0.0]);
        face.shading = FaceShading::Flat;
        if !preserve_material_boundaries {
            face.material = 0;
        }
    }
    relaxed
}

fn has_degenerate_uv0(mesh: &PolyMesh) -> bool {
    for f in mesh.faces.values() {
        let Ok(tris) = mesh_model::face_triangles(mesh, f) else {
            return true;
        };
        for tri in tris {
            let uv = tri.map(|i| f.corner_uvs[i]);
            let det = (f64::from(uv[1][0]) - f64::from(uv[0][0]))
                * (f64::from(uv[2][1]) - f64::from(uv[0][1]))
                - (f64::from(uv[1][1]) - f64::from(uv[0][1]))
                    * (f64::from(uv[2][0]) - f64::from(uv[0][0]));
            if !det.is_finite() || det.abs() <= 1e-18 {
                return true;
            }
        }
    }
    false
}

fn ensure_valid_lod_uvs(mesh: &mut PolyMesh) {
    let faces: Vec<FaceId> = mesh.faces.keys().copied().collect();
    for margin in [0.01_f32, 0.002, 0.0] {
        let opts = SmartUvOptions {
            margin,
            ..SmartUvOptions::default()
        };
        if smart_unwrap_and_pack(mesh, &faces, &opts).is_ok() && !has_degenerate_uv0(mesh) {
            return;
        }
    }
    if let Ok(plan) = mesh_model::plan(
        mesh,
        &Operation::Game(GameOperation::Edit {
            faces,
            edit: GameEdit::ProjectUv {
                projection: UvProjection::Box { scale: 1.0 },
                channel: 0,
            },
        }),
    ) && let Ok(projected) = mesh_model::evaluate_reference(&plan)
    {
        *mesh = projected;
    }
}

fn call_build_collision_hull(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "build_collision_hull")?;
    if let Some(expected_revision) = optional_u64(args, "expected_revision")? {
        session.guard(expected_revision)?;
    }

    let source = session.document.mesh();
    if source.faces.is_empty() || source.vertices.is_empty() {
        return Err(
            "build_collision_hull requires a non-empty mesh; build geometry first before fitting colliders"
                .into(),
        );
    }

    let mode_str = optional_str(args, "mode")?.unwrap_or("convex_hull");
    let mode = match mode_str {
        "convex_hull" => AutoCollisionMode::ConvexHull,
        "box" => AutoCollisionMode::Box,
        "obb" => AutoCollisionMode::Obb,
        "capsule" => AutoCollisionMode::Capsule,
        "compound_convex" => AutoCollisionMode::CompoundConvex,
        "vhacd" => AutoCollisionMode::Vhacd,
        other => {
            return Err(format!(
                "invalid build_collision_hull mode {other:?}; expected convex_hull, box, obb, capsule, compound_convex, or vhacd"
            )
            .into());
        }
    };

    let max_parts = optional_u32(args, "max_parts")?.unwrap_or(8);
    if !(1..=32).contains(&max_parts) {
        return Err(format!(
            "build_collision_hull 'max_parts' must be in 1..=32 (got {max_parts})"
        )
        .into());
    }

    let max_hull_vertices = optional_u32(args, "max_hull_vertices")?.unwrap_or(32);
    if !(8..=64).contains(&max_hull_vertices) {
        return Err(format!(
            "build_collision_hull 'max_hull_vertices' must be in 8..=64 (got {max_hull_vertices})"
        )
        .into());
    }

    let max_concavity = optional_f64(args, "max_concavity")?.unwrap_or(0.03);
    if !max_concavity.is_finite() || !(0.0..=1.0).contains(&max_concavity) {
        return Err(format!(
            "build_collision_hull 'max_concavity' must be in 0..=1 (got {max_concavity})"
        )
        .into());
    }
    let resolution_splits = optional_u32(args, "resolution_splits")?.unwrap_or(8);
    if !(1..=32).contains(&resolution_splits) {
        return Err(format!(
            "build_collision_hull 'resolution_splits' must be in 1..=32 (got {resolution_splits})"
        )
        .into());
    }

    let min_thickness_f64 = optional_f64(args, "min_thickness")?.unwrap_or(0.01);
    if min_thickness_f64 <= 0.0 {
        return Err("build_collision_hull 'min_thickness' must be positive".into());
    }
    let min_thickness = min_thickness_f64 as f32;
    if !min_thickness.is_finite() || min_thickness <= 0.0 {
        return Err("build_collision_hull 'min_thickness' exceeds finite positive f32".into());
    }

    let name_prefix = optional_str(args, "name_prefix")?.unwrap_or("asset").trim();
    if name_prefix.is_empty() || name_prefix.len() > 64 {
        return Err(
            "build_collision_hull 'name_prefix' must be a non-empty string (<= 64 chars)".into(),
        );
    }
    let append = optional_bool(args, "append", false)?;

    let source_revision = session.document.revision();
    let (fitted_parts, total_volume, containment_ratio, aggregate_bounds) =
        if mode == AutoCollisionMode::Vhacd {
            let vhacd_opts = VhacdOptions {
                max_hulls: max_parts as usize,
                max_concavity,
                max_vertices_per_hull: max_hull_vertices as usize,
                resolution_splits: resolution_splits as usize,
            };
            let mut parts = super::with_validated_session_mesh(session, || {
                Ok(decompose_convex_vhacd(source, &vhacd_opts)?)
            })?;
            for (idx, part) in parts.iter_mut().enumerate() {
                part.name = format!("UCX_{name_prefix}_{idx:02}");
            }
            let out = mesh_model::collision::fitted_parts_to_output(&parts);
            let vol: f64 = parts
                .iter()
                .map(|p| {
                    let b = &p.bounds;
                    f64::from(b.max[0] - b.min[0]).max(0.0)
                        * f64::from(b.max[1] - b.min[1]).max(0.0)
                        * f64::from(b.max[2] - b.min[2]).max(0.0)
                })
                .sum();
            (parts, vol, 1.0_f32, out.bounds)
        } else {
            let fitted = super::with_validated_session_mesh(session, || {
                Ok(fit_collision(
                    source,
                    mode,
                    max_parts as usize,
                    max_hull_vertices as usize,
                    min_thickness,
                    name_prefix,
                )?)
            })?;
            (
                fitted.parts,
                fitted.total_volume,
                fitted.containment_ratio,
                fitted.bounds,
            )
        };

    let mut total_triangles = 0usize;
    let mut part_rows = Vec::with_capacity(fitted_parts.len());
    let mut new_colliders = Vec::with_capacity(fitted_parts.len());

    for part in fitted_parts {
        let vertices = part.mesh.vertices.len();
        let faces = part.mesh.faces.len();
        let triangles = mesh_triangle_count(&part.mesh);
        total_triangles += triangles;
        let collider_bounds = mesh_aabb(&part.mesh).map_or(([0.0; 3], [0.0; 3]), |(lo, hi)| {
            (
                [lo[0] as f32, lo[1] as f32, lo[2] as f32],
                [hi[0] as f32, hi[1] as f32, hi[2] as f32],
            )
        });

        part_rows.push(json!({
            "name": part.name,
            "kind": part.kind,
            "vertices": vertices,
            "faces": faces,
            "triangles": triangles,
            "bounds": part.bounds,
        }));

        new_colliders.push(crate::SessionCollider {
            name: part.name,
            kind: part.kind,
            mesh: part.mesh,
            bounds: collider_bounds,
            source_revision,
        });
    }

    let fitted_count = new_colliders.len();
    let source_revision = session.commit_game_assets_update(|assets, next_rev| {
        for col in &mut new_colliders {
            col.source_revision = next_rev;
        }
        if append {
            assets.colliders.extend(new_colliders);
        } else {
            assets.colliders = new_colliders;
        }
        Ok(())
    })?;

    Ok(ToolSuccess::Json(json!({
        "mode": mode_str,
        "collider_count": fitted_count,
        "session_collider_count": session.colliders.len(),
        "total_triangles": total_triangles,
        "total_volume": total_volume,
        "containment_ratio": containment_ratio,
        "bounds": aggregate_bounds,
        "source_revision": source_revision,
        "parts": part_rows,
    })))
}

fn call_multires_sculpt_in_session(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    use mesh_model::game::{MultiresBrushOp, MultiresMesh};

    require_ordinary_mode(session, "deform_mesh")?;
    if let Some(expected_revision) = optional_u64(args, "expected_revision")? {
        session.guard(expected_revision)?;
    }

    let mesh = session.document.mesh();
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err("deform_mesh(mode='multires_sculpt') requires a non-empty mesh".into());
    }

    let levels = optional_u32(args, "multires_levels")?.unwrap_or(2) as usize;
    let brushes_val = args
        .get("multires_brushes")
        .ok_or("deform_mesh(mode='multires_sculpt') requires 'multires_brushes'")?;
    let brushes: Vec<MultiresBrushOp> = serde_json::from_value(brushes_val.clone())
        .map_err(|e| format!("multires_sculpt invalid 'multires_brushes': {e}"))?;
    if brushes.is_empty() || brushes.len() > 32 {
        return Err("deform_mesh(mode='multires_sculpt') requires 1..=32 brushes".into());
    }
    let bake_res = optional_u32(args, "bake_resolution")?.unwrap_or(256);
    let apply_high_res = optional_bool(args, "apply_high_res", false)?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    let mut multires = MultiresMesh::from_base(mesh.clone(), levels)?;
    let mut stroke_stats = Vec::with_capacity(brushes.len());
    for brush in brushes {
        stroke_stats.push(multires.apply_sculpt_brush(levels, brush)?);
    }

    if apply_high_res {
        let high_mesh = multires.evaluate_level(levels)?;
        let vert_count = high_mesh.vertices.len();
        let face_count = high_mesh.faces.len();
        let req_id = session.next_mcp_request_id("multires_sculpt");
        let rev = session.document.revision();
        session.execute(Request::Apply {
            detail: ResponseDetail::Compact,
            request_id: req_id,
            expected_revision: rev,
            commands: vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(high_mesh),
                    replace: true,
                    allow_self_intersections: false,
                }),
                output_prefix,
            }],
        })?;
        return Ok(ToolSuccess::Json(json!({
            "status": "ok",
            "mode": "multires_sculpt",
            "applied_high_res": true,
            "multires_levels": levels,
            "vertices": vert_count,
            "faces": face_count,
            "stroke_stats": stroke_stats,
            "revision": session.document.revision(),
            "document_id": session.document.id(),
        })));
    }

    let baked = multires.bake_multires_maps(bake_res)?;
    let normal_bytes = baked.normal_png.len();
    let height_bytes = baked.height_png.len();
    let ao_bytes = baked.ao_png.len();
    let coverage = baked.coverage;
    let hit_rate = baked.hit_rate;

    session.commit_game_assets_update(|assets, _rev| {
        assets
            .embedded_textures
            .insert("multires_normal.png".into(), baked.normal_png);
        assets
            .embedded_textures
            .insert("multires_height.png".into(), baked.height_png);
        assets
            .embedded_textures
            .insert("multires_ao.png".into(), baked.ao_png);
        if assets.materials.is_empty() {
            assets.materials.insert(
                0,
                Material {
                    name: Some("multires_pbr".into()),
                    ..Material::default()
                },
            );
            assets.material_names.insert("multires_pbr".into(), 0);
        }
        for mat in assets.materials.values_mut() {
            mat.normal_texture = Some(TextureReference {
                uri: "multires_normal.png".into(),
                tex_coord: 0,
            });
            mat.normal_scale = Some(1.0);
            mat.occlusion_texture = Some(TextureReference {
                uri: "multires_ao.png".into(),
                tex_coord: 0,
            });
            mat.occlusion_strength = Some(1.0);
        }
        Ok(())
    })?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "mode": "multires_sculpt",
        "applied_high_res": false,
        "multires_levels": levels,
        "bake_resolution": baked.resolution,
        "coverage": coverage,
        "hit_rate": hit_rate,
        "stroke_stats": stroke_stats,
        "textures": {
            "normal": { "uri": "multires_normal.png", "byte_length": normal_bytes },
            "height": { "uri": "multires_height.png", "byte_length": height_bytes },
            "ao": { "uri": "multires_ao.png", "byte_length": ao_bytes },
        },
        "revision": session.document.revision(),
        "document_id": session.document.id(),
    })))
}

fn compile_deform_mesh(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let mode = require_str(args, "mode")?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);

    if mode == "stamp_surface_details" {
        let kind = mesh_model::game::DetailStampKind::parse(require_str(args, "stamp_kind")?)?;
        let placement_val = args
            .get("placement")
            .ok_or("deform_mesh(mode='stamp_surface_details') requires 'placement'")?;
        let placement: mesh_model::game::DetailPlacementMode =
            serde_json::from_value(placement_val.clone())
                .map_err(|e| format!("stamp_surface_details invalid 'placement': {e}"))?;
        let mut spec = mesh_model::game::SurfaceDetailSpec::new(kind, placement);
        if let Some(s) = optional_f64(args, "scale")? {
            spec.scale = s as f32;
        }
        if let Some(h) = optional_f64(args, "height")? {
            spec.height = h as f32;
        }
        if let Some(l) = optional_f64(args, "length")? {
            spec.length = Some(l as f32);
        }
        if let Some(off) = optional_f64(args, "surface_offset")? {
            spec.surface_offset = off as f32;
        }
        if let Some(slot) = optional_u32(args, "material_slot")? {
            spec.material_slot = Some(slot);
        }
        if let Some(sel) = optional_str(args, "selection_name")? {
            spec.selection_name = sel.to_owned();
        }
        if let Some(uv) = optional_f64(args, "uv_scale")? {
            spec.uv_scale = uv as f32;
        }

        let (stamped_mesh, report) = mesh_model::game::stamp_surface_details(&content.mesh, &spec)?;
        let mut extra = Map::new();
        extra.insert("mode".into(), json!("stamp_surface_details"));
        extra.insert("stamp_kind".into(), json!(report.kind.as_str()));
        extra.insert("placed_count".into(), json!(report.placed_count));
        extra.insert("stamped_vertices".into(), json!(report.stamped_vertices));
        extra.insert(
            "stamped_face_count".into(),
            json!(report.stamped_faces.len()),
        );
        extra.insert("material_slot".into(), json!(report.material_slot));
        extra.insert("selection_name".into(), json!(report.selection_name));
        extra.insert(
            "frames".into(),
            serde_json::to_value(&report.frames).unwrap_or_else(|_| json!([])),
        );
        let commands = vec![
            DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(stamped_mesh),
                    replace: true,
                    allow_self_intersections: false,
                }),
                output_prefix,
            },
            DocumentCommand::SetSelection {
                name: report.selection_name,
                selection: mesh_document::Selection::faces(report.stamped_faces),
            },
        ];
        return Ok(CompiledVerb {
            commands,
            extra_metadata: extra,
        });
    }

    let target = optional_str(args, "target")?;
    let vertices = resolve_target_vertices(content, target)?;
    let auto_triangulate = optional_bool(args, "auto_triangulate", true)?;

    let (bbox_min, bbox_max) = vertices_aabb_f64(&content.mesh, &vertices)?;
    let bbox_center = [
        0.5 * (bbox_min[0] + bbox_max[0]),
        0.5 * (bbox_min[1] + bbox_max[1]),
        0.5 * (bbox_min[2] + bbox_max[2]),
    ];

    let mut commands = Vec::new();
    let mut auto_triangulated_faces = 0usize;
    if auto_triangulate {
        let target_set: BTreeSet<VertexId> = vertices.iter().copied().collect();
        let faces_to_triangulate: Vec<FaceId> = content
            .mesh
            .faces
            .iter()
            .filter_map(|(&fid, face)| {
                (face.vertices.len() > 3
                    && face.quad_diagonal.is_none()
                    && face.vertices.iter().any(|v| target_set.contains(v)))
                .then_some(fid)
            })
            .collect();
        auto_triangulated_faces = faces_to_triangulate.len();
        for chunk in faces_to_triangulate.chunks(MAX_TRIANGULATE_FACES_BATCH) {
            commands.push(DocumentCommand::Operation {
                operation: Operation::TriangulateFaces {
                    faces: chunk.to_vec(),
                },
                output_prefix: None,
            });
        }
    }

    let mut extra = Map::new();
    extra.insert("mode".into(), json!(mode));
    extra.insert("target_vertices".into(), json!(vertices.len()));
    if auto_triangulated_faces > 0 {
        extra.insert(
            "auto_triangulated_faces".into(),
            json!(auto_triangulated_faces),
        );
    }

    match mode {
        "bend" | "twist" | "taper" => {
            let axis = parse_axis(optional_str(args, "axis")?)?;
            let axis_idx = match axis {
                "x" => 0,
                "y" => 1,
                _ => 2,
            };
            let origin_f64 = optional_vec3_f64(args, "origin")?.unwrap_or(bbox_center);
            let origin = to_f32_vec3(origin_f64, "deform_mesh origin")?;
            let length_f64 = match optional_f64(args, "length")? {
                Some(l) => {
                    if l <= 0.0 {
                        return Err("deform_mesh 'length' must be positive".into());
                    }
                    l
                }
                None => {
                    let half = (bbox_max[axis_idx] - origin_f64[axis_idx])
                        .abs()
                        .max((origin_f64[axis_idx] - bbox_min[axis_idx]).abs());
                    (2.0 * half * (1.0 + 1e-5)).max(1e-3)
                }
            };
            let length = length_f64 as f32;
            if !length.is_finite() || length <= 0.0 {
                return Err("deform_mesh 'length' exceeds finite positive f32 range".into());
            }

            let deformation = match mode {
                "bend" => {
                    let angle_deg = require_f64(args, "angle_deg")?;
                    if !(-180.0..=180.0).contains(&angle_deg) {
                        return Err(format!(
                            "deform_mesh(mode='bend') 'angle_deg' must be in -180..=180 (got {angle_deg})"
                        )
                        .into());
                    }
                    Deformation::Bend {
                        origin,
                        length,
                        angle_degrees: angle_deg as f32,
                    }
                }
                "twist" => {
                    let angle_deg = require_f64(args, "angle_deg")?;
                    if !(-3600.0..=3600.0).contains(&angle_deg) {
                        return Err(format!(
                            "deform_mesh(mode='twist') 'angle_deg' must be in -3600..=3600 (got {angle_deg})"
                        )
                        .into());
                    }
                    Deformation::Twist {
                        origin,
                        length,
                        angle_degrees: angle_deg as f32,
                    }
                }
                _ => {
                    let factor = require_f64(args, "factor")?;
                    if !(0.01..=100.0).contains(&factor) {
                        return Err(format!(
                            "deform_mesh(mode='taper') 'factor' must be in 0.01..=100 (got {factor})"
                        )
                        .into());
                    }
                    Deformation::Taper {
                        origin,
                        length,
                        factor: factor as f32,
                    }
                }
            };

            extra.insert("axis".into(), json!(axis));
            extra.insert("origin".into(), json!(origin));
            extra.insert("length".into(), json!(length));

            if axis == "z" {
                commands.push(DocumentCommand::Operation {
                    operation: Operation::Deform {
                        vertices,
                        deformation,
                    },
                    output_prefix,
                });
            } else {
                // Bracket local-Z kernel deformation with exact 90-degree rotations around `origin`.
                let (rot, rot_inv) = axis_to_z_pair(axis);
                let rot_origin = mat_mul_vec3(&rot, origin_f64);
                let offset_fwd = [
                    origin_f64[0] - rot_origin[0],
                    origin_f64[1] - rot_origin[1],
                    origin_f64[2] - rot_origin[2],
                ];
                let inv_origin = mat_mul_vec3(&rot_inv, origin_f64);
                let offset_inv = [
                    origin_f64[0] - inv_origin[0],
                    origin_f64[1] - inv_origin[1],
                    origin_f64[2] - inv_origin[2],
                ];
                commands.push(DocumentCommand::Operation {
                    operation: Operation::Transform {
                        vertices: vertices.clone(),
                        matrix: to_f32_mat3(rot)?,
                        offset: to_f32_vec3(offset_fwd, "deform axis alignment offset")?,
                    },
                    output_prefix: None,
                });
                commands.push(DocumentCommand::Operation {
                    operation: Operation::Deform {
                        vertices: vertices.clone(),
                        deformation,
                    },
                    output_prefix: None,
                });
                commands.push(DocumentCommand::Operation {
                    operation: Operation::Transform {
                        vertices,
                        matrix: to_f32_mat3(rot_inv)?,
                        offset: to_f32_vec3(offset_inv, "deform axis restore offset")?,
                    },
                    output_prefix,
                });
            }
        }
        "spherize" => {
            let origin_f64 = optional_vec3_f64(args, "origin")?.unwrap_or(bbox_center);
            let center = to_f32_vec3(origin_f64, "deform_mesh origin")?;
            let radii_f64 = match optional_vec3_f64(args, "radii")? {
                Some(r) => {
                    if r.iter().any(|&v| v <= 0.0) {
                        return Err("deform_mesh(mode='spherize') 'radii' must be positive".into());
                    }
                    r
                }
                None => [
                    ((bbox_max[0] - bbox_min[0]) * 0.5).max(1e-3),
                    ((bbox_max[1] - bbox_min[1]) * 0.5).max(1e-3),
                    ((bbox_max[2] - bbox_min[2]) * 0.5).max(1e-3),
                ],
            };
            let radii = to_f32_vec3(radii_f64, "deform_mesh radii")?;
            let strength_f64 = optional_f64(args, "strength")?.unwrap_or(0.5);
            if strength_f64 <= 0.0 || strength_f64 > 1.0 {
                return Err(format!(
                    "deform_mesh(mode='spherize') 'strength' must be in (0, 1] (got {strength_f64})"
                )
                .into());
            }
            let strength = strength_f64 as f32;
            if !strength.is_finite() || strength <= 0.0 {
                return Err("deform_mesh 'strength' exceeds finite positive f32".into());
            }

            extra.insert("origin".into(), json!(center));
            extra.insert("radii".into(), json!(radii));
            extra.insert("strength".into(), json!(strength));
            commands.push(DocumentCommand::Operation {
                operation: Operation::Spherize {
                    vertices,
                    center,
                    radii,
                    strength,
                },
                output_prefix,
            });
        }
        "shrink_fatten" => {
            let dist_f64 = require_f64(args, "distance")?;
            if dist_f64 == 0.0 {
                return Err("deform_mesh(mode='shrink_fatten') 'distance' must be nonzero".into());
            }
            let distance = dist_f64 as f32;
            if !distance.is_finite() || distance == 0.0 {
                return Err("deform_mesh 'distance' exceeds finite nonzero f32".into());
            }
            let normal_mode_str = optional_str(args, "normal_mode")?.unwrap_or("area_weighted");
            let normal_mode = match normal_mode_str {
                "area_weighted" => NormalMode::AreaWeighted,
                "angle_weighted" => NormalMode::AngleWeighted,
                other => {
                    return Err(format!(
                        "invalid normal_mode {other:?}; expected \"area_weighted\" or \"angle_weighted\""
                    )
                    .into());
                }
            };

            extra.insert("distance".into(), json!(distance));
            extra.insert("normal_mode".into(), json!(normal_mode_str));
            commands.push(DocumentCommand::Operation {
                operation: Operation::ShrinkFatten {
                    vertices,
                    distance,
                    normal_mode,
                },
                output_prefix,
            });
        }
        "lattice" => {
            let res_val = args
                .get("resolution")
                .ok_or("deform_mesh(mode='lattice') requires 'resolution' [nx, ny, nz]")?;
            let resolution: [u32; 3] = serde_json::from_value(res_val.clone())
                .map_err(|e| format!("field \"resolution\" must be [nx, ny, nz]: {e}"))?;
            if resolution.iter().any(|n| !(2..=5).contains(n)) {
                return Err(
                    "deform_mesh(mode='lattice') 'resolution' axes must be in 2..=5".into(),
                );
            }

            let cp_val = args
                .get("control_points")
                .ok_or("deform_mesh(mode='lattice') requires 'control_points'")?;
            let raw_cps: Vec<[f64; 3]> = serde_json::from_value(cp_val.clone()).map_err(|e| {
                format!("field \"control_points\" must be an array of [x, y, z] points: {e}")
            })?;
            let expected_count =
                (resolution[0] as usize) * (resolution[1] as usize) * (resolution[2] as usize);
            if raw_cps.len() != expected_count {
                return Err(format!(
                    "deform_mesh(mode='lattice') expected {expected_count} control_points for resolution {:?}, got {}",
                    resolution,
                    raw_cps.len()
                )
                .into());
            }
            let mut control_points = Vec::with_capacity(raw_cps.len());
            for (idx, p) in raw_cps.into_iter().enumerate() {
                if p.iter().any(|x| !x.is_finite()) {
                    return Err(format!(
                        "lattice control_points[{idx}] must contain finite numbers"
                    )
                    .into());
                }
                control_points.push(to_f32_vec3(p, "lattice control_point")?);
            }

            let mut min_f64 = optional_vec3_f64(args, "min")?.unwrap_or(bbox_min);
            let mut max_f64 = optional_vec3_f64(args, "max")?.unwrap_or(bbox_max);
            let explicit_bounds = args.get("min").is_some_and(|v| !v.is_null())
                || args.get("max").is_some_and(|v| !v.is_null());
            for k in 0..3 {
                if max_f64[k] - min_f64[k] < 1e-5 {
                    if explicit_bounds {
                        return Err(
                            "deform_mesh(mode='lattice') requires max > min on all axes".into()
                        );
                    }
                    let mid = 0.5 * (min_f64[k] + max_f64[k]);
                    min_f64[k] = mid - 5e-4;
                    max_f64[k] = mid + 5e-4;
                }
            }
            let min = to_f32_vec3(min_f64, "lattice min")?;
            let max = to_f32_vec3(max_f64, "lattice max")?;

            let outside = match optional_str(args, "outside")?.unwrap_or("reject") {
                "reject" => LatticeOutside::Reject,
                "keep" => LatticeOutside::Keep,
                other => {
                    return Err(format!(
                        "invalid lattice outside mode {other:?}; expected \"reject\" or \"keep\""
                    )
                    .into());
                }
            };

            extra.insert("resolution".into(), json!(resolution));
            commands.push(DocumentCommand::Operation {
                operation: Operation::Deform {
                    vertices,
                    deformation: Deformation::Lattice {
                        min,
                        max,
                        resolution,
                        control_points,
                        outside,
                    },
                },
                output_prefix,
            });
        }
        other => {
            return Err(format!(
                "invalid deform_mesh mode {other:?}; expected bend, twist, taper, spherize, shrink_fatten, or lattice"
            )
            .into());
        }
    }

    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn compile_set_auto_smooth(content: &Content, args: &Map<String, Value>) -> Result<CompiledVerb> {
    let angle_deg = optional_f64(args, "angle_deg")?.unwrap_or(35.0);
    if !(0.0..=180.0).contains(&angle_deg) {
        return Err(
            format!("set_auto_smooth 'angle_deg' must be in 0..=180 (got {angle_deg})").into(),
        );
    }
    let (faces, _targeting_all) = resolve_faces_for_game(content, args, "set_auto_smooth", true)?;
    let plan = auto_smooth_edges(&content.mesh, &faces, angle_deg as f32)?;

    let smooth_face_count = plan.smooth_faces.len();
    let sharp_edge_count = plan.sharp_edges.len();
    let soft_edge_count = plan.soft_edges.len();

    let mut commands = Vec::new();
    if !plan.smooth_faces.is_empty() {
        commands.push(DocumentCommand::Operation {
            operation: Operation::SetFaceShading {
                faces: plan.smooth_faces,
                shading: FaceShading::Smooth,
            },
            output_prefix: None,
        });
    }

    let mut sharp_no_seam = Vec::new();
    let mut sharp_with_seam = Vec::new();
    for eid in plan.sharp_edges {
        if content.mesh.edges.get(&eid).is_some_and(|e| e.seam) {
            sharp_with_seam.push(eid);
        } else {
            sharp_no_seam.push(eid);
        }
    }

    let mut soft_no_seam = Vec::new();
    let mut soft_with_seam = Vec::new();
    for eid in plan.soft_edges {
        if content.mesh.edges.get(&eid).is_some_and(|e| e.seam) {
            soft_with_seam.push(eid);
        } else {
            soft_no_seam.push(eid);
        }
    }

    for (edges, seam, crease) in [
        (sharp_no_seam, false, 1.0_f32),
        (sharp_with_seam, true, 1.0_f32),
        (soft_no_seam, false, 0.0_f32),
        (soft_with_seam, true, 0.0_f32),
    ] {
        if !edges.is_empty() {
            commands.push(DocumentCommand::Operation {
                operation: Operation::SetEdgeAttributes {
                    edges,
                    seam,
                    crease,
                },
                output_prefix: None,
            });
        }
    }

    let mut extra = Map::new();
    extra.insert("angle_deg".into(), json!(angle_deg));
    extra.insert("smooth_faces".into(), json!(smooth_face_count));
    extra.insert("sharp_edges".into(), json!(sharp_edge_count));
    extra.insert("soft_edges".into(), json!(soft_edge_count));
    Ok(CompiledVerb {
        commands,
        extra_metadata: extra,
    })
}

fn call_set_auto_smooth(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "set_auto_smooth")?;
    let prepare_only = optional_bool(args, "prepare_only", false)?;
    let prev_mesh = if !prepare_only && session.character_skin.is_some() {
        Some(session.document.mesh().clone())
    } else {
        None
    };

    let mut outcome = execute_compiled_verb(session, "set_auto_smooth", args)?;
    let rig_preserved = prev_mesh
        .as_ref()
        .is_some_and(|prev| session.preserve_character_skin_if_geometry_unchanged(prev));
    if rig_preserved && let ToolSuccess::Json(Value::Object(obj)) = &mut outcome {
        obj.insert("rig_preserved".into(), json!(true));
    }
    Ok(outcome)
}

fn call_remix_asset_in_session(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    use mesh_model::character_skin::{self, RigPreset};
    use mesh_model::game::{RemixOptions, RemixTextureCompression, RemixUvMode};

    let mesh = session.document.mesh();
    if mesh.faces.is_empty() || mesh.vertices.is_empty() {
        return Err(
            "bake_pbr_maps(action='remix_asset') requires a non-empty mesh; build or import geometry first"
                .into(),
        );
    }

    let mut opts = RemixOptions::default();
    if let Some(name) = optional_str(args, "asset_name")? {
        opts.asset_name = name.trim().to_owned();
    }
    if let Some(vox_res) = optional_u32(args, "repair_voxel_resolution")? {
        opts.repair_voxel_resolution = Some(vox_res as usize);
    }
    if let Some(target_tris) = optional_u32(args, "target_triangles")? {
        opts.target_triangles = Some(target_tris as usize);
    }
    opts.quad_retopo = optional_bool(args, "quad_retopo", false)?;
    if let Some(uv_str) = optional_str(args, "uv_mode")? {
        opts.uv_mode = match uv_str {
            "lscm" => RemixUvMode::Lscm,
            "smart" => RemixUvMode::Smart,
            "preserve" => RemixUvMode::Preserve,
            other => {
                return Err(format!(
                    "invalid bake_pbr_maps uv_mode {other:?}; expected lscm, smart, or preserve"
                )
                .into());
            }
        };
    }
    opts.bake_maps = optional_bool(args, "bake_maps", true)?;
    if let Some(res) = optional_u32(args, "resolution")? {
        opts.bake_resolution = res;
    }
    if let Some(ao_samples) = optional_u32(args, "ao_samples")? {
        opts.bake_ao_samples = ao_samples;
    }
    if let Some(rig_str) = optional_str(args, "auto_rig_preset")? {
        opts.auto_rig_preset = Some(match rig_str {
            "biped" => RigPreset::Biped,
            "hero_biped" => RigPreset::HeroBiped,
            "spine_chain" => RigPreset::SpineChain,
            "hinge" => RigPreset::Hinge,
            other => {
                return Err(format!(
                    "invalid bake_pbr_maps auto_rig_preset {other:?}; expected biped, hero_biped, spine_chain, or hinge"
                )
                .into());
            }
        });
    }
    if let Some(raw_ratios) = args.get("lod_ratios").filter(|v| !v.is_null()) {
        let arr = raw_ratios
            .as_array()
            .ok_or("bake_pbr_maps 'lod_ratios' must be an array of numbers")?;
        let mut ratios = Vec::with_capacity(arr.len());
        for item in arr {
            let v = item
                .as_f64()
                .ok_or("bake_pbr_maps 'lod_ratios' entries must be numbers")?;
            ratios.push(v);
        }
        opts.lod_ratios = ratios;
    }
    opts.build_vhacd_colliders = optional_bool(args, "build_vhacd_colliders", false)?;
    if let Some(comp_str) = optional_str(args, "texture_compression")? {
        opts.texture_compression = match comp_str {
            "ktx2_bc7" => RemixTextureCompression::Ktx2Bc7,
            "ktx2_bc1" => RemixTextureCompression::Ktx2Bc1,
            "none" => RemixTextureCompression::None,
            other => {
                return Err(format!(
                    "invalid bake_pbr_maps texture_compression {other:?}; expected ktx2_bc7, ktx2_bc1, or none"
                )
                .into());
            }
        };
    }

    let use_gpu = optional_bool(args, "use_gpu", false)?;
    let export_moldpack_path =
        optional_str(args, "export_moldpack_path")?.map(std::path::PathBuf::from);
    let export_glb_path = optional_str(args, "export_glb_path")?.map(std::path::PathBuf::from);

    let high_poly = mesh.clone();
    let (remixed, executor) = crate::remix_cmd::run_remix_pipeline(&high_poly, &opts, use_gpu)?;

    if let Some(ref mp_path) = export_moldpack_path {
        super::super::tools::write_bytes_atomic(mp_path, &remixed.moldpack_bytes)?;
    }
    if let Some(ref glb_path) = export_glb_path {
        super::super::tools::write_bytes_atomic(glb_path, &remixed.glb_bytes)?;
    }

    let report = remixed.report;
    let remixed_mesh = remixed.mesh;
    let remixed_materials = remixed.materials;
    let remixed_textures = remixed.embedded_textures;
    let remixed_skin = remixed.skin;
    let remixed_lods = remixed.lods;
    let remixed_colliders = remixed.colliders;
    let asset_name = opts.asset_name.clone();

    let req_id = session.next_mcp_request_id("remix_asset");
    let expected_rev = session.document.revision();
    let commands = vec![DocumentCommand::Operation {
        operation: Operation::Game(GameOperation::LoadMesh {
            mesh: Box::new(remixed_mesh),
            replace: true,
            allow_self_intersections: false,
        }),
        output_prefix: Some("remixed".into()),
    }];

    session.apply_or_prepare_commands_with_assets(
        req_id,
        expected_rev,
        commands,
        false,
        ResponseDetail::Compact,
        |new_mesh, new_rev, assets| {
            assets.clear();
            assets.materials = remixed_materials;
            assets.material_names.insert(asset_name, 0);
            assets.embedded_textures = remixed_textures;
            if let Some(skin) = remixed_skin {
                assets.character_skin = Some(character_skin::rebind(new_mesh, new_rev, &skin)?);
            }
            for lod in remixed_lods {
                assets.lods.push(crate::SessionLod {
                    level: lod.level,
                    target_triangles: lod.triangle_count,
                    actual_triangles: lod.triangle_count,
                    mesh: lod.mesh,
                    max_distance_error: lod.max_distance_error,
                    max_normal_error_deg: lod.max_normal_error_deg,
                    source_revision: new_rev,
                });
            }
            for col in remixed_colliders {
                assets.colliders.push(crate::SessionCollider {
                    name: col.name,
                    kind: col.kind,
                    mesh: col.mesh,
                    bounds: (col.bounds.min, col.bounds.max),
                    source_revision: new_rev,
                });
            }
            Ok(())
        },
    )?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "remix_asset",
        "executor": executor,
        "revision": session.document.revision(),
        "document_id": session.document.id(),
        "export_moldpack_path": export_moldpack_path,
        "export_glb_path": export_glb_path,
        "report": report,
    })))
}

fn call_bake_pbr_maps(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "bake_pbr_maps")?;
    if let Some(expected_revision) = optional_u64(args, "expected_revision")? {
        session.guard(expected_revision)?;
    }

    let action = optional_str(args, "action")?.unwrap_or("bake");
    match action {
        "capture_high_poly" => {
            let mesh = session.document.mesh();
            if mesh.faces.is_empty() || mesh.vertices.is_empty() {
                return Err(
                    "bake_pbr_maps(action='capture_high_poly') requires a non-empty mesh; build or sculpt geometry first"
                        .into(),
                );
            }
            let vertices = mesh.vertices.len();
            let faces = mesh.faces.len();
            let triangles: usize = mesh
                .faces
                .values()
                .map(|f| f.vertices.len().saturating_sub(2) + 2 * f.hole_starts.len())
                .sum();
            let captured_revision = session.document.revision();
            let captured_mesh = mesh.clone();
            session.document.set_high_poly_source(Some(captured_mesh));
            return Ok(ToolSuccess::Json(json!({
                "action": "capture_high_poly",
                "vertices": vertices,
                "faces": faces,
                "triangles": triangles,
                "captured_revision": captured_revision,
            })));
        }
        "clear_high_poly" => {
            session.document.set_high_poly_source(None);
            return Ok(ToolSuccess::Json(json!({
                "action": "clear_high_poly",
                "cleared": true,
            })));
        }
        "remix_asset" => {
            return call_remix_asset_in_session(session, args);
        }
        "bake" => {}
        other => {
            return Err(format!(
                "invalid bake_pbr_maps action {other:?}; expected \"bake\", \"capture_high_poly\", \"clear_high_poly\", or \"remix_asset\""
            )
            .into());
        }
    }

    if session.document.mesh().faces.is_empty() || session.document.mesh().vertices.is_empty() {
        return Err(
            "bake_pbr_maps requires a non-empty mesh; build geometry and unwrap UVs first".into(),
        );
    }

    let ao_samples = optional_u32(args, "ao_samples")?.unwrap_or(16);
    if !(4..=64).contains(&ao_samples) {
        return Err(
            format!("bake_pbr_maps 'ao_samples' must be in 4..=64 (got {ao_samples})").into(),
        );
    }

    let vertex_colors_only = optional_bool(args, "vertex_colors_only", false)?;
    let vertex_color_cfg = match optional_str(args, "vertex_color_mode")? {
        None => None,
        Some(raw) => {
            let (mode_str, mode) = match raw {
                "ambient_occlusion" => ("ambient_occlusion", VertexColorMode::AmbientOcclusion),
                "curvature" => ("curvature", VertexColorMode::Curvature),
                "terrain_splat" => ("terrain_splat", VertexColorMode::TerrainSplat),
                "packed_utility" => ("packed_utility", VertexColorMode::PackedUtility),
                other => {
                    return Err(format!(
                        "invalid bake_pbr_maps vertex_color_mode {other:?}; expected ambient_occlusion, curvature, terrain_splat, or packed_utility"
                    )
                    .into());
                }
            };
            let mut vc_opts = VertexColorOptions {
                mode,
                ..VertexColorOptions::default()
            };
            if args.get("ao_samples").is_some_and(|v| !v.is_null()) {
                vc_opts.ao_samples = ao_samples;
            }
            if let Some(gain) = optional_f64(args, "curvature_gain")? {
                let gf = gain as f32;
                if !gf.is_finite() || gf <= 0.0 {
                    return Err("bake_pbr_maps 'curvature_gain' must be finite and positive".into());
                }
                vc_opts.curvature_gain = gf;
            }
            if let Some(sh) = optional_f64(args, "snow_height")? {
                let sf = sh as f32;
                if !sf.is_finite() {
                    return Err("bake_pbr_maps 'snow_height' exceeds finite f32 range".into());
                }
                vc_opts.snow_height = sf;
            }
            if let Some(rs) = optional_f64(args, "rock_slope_threshold")? {
                let rf = rs as f32;
                if !rf.is_finite() || !(0.0..=1.0).contains(&rf) {
                    return Err(
                        "bake_pbr_maps 'rock_slope_threshold' must be finite in 0.0..=1.0".into(),
                    );
                }
                vc_opts.rock_slope_threshold = rf;
            }
            Some((mode_str, vc_opts))
        }
    };
    if vertex_colors_only && vertex_color_cfg.is_none() {
        return Err(
            "bake_pbr_maps(vertex_colors_only=true) requires 'vertex_color_mode' to be set".into(),
        );
    }

    if vertex_colors_only && let Some((mode_str, vc_opts)) = vertex_color_cfg {
        let vc_stats = apply_vertex_color_bake(session, &vc_opts, mode_str)?;
        return Ok(ToolSuccess::Json(json!({
            "vertex_colors_only": true,
            "vertex_colors": vc_stats,
            "revision": session.document.revision(),
            "document_id": session.document.id(),
        })));
    }

    let resolution = optional_u32(args, "resolution")?.unwrap_or(256);
    if !(64..=MAX_BAKE_SIZE).contains(&resolution) {
        return Err(format!(
            "bake_pbr_maps 'resolution' must be in 64..={MAX_BAKE_SIZE} (got {resolution})"
        )
        .into());
    }
    let ssaa_2x2 = optional_bool(args, "ssaa_2x2", false)?;

    let ao_radius = match optional_f64(args, "ao_radius")? {
        Some(r) => {
            if r <= 0.0 {
                return Err("bake_pbr_maps 'ao_radius' must be positive".into());
            }
            let r_f32 = r as f32;
            if !r_f32.is_finite() || r_f32 <= 0.0 {
                return Err("bake_pbr_maps 'ao_radius' exceeds finite positive f32".into());
            }
            Some(r_f32)
        }
        None => None,
    };

    let bake_ao = optional_bool(args, "bake_ao", true)?;
    let bake_curvature = optional_bool(args, "bake_curvature", true)?;
    let bake_normal = optional_bool(args, "bake_normal", true)?;
    if !bake_ao && !bake_curvature && !bake_normal {
        return Err(
            "bake_pbr_maps requires at least one of bake_ao, bake_curvature, or bake_normal to be true"
                .into(),
        );
    }

    let dilation_px = optional_u32(args, "dilation_px")?.unwrap_or(4);
    if dilation_px > 16 {
        return Err(
            format!("bake_pbr_maps 'dilation_px' must be in 0..=16 (got {dilation_px})").into(),
        );
    }

    let occlusion_strength = parse_unit_f32(args, "occlusion_strength", 1.0)?;
    let normal_scale_f64 = optional_f64(args, "normal_scale")?.unwrap_or(1.0);
    if normal_scale_f64 < 0.0 {
        return Err(
            format!("bake_pbr_maps 'normal_scale' must be >= 0 (got {normal_scale_f64})").into(),
        );
    }
    let normal_scale = normal_scale_f64 as f32;
    if !normal_scale.is_finite() {
        return Err("bake_pbr_maps 'normal_scale' exceeds finite f32 range".into());
    }

    let attach_to_materials = optional_bool(args, "attach_to_materials", true)?;
    let output_dir = match optional_str(args, "output_dir")? {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err("bake_pbr_maps 'output_dir' must be non-empty when provided".into());
            }
            Some(std::path::PathBuf::from(trimmed))
        }
        None => None,
    };

    let use_high_poly = optional_bool(args, "use_high_poly", false)?;
    let high_poly_checkpoint = match optional_str(args, "high_poly_checkpoint")? {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(
                    "bake_pbr_maps 'high_poly_checkpoint' must be non-empty when provided".into(),
                );
            }
            Some(std::path::PathBuf::from(trimmed))
        }
        None => None,
    };
    let cage_distance = match optional_f64(args, "cage_distance")? {
        Some(d) => {
            if d <= 0.0 {
                return Err("bake_pbr_maps 'cage_distance' must be positive".into());
            }
            let f = d as f32;
            if !f.is_finite() || f <= 0.0 {
                return Err("bake_pbr_maps 'cage_distance' exceeds finite positive f32".into());
            }
            Some(f)
        }
        None => None,
    };
    let max_ray_distance = match optional_f64(args, "max_ray_distance")? {
        Some(d) => {
            if d <= 0.0 {
                return Err("bake_pbr_maps 'max_ray_distance' must be positive".into());
            }
            let f = d as f32;
            if !f.is_finite() || f <= 0.0 {
                return Err("bake_pbr_maps 'max_ray_distance' exceeds finite positive f32".into());
            }
            Some(f)
        }
        None => None,
    };

    let use_gpu = optional_bool(args, "use_gpu", false)?;
    let opts = BakeOptions {
        resolution,
        ao_samples,
        ao_radius,
        bake_ao,
        bake_curvature,
        bake_normal,
        dilation_px,
    };
    let executor = if use_gpu { "wgpu_compute" } else { "cpu" };
    let (maps, high_to_low) = if use_gpu {
        if high_poly_checkpoint.is_some() || use_high_poly || ssaa_2x2 {
            return Err(
                "bake_pbr_maps(use_gpu=true) currently supports single-mesh AO baking without high_poly_checkpoint, use_high_poly, or ssaa_2x2"
                    .into(),
            );
        }
        if !bake_ao {
            return Err(
                "bake_pbr_maps(use_gpu=true) requires bake_ao=true (only BVH2 AO runs on WGSL compute)"
                    .into(),
            );
        }
        (bake_pbr_maps_gpu(session.document.mesh(), &opts)?, false)
    } else if let Some(checkpoint_path) = &high_poly_checkpoint {
        let bytes = std::fs::read(checkpoint_path).map_err(|e| {
            format!(
                "bake_pbr_maps failed to read high_poly_checkpoint {:?}: {e}",
                checkpoint_path
            )
        })?;
        let doc = mesh_document::Document::from_binary(&bytes).map_err(|e| {
            format!(
                "bake_pbr_maps failed to decode GEOMBIN1 checkpoint {:?}: {e}",
                checkpoint_path
            )
        })?;
        let high_poly = doc.mesh();
        if high_poly.faces.is_empty() || high_poly.vertices.is_empty() {
            return Err(format!(
                "bake_pbr_maps high_poly_checkpoint {:?} contains an empty mesh",
                checkpoint_path
            )
            .into());
        }
        if ssaa_2x2 {
            let ext = super::with_validated_session_mesh(session, || {
                Ok(bake_extended_maps(
                    session.document.mesh(),
                    HighPolySource::Mesh(high_poly),
                    None,
                    &ExtendedBakeOptions {
                        resolution,
                        ssaa_2x2: true,
                        ao_samples,
                        ao_radius,
                        cage_distance,
                        max_ray_distance,
                        dilation_px,
                        bake_normal,
                        bake_ao,
                        bake_curvature,
                        bake_height: false,
                        bake_thickness: false,
                        bake_bent_normal: false,
                        bake_color_id: false,
                        transfer_albedo: false,
                        transfer_metallic_roughness: false,
                        transfer_emissive: false,
                        ..ExtendedBakeOptions::default()
                    },
                )?)
            })?;
            (
                mesh_model::game::BakedMaps {
                    resolution: ext.resolution,
                    ao_png: ext.ao_png,
                    curvature_png: ext.curvature_png,
                    normal_png: ext.normal_png,
                    coverage: ext.coverage,
                    mean_ao: ext.mean_ao,
                    rasterized_texels: ext.rasterized_texels,
                },
                true,
            )
        } else {
            let h2l_opts = HighToLowBakeOptions {
                bake: opts,
                cage_distance,
                max_ray_distance,
            };
            (
                super::with_validated_session_mesh(session, || {
                    Ok(bake_high_to_low(
                        session.document.mesh(),
                        high_poly,
                        &h2l_opts,
                    )?)
                })?,
                true,
            )
        }
    } else if use_high_poly {
        let high_poly = session.high_poly_source.as_ref().ok_or(
            "bake_pbr_maps(use_high_poly=true) requires a captured high-poly mesh; call bake_pbr_maps(action='capture_high_poly') while on the high-poly mesh first (or pass 'high_poly_checkpoint')",
        )?;
        if ssaa_2x2 {
            let ext = bake_extended_maps(
                session.document.mesh(),
                HighPolySource::Mesh(high_poly),
                None,
                &ExtendedBakeOptions {
                    resolution,
                    ssaa_2x2: true,
                    ao_samples,
                    ao_radius,
                    cage_distance,
                    max_ray_distance,
                    dilation_px,
                    bake_normal,
                    bake_ao,
                    bake_curvature,
                    bake_height: false,
                    bake_thickness: false,
                    bake_bent_normal: false,
                    bake_color_id: false,
                    transfer_albedo: false,
                    transfer_metallic_roughness: false,
                    transfer_emissive: false,
                    ..ExtendedBakeOptions::default()
                },
            )?;
            (
                mesh_model::game::BakedMaps {
                    resolution: ext.resolution,
                    ao_png: ext.ao_png,
                    curvature_png: ext.curvature_png,
                    normal_png: ext.normal_png,
                    coverage: ext.coverage,
                    mean_ao: ext.mean_ao,
                    rasterized_texels: ext.rasterized_texels,
                },
                true,
            )
        } else {
            let h2l_opts = HighToLowBakeOptions {
                bake: opts,
                cage_distance,
                max_ray_distance,
            };
            (
                bake_high_to_low(session.document.mesh(), high_poly, &h2l_opts)?,
                true,
            )
        }
    } else if ssaa_2x2 {
        let ext = bake_extended_maps(
            session.document.mesh(),
            HighPolySource::Mesh(session.document.mesh()),
            None,
            &ExtendedBakeOptions {
                resolution,
                ssaa_2x2: true,
                ao_samples,
                ao_radius,
                cage_distance,
                max_ray_distance,
                dilation_px,
                bake_normal,
                bake_ao,
                bake_curvature,
                bake_height: false,
                bake_thickness: false,
                bake_bent_normal: false,
                bake_color_id: false,
                transfer_albedo: false,
                transfer_metallic_roughness: false,
                transfer_emissive: false,
                ..ExtendedBakeOptions::default()
            },
        )?;
        (
            mesh_model::game::BakedMaps {
                resolution: ext.resolution,
                ao_png: ext.ao_png,
                curvature_png: ext.curvature_png,
                normal_png: ext.normal_png,
                coverage: ext.coverage,
                mean_ao: ext.mean_ao,
                rasterized_texels: ext.rasterized_texels,
            },
            false,
        )
    } else {
        (
            super::with_validated_session_mesh(session, || {
                Ok(bake_procedural_maps(session.document.mesh(), &opts)?)
            })?,
            false,
        )
    };

    if let Some(dir) = &output_dir {
        std::fs::create_dir_all(dir)?;
    }

    let ao_bytes = maps.ao_png.as_ref().map(Vec::len);
    let curvature_bytes = maps.curvature_png.as_ref().map(Vec::len);
    let normal_bytes = maps.normal_png.as_ref().map(Vec::len);
    let has_ao = maps.ao_png.is_some();
    let has_normal = maps.normal_png.is_some();

    let mut written_files: Vec<String> = Vec::new();
    let mut baked_textures: Vec<(String, Vec<u8>)> = Vec::new();
    for (filename, png_opt) in [
        ("baked_ao.png", maps.ao_png),
        ("baked_curvature.png", maps.curvature_png),
        ("baked_normal.png", maps.normal_png),
    ] {
        if let Some(png_bytes) = png_opt {
            if let Some(dir) = &output_dir {
                let file_path = dir.join(filename);
                std::fs::write(&file_path, &png_bytes)?;
                written_files.push(file_path.to_string_lossy().into_owned());
            }
            baked_textures.push((filename.to_owned(), png_bytes));
        }
    }

    let mut attached_materials = 0usize;
    if !baked_textures.is_empty() || (attach_to_materials && (has_ao || has_normal)) {
        session.commit_game_assets_update(|assets, _| {
            for (filename, png_bytes) in baked_textures {
                assets.embedded_textures.insert(filename, png_bytes);
            }
            if attach_to_materials && (has_ao || has_normal) {
                if assets.materials.is_empty() {
                    let default_mat = Material {
                        name: Some("default_pbr".into()),
                        ..Material::default()
                    };
                    assets.materials.insert(0, default_mat);
                    assets.material_names.insert("default_pbr".into(), 0);
                }
                for mat in assets.materials.values_mut() {
                    if has_ao {
                        mat.occlusion_texture = Some(TextureReference {
                            uri: "baked_ao.png".into(),
                            tex_coord: 0,
                        });
                        mat.occlusion_strength = Some(occlusion_strength);
                    }
                    if has_normal {
                        mat.normal_texture = Some(TextureReference {
                            uri: "baked_normal.png".into(),
                            tex_coord: 0,
                        });
                        mat.normal_scale = Some(normal_scale);
                    }
                }
                attached_materials = assets.materials.len();
            }
            Ok(())
        })?;
    }

    let vertex_colors_json = match vertex_color_cfg {
        Some((mode_str, vc_opts)) => Some(apply_vertex_color_bake(session, &vc_opts, mode_str)?),
        None => None,
    };

    let mut payload = json!({
        "executor": executor,
        "high_to_low": high_to_low,
        "ssaa_2x2": ssaa_2x2,
        "resolution": maps.resolution,
        "coverage": maps.coverage,
        "mean_ao": maps.mean_ao,
        "rasterized_texels": maps.rasterized_texels,
        "maps": {
            "ao_bytes": ao_bytes,
            "curvature_bytes": curvature_bytes,
            "normal_bytes": normal_bytes,
        },
        "attached_materials": attached_materials,
        "written_files": written_files,
        "revision": session.document.revision(),
        "document_id": session.document.id(),
    });
    if let (Some(vc), Some(obj)) = (vertex_colors_json, payload.as_object_mut()) {
        obj.insert("vertex_colors".into(), vc);
    }

    Ok(ToolSuccess::Json(payload))
}

fn apply_vertex_color_bake(
    session: &mut Session,
    vc_opts: &VertexColorOptions,
    mode_str: &'static str,
) -> Result<Value> {
    let report = super::with_validated_session_mesh(session, || {
        Ok(bake_vertex_colors(session.document.mesh(), vc_opts)?)
    })?;
    let prev_mesh = session
        .character_skin
        .as_ref()
        .map(|_| session.document.mesh().clone());
    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("bake_vertex_colors");
    session
        .execute(Request::Apply {
            detail: ResponseDetail::Compact,
            request_id,
            expected_revision,
            commands: vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(report.mesh),
                    replace: true,
                    allow_self_intersections: false,
                }),
                output_prefix: None,
            }],
        })
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;
    let rig_preserved = prev_mesh
        .as_ref()
        .is_some_and(|prev| session.preserve_character_skin_if_geometry_unchanged(prev));

    let mut out = json!({
        "mode": mode_str,
        "colored_faces": report.stats.colored_faces,
        "colored_vertices": report.stats.colored_vertices,
        "mean_rgba": report.stats.mean_rgba,
        "min_ao": report.stats.min_ao,
        "max_ao": report.stats.max_ao,
    });
    if rig_preserved && let Some(obj) = out.as_object_mut() {
        obj.insert("rig_preserved".into(), json!(true));
    }
    Ok(out)
}

fn dilate_gray_buffer(
    width: usize,
    height: usize,
    valid: &[bool],
    buf: &mut [u8],
    iterations: u32,
) {
    if iterations == 0 || width == 0 || height == 0 {
        return;
    }
    let mut mask = valid.to_vec();
    let mut next_mask = mask.clone();
    let mut next_buf = buf.to_vec();
    const OFFSETS: [(isize, isize); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
    for _ in 0..iterations {
        let mut changed = false;
        for y in 0..height {
            for x in 0..width {
                let idx = y * width + x;
                if mask[idx] {
                    continue;
                }
                let mut cnt = 0u32;
                let mut sum = 0u32;
                for (dx, dy) in OFFSETS {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx < 0 || ny < 0 || nx >= width as isize || ny >= height as isize {
                        continue;
                    }
                    let nidx = (ny as usize) * width + (nx as usize);
                    if mask[nidx] {
                        cnt += 1;
                        sum += u32::from(buf[nidx]);
                    }
                }
                if let Some(avg) = sum.checked_div(cnt) {
                    changed = true;
                    next_mask[idx] = true;
                    next_buf[idx] = avg as u8;
                }
            }
        }
        if !changed {
            break;
        }
        mask.copy_from_slice(&next_mask);
        buf.copy_from_slice(&next_buf);
    }
}

fn bake_pbr_maps_gpu(mesh: &PolyMesh, opts: &BakeOptions) -> Result<mesh_model::game::BakedMaps> {
    use mesh_gpu::GpuContext;
    use mesh_gpu::ao_compute::{AoBakeOptions, GpuAoBaker, GpuAoTexel};
    use mesh_gpu::pbr_compute::rasterize_mesh_uv_texels;

    let ctx = GpuContext::new()
        .map_err(|e| format!("bake_pbr_maps(use_gpu=true) GPU unavailable: {e}"))?;
    let res = opts.resolution;
    let texels = rasterize_mesh_uv_texels(mesh, res, res)
        .map_err(|e| format!("bake_pbr_maps(use_gpu=true) UV rasterization failed: {e}"))?;

    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for i in 0..3 {
            bmin[i] = bmin[i].min(f64::from(p[i]));
            bmax[i] = bmax[i].max(f64::from(p[i]));
        }
    }
    let diag =
        ((bmax[0] - bmin[0]).powi(2) + (bmax[1] - bmin[1]).powi(2) + (bmax[2] - bmin[2]).powi(2))
            .sqrt();
    let max_distance = opts
        .ao_radius
        .unwrap_or_else(|| ((diag * 0.25) as f32).max(0.05));

    let ao_texels: Vec<GpuAoTexel> = texels
        .iter()
        .enumerate()
        .map(|(i, t)| GpuAoTexel {
            position: t.world_pos,
            valid: t.valid,
            normal: t.normal,
            seed: (i as u32).wrapping_mul(0x9E37_79B9) ^ 42,
        })
        .collect();
    let baker = GpuAoBaker::new(&ctx)
        .map_err(|e| format!("bake_pbr_maps(use_gpu=true) GPU AO pipeline error: {e}"))?;
    let ao_opts = AoBakeOptions {
        ao_samples: opts.ao_samples,
        max_distance,
        bias: 1.0e-3,
        seed: 42,
    };
    let ao_values = baker
        .bake_ao(&ctx, mesh, &ao_texels, &ao_opts)
        .map_err(|e| format!("bake_pbr_maps(use_gpu=true) GPU AO bake failed: {e}"))?;

    let valid_mask: Vec<bool> = texels.iter().map(|t| t.valid != 0).collect();
    let mut rasterized_texels = 0usize;
    let mut sum_ao = 0.0_f64;
    let mut ao_gray = vec![255u8; ao_values.len()];
    for (i, &is_valid) in valid_mask.iter().enumerate() {
        if is_valid {
            rasterized_texels += 1;
            let v = ao_values[i].clamp(0.0, 1.0);
            sum_ao += f64::from(v);
            ao_gray[i] = (v * 255.0).round() as u8;
        }
    }
    dilate_gray_buffer(
        res as usize,
        res as usize,
        &valid_mask,
        &mut ao_gray,
        opts.dilation_px,
    );

    let mut ao_png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut ao_png, res, res);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("failed to write GPU AO PNG header: {e}"))?;
        writer
            .write_image_data(&ao_gray)
            .map_err(|e| format!("failed to write GPU AO PNG data: {e}"))?;
    }

    let total_texels = (res as usize) * (res as usize);
    let coverage = if total_texels > 0 {
        (rasterized_texels as f64 / total_texels as f64) as f32
    } else {
        0.0
    };
    let mean_ao = if rasterized_texels > 0 {
        (sum_ao / rasterized_texels as f64) as f32
    } else {
        1.0
    };

    let (curvature_png, normal_png) = if opts.bake_curvature || opts.bake_normal {
        let mut cpu_opts = opts.clone();
        cpu_opts.bake_ao = false;
        let other = bake_procedural_maps(mesh, &cpu_opts)?;
        (other.curvature_png, other.normal_png)
    } else {
        (None, None)
    };

    Ok(mesh_model::game::BakedMaps {
        resolution: res,
        ao_png: Some(ao_png),
        curvature_png,
        normal_png,
        coverage,
        mean_ao,
        rasterized_texels,
    })
}

#[cfg(test)]
mod gpu_bake_mcp_tests {
    use super::*;

    fn session_with_uv_box() -> Session {
        let mut session = Session::new(true).expect("reference session");
        let req_id = session.next_mcp_request_id("box");
        let rev = session.document.revision();
        session
            .execute(Request::Apply {
                detail: ResponseDetail::Compact,
                request_id: req_id,
                expected_revision: rev,
                commands: vec![DocumentCommand::Operation {
                    operation: Operation::Primitive(Primitive::Box {
                        size: [1.0, 1.0, 1.0],
                    }),
                    output_prefix: None,
                }],
            })
            .expect("create box");
        let faces: Vec<FaceId> = session.document.mesh().faces.keys().copied().collect();
        let req_id2 = session.next_mcp_request_id("uv");
        let rev2 = session.document.revision();
        session
            .execute(Request::Apply {
                detail: ResponseDetail::Compact,
                request_id: req_id2,
                expected_revision: rev2,
                commands: vec![DocumentCommand::Operation {
                    operation: Operation::Game(GameOperation::Edit {
                        faces,
                        edit: GameEdit::SmartUnwrapPack {
                            angle_limit_deg: 45.0,
                            margin: 0.02,
                            texel_density: None,
                            texture_size: 128,
                        },
                    }),
                    output_prefix: None,
                }],
            })
            .expect("unwrap uv");
        session
    }

    #[test]
    fn bake_pbr_maps_gpu_ao_reports_wgpu_compute() {
        let mut session = session_with_uv_box();
        let mut args = Map::new();
        args.insert("resolution".into(), json!(128));
        args.insert("ao_samples".into(), json!(16));
        args.insert("bake_ao".into(), json!(true));
        args.insert("bake_curvature".into(), json!(false));
        args.insert("bake_normal".into(), json!(false));
        args.insert("use_gpu".into(), json!(true));

        let has_adapter = mesh_gpu::GpuContext::new().is_ok();
        let start = std::time::Instant::now();
        let result = call_bake_pbr_maps(&mut session, &args);
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

        if has_adapter {
            let ToolSuccess::Json(val) = result.expect("GPU bake_pbr_maps should succeed") else {
                panic!("expected JSON ToolSuccess");
            };
            assert_eq!(val["executor"], json!("wgpu_compute"));
            assert!(val["maps"]["ao_bytes"].as_u64().unwrap_or(0) > 0);
            assert!(val["rasterized_texels"].as_u64().unwrap_or(0) > 0);
            println!(
                "MCP bake_pbr_maps(use_gpu=true, 128x128, 16 samples): executor={}, mean_ao={}, elapsed={elapsed_ms:.2}ms",
                val["executor"], val["mean_ao"]
            );
        } else {
            assert!(result.is_err());
        }
    }

    #[test]
    fn mcp_boolean_op_seam_fillet_and_deform_mesh_multires_sculpt_preserve_53_tools() {
        let defs = crate::mcp::tools::definitions();
        assert_eq!(
            defs.as_array().expect("tool array").len(),
            53,
            "MCP tool count must stay strictly 53"
        );

        // 1. Live MCP `boolean_op` with `seam_fillet_width`
        let mut session = session_with_uv_box();
        let mut bool_args = Map::new();
        bool_args.insert("operation".into(), json!("difference"));
        bool_args.insert(
            "tool".into(),
            json!({
                "kind": "cylinder",
                "radius": 0.25,
                "height": 1.6,
                "segments": 16
            }),
        );
        bool_args.insert("seam_fillet_width".into(), json!(0.03));
        bool_args.insert("seam_fillet_segments".into(), json!(2));
        bool_args.insert("seam_fillet_profile".into(), json!(0.5));
        let ToolSuccess::Json(bool_val) =
            crate::mcp::modeling::call(&mut session, "boolean_op", &bool_args)
                .expect("MCP boolean_op with seam_fillet_width")
        else {
            panic!("expected JSON from boolean_op");
        };
        assert!(
            bool_val["seam_fillet"]["filleted_edge_count"]
                .as_u64()
                .unwrap_or(0)
                > 0,
            "expected filleted seam edges via MCP boolean_op: {bool_val}"
        );
        mesh_model::validate(session.document.mesh()).expect("validated filleted session mesh");

        // 2. Live MCP `deform_mesh(mode="multires_sculpt")` with baked displacement maps
        let mut sculpt_session = session_with_uv_box();
        let mut sculpt_args = Map::new();
        sculpt_args.insert("mode".into(), json!("multires_sculpt"));
        sculpt_args.insert("multires_levels".into(), json!(2));
        sculpt_args.insert("bake_resolution".into(), json!(64));
        sculpt_args.insert(
            "multires_brushes".into(),
            json!([
                {
                    "kind": "inflate",
                    "center": [0.0, 0.0, 0.5],
                    "radius": 0.45,
                    "strength": 0.08
                }
            ]),
        );
        let ToolSuccess::Json(sculpt_val) =
            crate::mcp::modeling::call(&mut sculpt_session, "deform_mesh", &sculpt_args)
                .expect("MCP deform_mesh(mode=multires_sculpt)")
        else {
            panic!("expected JSON from deform_mesh");
        };
        assert_eq!(sculpt_val["mode"], json!("multires_sculpt"));
        assert!(
            sculpt_val["stroke_stats"][0]["affected_vertices"]
                .as_u64()
                .unwrap_or(0)
                > 0,
            "expected sculpted vertices: {sculpt_val}"
        );
        assert!(
            sculpt_session
                .embedded_textures
                .contains_key("multires_normal.png"),
            "expected embedded multires_normal.png"
        );
        assert!(
            sculpt_session
                .embedded_textures
                .contains_key("multires_height.png"),
            "expected embedded multires_height.png"
        );
        assert!(
            sculpt_session
                .embedded_textures
                .contains_key("multires_ao.png"),
            "expected embedded multires_ao.png"
        );
    }
}
