//! Phase 16 flat rigging, auto-skinning, animation, pose verification & skinned GLB export MCP verb (`rig_and_skin`).
use super::*;
use mesh_model::{
    assembly::Frame,
    character_skin,
    character_weights::{WeightNormalization, WeightSmooth, smooth_weights},
    game::{
        CharacterArchetype, CharacterBaseOptions, CharacterPartInput, CharacterPose,
        CharacterSocket, ComposeCharacterOptions, EquipmentSlot, FitEquipmentOptions,
        GameOperation, GarmentShellOptions, HairGeometryMode, HairOptions, HairStyle,
        MaskBodyRegionsOptions, PoseClippingOptions, QuadRetopoOptions, ResolveClippingOptions,
        SdfBlendOptions, SdfBoolOp, SdfNode, SdfPrimitiveKind, SkinningEvalMode,
        audit_pose_clipping, build_character_base, build_character_hair, build_sdf_blend_mesh,
        compose_skinned_character, export, extract_garment_shell, fit_equipment_to_body,
        mask_body_regions, quad_retopo_mesh, resolve_pose_clipping,
    },
    import::{ImportOptions, import_glb},
    moldpack::{
        MOLDPAK_FLAG_EXTENDED_SKIN, MOLDPAK_FLAG_INDEXED, MoldPack, PackRagdollCapsule, PackSocket,
        pack_asset_from_mesh,
    },
};
use std::path::Path;

const DEFAULT_FALLOFF: f64 = 3.0;
const DEFAULT_AUTO_SMOOTH_ITERATIONS: u32 = 4;
const DEFAULT_AUTO_SMOOTH_FACTOR: f64 = 0.45;
const DEFAULT_MAX_INFLUENCES: u32 = 4;
const DEFAULT_MIN_WEIGHT: f64 = 1e-4;
const DEFAULT_SMOOTH_ITERATIONS: u32 = 2;
const DEFAULT_SMOOTH_FACTOR: f64 = 0.4;
const MIN_CHAIN_BONES: u32 = 2;
const MAX_CHAIN_BONES: u32 = 32;
const MAX_SMOOTH_ITERATIONS: u32 = 32;
const DEFAULT_PROCEDURAL_DURATION: f64 = 2.0;
const DEFAULT_PROCEDURAL_AMPLITUDE: f64 = 1.0;
const MAX_PROCEDURAL_AMPLITUDE: f64 = 3.0;
const DEFAULT_MORPH_STRENGTH: f64 = 0.25;
const MAX_MORPH_WEIGHT_ABS: f32 = 16.0;

pub(super) fn is_rig_tool(name: &str) -> bool {
    matches!(
        name,
        "rig_and_skin" | "character_sculpt" | "animate_character" | "morph_character"
    )
}

fn custom_bone_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string", "description": "Unique bone name (1..=128 non-control chars)." },
            "parent": {
                "description": "Optional parent bone name or zero-based earlier index.",
                "oneOf": [
                    { "type": "string" },
                    { "type": "integer", "minimum": 0 },
                    { "type": "null" }
                ]
            },
            "position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "rotation_deg": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, 0.0] }
        },
        "required": ["name", "position"],
        "additionalProperties": false
    })
}

fn pose_bone_delta_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "translation": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, 0.0] },
            "rotation_deg": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, 0.0] }
        },
        "additionalProperties": false
    })
}

fn morph_delta_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "vertex": { "type": "integer", "minimum": 0, "description": "Zero-based vertex ordinal in ascending VertexId order." },
            "offset": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
        },
        "required": ["vertex", "offset"],
        "additionalProperties": false
    })
}

fn clip_key_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "time": { "type": "number", "minimum": 0.0 },
            "bones": { "type": "object", "additionalProperties": pose_bone_delta_schema() },
            "morph_weights": { "type": "object", "additionalProperties": { "type": "number" } }
        },
        "required": ["time"],
        "additionalProperties": false
    })
}

fn sdf_node_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": { "type": "string", "enum": ["sphere", "capsule", "ellipsoid", "rounded_box", "torus"] },
            "op": { "type": "string", "enum": ["smooth_union", "smooth_subtract", "smooth_intersect"], "default": "smooth_union" },
            "blend_radius": { "type": "number", "minimum": 0.0, "default": 0.0 },
            "mirror_x": { "type": "boolean", "default": false },
            "label": { "type": "string" },
            "center": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "radius": { "type": "number", "minimum": 0.0 },
            "start": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "end": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "radius_start": { "type": "number", "exclusiveMinimum": 0.0 },
            "radius_end": { "type": "number", "exclusiveMinimum": 0.0 },
            "radii": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "rotation_deg": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "half_extents": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "major_radius": { "type": "number", "exclusiveMinimum": 0.0 },
            "minor_radius": { "type": "number", "exclusiveMinimum": 0.0 },
            "axis": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
        },
        "required": ["kind"],
        "additionalProperties": false
    })
}

fn compose_attachment_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": { "type": "string" },
            "glb_path": { "type": "string" },
            "rigid_bone_name": { "type": "string" },
            "allow_self_intersections": { "type": "boolean" }
        },
        "required": ["name", "glb_path"],
        "additionalProperties": false
    })
}

fn character_sculpt_schema() -> Value {
    let mut props = Map::new();
    let base_and_sdf = json!({
        "action": {
            "type": "string",
            "enum": [
                "build_character_base",
                "sdf_sculpt",
                "quad_retopo",
                "extract_garment_shell",
                "add_hair",
                "compose_character",
                "mask_body_regions",
                "fit_equipment",
                "audit_pose_clipping",
                "resolve_pose_clipping"
            ],
            "description": "Character sculpting, garment, hair, retopo, wardrobe fitting/masking, pose-swept clipping audit/pushout, or multi-part composition action."
        },
        "archetype": { "type": "string", "enum": ["heroic", "stylized", "athletic", "stout", "quadruped"], "default": "heroic" },
        "pose": { "type": "string", "enum": ["a_pose", "t_pose"], "default": "a_pose" },
        "height": { "type": "number", "minimum": 0.2, "maximum": 10.0 },
        "head_ratio": { "type": "number", "minimum": 0.08, "maximum": 0.25 },
        "shoulder_width": { "type": "number", "minimum": 0.6, "maximum": 1.6 },
        "hip_width": { "type": "number", "minimum": 0.6, "maximum": 1.6 },
        "torso_taper": { "type": "number", "minimum": 0.6, "maximum": 1.5 },
        "limb_thickness": { "type": "number", "minimum": 0.6, "maximum": 1.6 },
        "resolution": { "type": "integer", "minimum": 12, "maximum": 128, "description": "SDF grid resolution (build_character_base: 16..=48; sdf_sculpt: 12..=64 on CPU, 12..=128 with use_gpu=true)." },
        "use_gpu": { "type": "boolean", "default": false, "description": "When true (for action='sdf_sculpt'), evaluate the 3D SDF scalar grid on the hardware GPU via mesh_gpu::GpuSdfEvaluator (WGSL compute, supporting up to resolution=128). Returns an explicit error if no GPU adapter is available (never silently falls back to CPU)." },
        "auto_rig": { "type": "boolean", "default": false },
        "auto_rig_preset": { "type": "string", "enum": ["biped", "hero_biped"], "default": "biped" },
        "auto_smooth_deg": { "type": "number", "minimum": 0.0, "maximum": 180.0, "default": 60.0 },
        "nodes": { "type": "array", "minItems": 1, "items": sdf_node_schema() },
        "padding": { "type": "number", "minimum": 0.0, "default": 0.08 },
        "project_to_surface": { "type": "boolean", "default": true },
        "ground_z": { "type": "boolean", "default": false },
        "smooth_iterations": { "type": "integer", "minimum": 0, "maximum": 8, "description": "Smoothing passes for sdf_sculpt, extract_garment_shell, or quad_retopo." }
    });
    let garment_hair_retopo_compose = json!({
        "roles": { "type": "array", "items": { "type": "string" }, "minItems": 1 },
        "faces": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "minItems": 1 },
        "ease": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.015 },
        "thickness": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.008 },
        "hem_flare": { "type": "number", "minimum": 0.0, "default": 0.0 },
        "auto_transfer_weights": { "type": "boolean", "default": true },
        "replace": { "type": "boolean", "description": "Replace active mesh (default false for add_hair, true for extract_garment_shell)." },
        "hair_style": {
            "type": "string",
            "enum": ["short_crop", "swept_back", "ponytail", "braid", "mohawk", "beard", "eyebrows", "fur_collar", "shoulder_pelt"],
            "default": "swept_back"
        },
        "geometry_mode": { "type": "string", "enum": ["alpha_cards", "stylized_clumps"], "default": "alpha_cards" },
        "snap_to_active": { "type": "boolean", "default": true },
        "head_center": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
        "head_radius": { "type": "number", "exclusiveMinimum": 0.0 },
        "strand_count": { "type": "integer", "minimum": 1, "maximum": 128 },
        "strand_length": { "type": "number", "exclusiveMinimum": 0.0 },
        "strand_width": { "type": "number", "exclusiveMinimum": 0.0 },
        "curl": { "type": "number", "minimum": 0.0, "maximum": 2.0 },
        "gravity": { "type": "number", "minimum": 0.0, "maximum": 2.0, "description": "Hair droop gravity strength for add_hair." },
        "seed": { "type": "integer", "minimum": 0 },
        "base_color": { "type": "array", "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 }, "minItems": 3, "maxItems": 3 },
        "tip_color": { "type": "array", "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 }, "minItems": 3, "maxItems": 3 },
        "texture_resolution": { "type": "integer", "minimum": 32, "maximum": 512 },
        "max_dihedral_deg": { "type": "number", "minimum": 1.0, "maximum": 85.0, "default": 38.0 },
        "planarity_flatten": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.65 },
        "preserve_symmetry_x": { "type": "boolean", "default": true },
        "auto_retransfer": { "type": "boolean", "default": true },
        "body_glb_path": { "type": "string" },
        "attachments": { "type": "array", "minItems": 1, "items": compose_attachment_schema() },
        "atlas_opaque_materials": { "type": "boolean", "default": true },
        "atlas_resolution": { "type": "integer", "minimum": 128, "maximum": 2048, "default": 512 },
        "asset_name": { "type": "string", "default": "composed_character" },
        "include_ragdoll": { "type": "boolean", "default": true },
        "include_sockets": { "type": "boolean", "default": true },
        "export_glb_path": { "type": "string" },
        "export_moldpack_path": { "type": "string" }
    });
    let wardrobe_clipping_props = json!({
        "occupied_slots": {
            "type": "array",
            "items": { "type": "string" },
            "description": "Occupied equipment slots for action='mask_body_regions' (e.g. 'chest', 'shins', 'forearms', 'feet', 'head')."
        },
        "min_clearance": { "type": "number", "minimum": 0.0, "default": 0.008 },
        "max_shrinkwrap_distance": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.25 },
        "shrinkwrap_strength": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.65 },
        "skinning": { "type": "string", "enum": ["lbs", "dqs"], "default": "lbs" },
        "penetration_tolerance": { "type": "number", "minimum": 0.0, "default": 0.001 },
        "max_search_distance": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.15 },
        "clip_names": { "type": "array", "items": { "type": "string" } },
        "max_iterations": { "type": "integer", "minimum": 1, "maximum": 16, "default": 6 },
        "safety_margin": { "type": "number", "minimum": 0.0, "default": 0.003 },
        "max_pushout_per_vertex": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.08 }
    });
    for part in [
        base_and_sdf,
        garment_hair_retopo_compose,
        wardrobe_clipping_props,
    ] {
        if let Value::Object(m) = part {
            props.extend(m);
        }
    }
    json!({
        "type": "object",
        "properties": Value::Object(props),
        "required": ["action"],
        "additionalProperties": false
    })
}

fn rig_and_skin_schema() -> Value {
    let mut props = Map::new();
    let rig_core = json!({
        "action": {
            "type": "string",
            "enum": [
                "auto_rig",
                "smooth_weights",
                "transfer_weights",
                "attach_rigid",
                "mirror_weights",
                "add_socket",
                "fit_ragdoll",
                "inspect_rig",
                "export_skinned_glb",
                "export_skinned_moldpack",
                "clear"
            ],
            "description": "Skeleton rigging, skin weight editing, sockets, ragdoll fitting, or skinned export action."
        },
        "preset": { "type": "string", "enum": ["biped", "hero_biped", "spine_chain", "hinge"] },
        "chain_bones": { "type": "integer", "minimum": MIN_CHAIN_BONES, "maximum": MAX_CHAIN_BONES },
        "bones": {
            "type": "array",
            "minItems": 1,
            "maxItems": character_skin::MAX_BONES,
            "items": custom_bone_schema(),
            "description": "Ordered custom world-space bone definitions for action=auto_rig."
        },
        "falloff": { "type": "number", "exclusiveMinimum": 0.0, "default": DEFAULT_FALLOFF },
        "binding": {
            "type": "string",
            "enum": ["euclidean", "voxel_heat"],
            "default": "euclidean",
            "description": "Weight binding method for action='auto_rig': 'euclidean' (default) or volumetric geodesic 'voxel_heat' (zero cross-limb bleed across air gaps)."
        },
        "voxel_resolution": {
            "type": "integer",
            "minimum": 12,
            "maximum": 128,
            "default": 48,
            "description": "Longest-axis voxel grid resolution for binding='voxel_heat' (12..=128, default 48)."
        },
        "diffusion_iterations": {
            "type": "integer",
            "minimum": 1,
            "maximum": 2000,
            "default": 64,
            "description": "Interior Gauss-Seidel heat-diffusion iterations for binding='voxel_heat' (1..=2000, default 64)."
        },
        "smooth_iterations": { "type": "integer", "minimum": 0, "maximum": MAX_SMOOTH_ITERATIONS, "default": DEFAULT_AUTO_SMOOTH_ITERATIONS },
        "smooth_factor": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": DEFAULT_AUTO_SMOOTH_FACTOR },
        "max_influences": { "type": "integer", "minimum": 1, "maximum": character_skin::MAX_INFLUENCES, "default": DEFAULT_MAX_INFLUENCES },
        "min_weight": { "type": "number", "minimum": 0.0, "exclusiveMaximum": 1.0, "default": DEFAULT_MIN_WEIGHT },
        "iterations": { "type": "integer", "minimum": 1, "maximum": MAX_SMOOTH_ITERATIONS, "default": DEFAULT_SMOOTH_ITERATIONS },
        "factor": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": DEFAULT_SMOOTH_FACTOR }
    });
    let transfer_socket_ragdoll_export = json!({
        "source_glb_path": { "type": "string" },
        "target_glb_path": { "type": "string" },
        "export_glb_path": { "type": "string" },
        "transfer_mode": { "type": "string", "enum": ["smooth_nearest_surface", "nearest_vertex"], "default": "smooth_nearest_surface" },
        "copy_clips": { "type": "boolean", "default": true },
        "bone_name": { "type": "string" },
        "bone_index": { "type": "integer", "minimum": 0 },
        "source_positive_x": { "type": "boolean", "default": true },
        "center_tolerance": { "type": "number", "minimum": 0.0, "default": 0.001 },
        "socket_name": { "type": "string" },
        "local_translation": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
        "world_position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
        "local_rotation_quat": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "default": [0.0, 0.0, 0.0, 1.0] },
        "density_kg_per_m3": { "type": "number", "exclusiveMinimum": 0.0, "default": 985.0 },
        "min_weight_threshold": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.2 },
        "radius_padding": { "type": "number", "minimum": 0.0, "default": 0.005 },
        "min_radius": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.02 },
        "path": { "type": "string", "description": "Output file path for export_skinned_glb or export_skinned_moldpack." },
        "asset_name": { "type": "string", "default": "character" },
        "include_ragdoll": { "type": "boolean", "default": true },
        "include_sockets": { "type": "boolean", "default": true },
        "indexed": { "type": "boolean", "default": true }
    });
    for part in [rig_core, transfer_socket_ragdoll_export] {
        if let Value::Object(m) = part {
            props.extend(m);
        }
    }
    json!({
        "type": "object",
        "properties": Value::Object(props),
        "required": ["action"],
        "additionalProperties": false
    })
}

fn animate_character_schema() -> Value {
    let mut props = Map::new();
    let part_a = json!({
        "action": {
            "type": "string",
            "enum": [
                "test_pose",
                "add_clip",
                "add_procedural_clip",
                "blend_clips",
                "extract_root_motion",
                "solve_two_bone_ik",
                "solve_fabrik_ik",
                "retarget_clip",
                "bake_spring_chain",
                "lock_feet_ik",
                "add_clip_events",
                "bake_cloth_sim"
            ],
            "description": "Skeletal posing, clip authoring/blending/retargeting, root-motion extraction, 2-bone/FABRIK IK, foot-IK ground locking, clip event tracks, or spring/cloth baking action."
        },
        "bones": {
            "type": "object",
            "additionalProperties": pose_bone_delta_schema(),
            "description": "Map of bone name -> { translation?, rotation_deg? } pose deltas for action=test_pose."
        },
        "morph_weights": { "type": "object", "additionalProperties": { "type": "number" } },
        "name": { "type": "string", "description": "Clip name for action=add_clip." },
        "keys": { "type": "array", "minItems": 1, "maxItems": character_skin::MAX_KEYS, "items": clip_key_schema() },
        "anim_preset": {
            "type": "string",
            "enum": [
                "idle_breathe", "walk_cycle", "wind_sway", "hinge_swing", "attack_swing",
                "run_cycle", "jump_land", "crouch_idle", "dodge_roll", "sword_slash",
                "bow_draw", "hit_react", "death_collapse", "combat_idle", "predator_crouch"
            ]
        },
        "duration": { "type": "number", "exclusiveMinimum": 0.0, "default": DEFAULT_PROCEDURAL_DURATION },
        "amplitude": { "type": "number", "exclusiveMinimum": 0.0, "maximum": MAX_PROCEDURAL_AMPLITUDE, "default": DEFAULT_PROCEDURAL_AMPLITUDE },
        "clip_name": { "type": "string", "description": "Clip name for test_pose, extract_root_motion, bake_spring_chain, retarget_clip, blend_clips output, or add_procedural_clip." },
        "time": { "type": "number", "description": "Sample timestamp in seconds for test_pose." },
        "clip_a": { "type": "string" },
        "clip_b": { "type": "string" },
        "alpha": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
        "sample_count": { "type": "integer", "minimum": 2, "maximum": character_skin::MAX_KEYS, "default": 9 },
        "root_bone_index": { "type": "integer", "minimum": 0, "default": 0 },
        "replace_clip": { "type": "boolean", "default": true }
    });
    let part_b = json!({
        "root": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
        "mid": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
        "end": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
        "target": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
        "pole_dir": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
        "positions": {
            "type": "array",
            "minItems": 2,
            "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
            "description": "Ordered joint world positions [root, ..., end_effector] for action='solve_fabrik_ik'."
        },
        "joint_limits": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "swing_x_rad": { "type": "number", "minimum": 0.0 },
                    "swing_y_rad": { "type": "number", "minimum": 0.0 },
                    "twist_min_rad": { "type": "number" },
                    "twist_max_rad": { "type": "number" },
                    "damping": { "type": "number", "minimum": 0.0, "default": 0.0 }
                },
                "required": ["swing_x_rad", "swing_y_rad", "twist_min_rad", "twist_max_rad"],
                "additionalProperties": false
            },
            "description": "Optional per-joint swing/twist limits for action='solve_fabrik_ik'."
        },
        "max_iters": { "type": "integer", "minimum": 1, "maximum": 256, "default": 32 },
        "tolerance": { "type": "number", "minimum": 0.0, "default": 0.001 },
        "source_glb_path": { "type": "string", "description": "Optional source rigged GLB path for action='retarget_clip'." },
        "retarget_all": { "type": "boolean", "default": false, "description": "When true, retarget every animation clip in 'source_glb_path' in one call for action='retarget_clip'." },
        "scale_root_translation": { "type": "boolean", "default": true, "description": "Scale root-bone translation deltas proportionally to target/source root height for action='retarget_clip' (default true)." },
        "preserve_morph_weights": { "type": "boolean", "default": true, "description": "Copy morph target weight tracks whose names exist in the active rig for action='retarget_clip' (default true)." },
        "bone_map": {
            "type": "object",
            "additionalProperties": { "type": "string" },
            "description": "Optional source_bone -> destination_bone map for action='retarget_clip' (empty matches identical names)."
        },
        "bone_names": { "type": "array", "minItems": 1, "items": { "type": "string" } },
        "spring_name": { "type": "string", "default": "spring_chain" },
        "output_clip_name": { "type": "string" },
        "stiffness": { "type": "number", "exclusiveMinimum": 0.0, "default": 18.0 },
        "damping": { "type": "number", "minimum": 0.0, "maximum": 1.0, "default": 0.18 },
        "gravity": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, -9.81] },
        "wind": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "default": [0.0, 0.0, 0.0] },
        "max_angle_rad": { "type": "number", "minimum": 0.0, "maximum": std::f64::consts::PI, "default": 0.65 },
        "warmup_cycles": { "type": "integer", "minimum": 1, "maximum": 8, "default": 2 }
    });
    let part_c = json!({
        "left_chain": {
            "type": "array",
            "items": { "type": "string" },
            "minItems": 3,
            "maxItems": 3,
            "description": "Ordered [hip, knee, foot] left leg bone chain for action='lock_feet_ik'."
        },
        "right_chain": {
            "type": "array",
            "items": { "type": "string" },
            "minItems": 3,
            "maxItems": 3,
            "description": "Ordered [hip, knee, foot] right leg bone chain for action='lock_feet_ik'."
        },
        "stance_height_threshold": { "type": "number", "minimum": 0.0, "default": 0.06 },
        "ground_z": { "type": "number", "default": 0.0 },
        "emit_footstep_events": { "type": "boolean", "default": true },
        "events": {
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "time": { "type": "number", "minimum": 0.0 },
                    "kind": { "type": "string" },
                    "name": { "type": "string" },
                    "bone": { "type": "string" },
                    "weight": { "type": "number", "default": 1.0 }
                },
                "required": ["time", "kind", "name"],
                "additionalProperties": false
            },
            "description": "Clip events to add for action='add_clip_events'."
        },
        "replace_events": { "type": "boolean", "default": false },
        "substeps": { "type": "integer", "minimum": 1, "maximum": 64, "default": 8 },
        "particle_radius": { "type": "number", "minimum": 0.0, "default": 0.015 },
        "auto_body_capsules": { "type": "boolean", "default": true }
    });
    for part in [part_a, part_b, part_c] {
        if let Value::Object(m) = part {
            props.extend(m);
        }
    }
    json!({
        "type": "object",
        "properties": Value::Object(props),
        "required": ["action"],
        "additionalProperties": false
    })
}

fn morph_character_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "action": {
                "type": "string",
                "enum": ["add_morph_target", "mirror_morph", "test_morph"],
                "description": "Morph target authoring, X-symmetry mirroring, or deformation evaluation action."
            },
            "morph_name": { "type": "string", "description": "Target morph name for add_morph_target or mirror_morph." },
            "morph_preset": {
                "type": "string",
                "enum": [
                    "inflate", "squash_stretch", "taper_top", "bend_x", "twist_z",
                    "bulge_center", "damage_dent", "blink_l", "blink_r", "smile",
                    "snarl", "shock", "mouth_open", "cheek_puff"
                ]
            },
            "strength": { "type": "number", "default": DEFAULT_MORPH_STRENGTH },
            "morph_deltas": { "type": "array", "minItems": 1, "items": morph_delta_schema() },
            "source_morph_name": { "type": "string", "description": "Existing morph target to mirror across X=0." },
            "center_tolerance": { "type": "number", "minimum": 0.0, "default": 0.001 },
            "morph_weights": { "type": "object", "additionalProperties": { "type": "number" }, "description": "Map of morph target name -> weight for action=test_morph." }
        },
        "required": ["action"],
        "additionalProperties": false
    })
}

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "character_sculpt",
            "Sculpt and assemble organic characters: parametric humanoid/quadruped base meshes (build_character_base), smooth-blended SDF meshes (sdf_sculpt), quad-dominant retopology with weight retransfer (quad_retopo), double-walled garment shells (extract_garment_shell), surface-snapped hair/beard/fur (add_hair), and unified multi-part skinned character composition + PBR atlasing (compose_character).",
            character_sculpt_schema(),
            false,
        ),
        tool_def(
            "rig_and_skin",
            "Rig and skin meshes: preset or custom-bone auto_rig, smooth_weights, transfer_weights, rigid armor/prop attach_rigid, X-symmetry mirror_weights, attachment add_socket, per-bone fit_ragdoll, inspect_rig, verified skinned glTF 2.0 (export_skinned_glb) or extended MOLDPAK1 (export_skinned_moldpack) export, and clear.",
            rig_and_skin_schema(),
            false,
        ),
        tool_def(
            "animate_character",
            "Animate and pose rigged characters: evaluate pose/clip deformation diagnostics (test_pose), author custom STEP (add_clip) or procedural (add_procedural_clip) clips, SLERP-blend clips (blend_clips), retarget clips across skeletons (retarget_clip), extract root motion (extract_root_motion), solve analytic 2-bone IK (solve_two_bone_ik) or multi-bone joint-limited FABRIK IK (solve_fabrik_ik), and bake secondary spring-bone chain physics (bake_spring_chain).",
            animate_character_schema(),
            false,
        ),
        tool_def(
            "morph_character",
            "Author and test facial or body blendshapes: procedural (including 7 facial presets) or sparse add_morph_target, X-symmetry mirror_morph, and morph deformation verification (test_morph).",
            morph_character_schema(),
            false,
        ),
    ]
}

fn commit_updated_skin(session: &mut Session, mut skin: character_skin::Definition) -> Result<u64> {
    session.commit_game_assets_update(|assets, next_rev| {
        skin.binding.source_revision = next_rev;
        assets.character_skin = Some(skin);
        Ok(())
    })
}

fn mat_transpose_mul_vec3(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[1][0] * v[1] + m[2][0] * v[2],
        m[0][1] * v[0] + m[1][1] * v[1] + m[2][1] * v[2],
        m[0][2] * v[0] + m[1][2] * v[1] + m[2][2] * v[2],
    ]
}

fn active_skin(session: &Session) -> Result<&character_skin::Definition> {
    session.character_skin.as_ref().ok_or_else(|| {
        "no active character rig in session; run rig_and_skin(action='auto_rig') first".into()
    })
}

fn parse_preset(name: &str) -> Result<character_skin::RigPreset> {
    match name {
        "biped" => Ok(character_skin::RigPreset::Biped),
        "hero_biped" => Ok(character_skin::RigPreset::HeroBiped),
        "spine_chain" => Ok(character_skin::RigPreset::SpineChain),
        "hinge" => Ok(character_skin::RigPreset::Hinge),
        other => Err(format!(
            "invalid rig_and_skin preset {other:?}; expected \"biped\", \"hero_biped\", \"spine_chain\", or \"hinge\""
        )
        .into()),
    }
}

fn session_has_alpha_mask_material(session: &Session) -> bool {
    session
        .materials
        .values()
        .any(|m| m.alpha_mode == Some(export::AlphaMode::Mask))
}

pub(in crate::mcp) fn with_validated_session_mesh<T>(
    session: &Session,
    f: impl FnOnce() -> Result<T>,
) -> Result<T> {
    mesh_model::spatial::with_intersection_audit_reuse(|| {
        if !session_has_alpha_mask_material(session) {
            mesh_model::spatial::remember_validated_mesh(session.document.mesh());
        }
        f()
    })
}

fn parse_anim_preset(name: &str) -> Result<character_skin::AnimationPreset> {
    match name {
        "idle_breathe" => Ok(character_skin::AnimationPreset::IdleBreathe),
        "walk_cycle" => Ok(character_skin::AnimationPreset::WalkCycle),
        "wind_sway" => Ok(character_skin::AnimationPreset::WindSway),
        "hinge_swing" => Ok(character_skin::AnimationPreset::HingeSwing),
        "attack_swing" => Ok(character_skin::AnimationPreset::AttackSwing),
        "run_cycle" => Ok(character_skin::AnimationPreset::RunCycle),
        "jump_land" => Ok(character_skin::AnimationPreset::JumpLand),
        "crouch_idle" => Ok(character_skin::AnimationPreset::CrouchIdle),
        "dodge_roll" => Ok(character_skin::AnimationPreset::DodgeRoll),
        "sword_slash" => Ok(character_skin::AnimationPreset::SwordSlash),
        "bow_draw" => Ok(character_skin::AnimationPreset::BowDraw),
        "hit_react" => Ok(character_skin::AnimationPreset::HitReact),
        "death_collapse" => Ok(character_skin::AnimationPreset::DeathCollapse),
        "combat_idle" => Ok(character_skin::AnimationPreset::CombatIdle),
        "predator_crouch" => Ok(character_skin::AnimationPreset::PredatorCrouch),
        other => Err(format!(
            "invalid rig_and_skin anim_preset {other:?}; expected \"idle_breathe\", \"walk_cycle\", \"wind_sway\", \"hinge_swing\", \"attack_swing\", \"run_cycle\", \"jump_land\", \"crouch_idle\", \"dodge_roll\", \"sword_slash\", \"bow_draw\", \"hit_react\", \"death_collapse\", \"combat_idle\", or \"predator_crouch\""
        )
        .into()),
    }
}

fn parse_morph_preset(name: &str) -> Result<character_skin::MorphPreset> {
    match name {
        "inflate" => Ok(character_skin::MorphPreset::Inflate),
        "squash_stretch" => Ok(character_skin::MorphPreset::SquashStretch),
        "taper_top" => Ok(character_skin::MorphPreset::TaperTop),
        "bend_x" => Ok(character_skin::MorphPreset::BendX),
        "twist_z" => Ok(character_skin::MorphPreset::TwistZ),
        "bulge_center" => Ok(character_skin::MorphPreset::BulgeCenter),
        "damage_dent" => Ok(character_skin::MorphPreset::DamageDent),
        "blink_l" => Ok(character_skin::MorphPreset::BlinkL),
        "blink_r" => Ok(character_skin::MorphPreset::BlinkR),
        "smile" => Ok(character_skin::MorphPreset::Smile),
        "snarl" => Ok(character_skin::MorphPreset::Snarl),
        "shock" => Ok(character_skin::MorphPreset::Shock),
        "mouth_open" => Ok(character_skin::MorphPreset::MouthOpen),
        "cheek_puff" => Ok(character_skin::MorphPreset::CheekPuff),
        other => Err(format!(
            "invalid rig_and_skin morph_preset {other:?}; expected \"inflate\", \"squash_stretch\", \"taper_top\", \"bend_x\", \"twist_z\", \"bulge_center\", \"damage_dent\", \"blink_l\", \"blink_r\", \"smile\", \"snarl\", \"shock\", \"mouth_open\", or \"cheek_puff\""
        )
        .into()),
    }
}

fn parse_morph_weights(
    def: &character_skin::Definition,
    raw: Option<&Value>,
    context: &str,
) -> Result<BTreeMap<String, f32>> {
    let Some(val) = raw.filter(|v| !v.is_null()) else {
        return Ok(BTreeMap::new());
    };
    let obj = val.as_object().ok_or_else(|| {
        format!("{context} 'morph_weights' must be an object mapping morph target names to numbers")
    })?;
    let mut weights = BTreeMap::new();
    for (target_name, entry) in obj {
        if !def.morph_targets.iter().any(|m| m.name == *target_name) {
            let known: Vec<&str> = def.morph_targets.iter().map(|m| m.name.as_str()).collect();
            return Err(format!(
                "{context} morph_weights references unknown morph target {target_name:?} (known targets: {known:?})"
            )
            .into());
        }
        let w_f64 = entry.as_f64().ok_or_else(|| {
            format!("{context} morph_weights[{target_name:?}] must be a finite number")
        })?;
        if !w_f64.is_finite() {
            return Err(format!(
                "{context} morph_weights[{target_name:?}] must be finite (got {w_f64})"
            )
            .into());
        }
        let w = w_f64 as f32;
        if !w.is_finite() || w.abs() > MAX_MORPH_WEIGHT_ABS {
            return Err(format!(
                "{context} morph_weights[{target_name:?}] magnitude must be finite and <= {MAX_MORPH_WEIGHT_ABS} (got {w_f64})"
            )
            .into());
        }
        weights.insert(target_name.clone(), w);
    }
    Ok(weights)
}

fn parse_morph_deltas(raw: &Value, vertex_count: usize) -> Result<Vec<character_skin::MorphDelta>> {
    let entries = raw.as_array().ok_or(
        "rig_and_skin(action='add_morph_target') 'morph_deltas' must be a non-empty array of { vertex, offset } objects",
    )?;
    if entries.is_empty() {
        return Err(
            "rig_and_skin(action='add_morph_target') 'morph_deltas' must contain at least 1 delta"
                .into(),
        );
    }
    let mut deltas = Vec::with_capacity(entries.len());
    let mut seen_vertices = BTreeSet::new();
    for (idx, item) in entries.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("morph_deltas[{idx}] must be an object {{ vertex, offset }}"))?;
        for field in obj.keys() {
            if !matches!(field.as_str(), "vertex" | "offset") {
                return Err(format!("morph_deltas[{idx}] contains unknown field {field:?}").into());
            }
        }
        let vertex_u64 = obj
            .get("vertex")
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("morph_deltas[{idx}].vertex must be a non-negative integer"))?;
        let vertex = u32::try_from(vertex_u64)
            .map_err(|_| format!("morph_deltas[{idx}].vertex exceeds u32 range"))?;
        if (vertex as usize) >= vertex_count {
            return Err(format!(
                "morph_deltas[{idx}].vertex ({vertex}) is out of range for mesh vertex count {vertex_count}"
            )
            .into());
        }
        if !seen_vertices.insert(vertex) {
            return Err(format!(
                "morph_deltas[{idx}] duplicates vertex index {vertex}; each vertex may appear at most once"
            )
            .into());
        }
        let offset_f64 = optional_vec3_f64(obj, "offset")?
            .ok_or_else(|| format!("morph_deltas[{idx}] requires [dx, dy, dz] 'offset'"))?;
        let offset = to_f32_vec3(offset_f64, "morph delta offset")?;
        deltas.push(character_skin::MorphDelta { vertex, offset });
    }
    Ok(deltas)
}

fn parse_custom_bones(raw_bones: &Value) -> Result<Vec<character_skin::Bone>> {
    let entries = raw_bones.as_array().ok_or(
        "rig_and_skin(action='auto_rig') 'bones' must be a non-empty array of bone objects",
    )?;
    if entries.is_empty() {
        return Err("rig_and_skin(action='auto_rig') 'bones' must contain at least 1 bone".into());
    }
    if entries.len() > character_skin::MAX_BONES {
        return Err(format!(
            "rig_and_skin 'bones' count {} exceeds maximum {}",
            entries.len(),
            character_skin::MAX_BONES
        )
        .into());
    }

    let mut bones = Vec::with_capacity(entries.len());
    let mut world_frames: Vec<([f64; 3], [[f64; 3]; 3])> = Vec::with_capacity(entries.len());
    let mut name_to_idx: BTreeMap<String, usize> = BTreeMap::new();

    for (idx, item) in entries.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("bones[{idx}] must be an object"))?;
        for key in obj.keys() {
            if !matches!(
                key.as_str(),
                "name" | "parent" | "position" | "rotation_deg"
            ) {
                return Err(format!("bones[{idx}] contains unknown field {key:?}").into());
            }
        }
        let raw_name = require_str(obj, "name")?;
        let name = raw_name.trim();
        if name.is_empty() {
            return Err(format!("bones[{idx}].name must be non-empty").into());
        }
        if name_to_idx.contains_key(name) {
            return Err(format!("duplicate bone name {name:?} at bones[{idx}]").into());
        }

        let parent: Option<u32> = match obj.get("parent") {
            None | Some(Value::Null) => None,
            Some(Value::String(parent_name)) => {
                let &parent_idx = name_to_idx.get(parent_name.as_str()).ok_or_else(|| {
                    format!(
                        "bones[{idx}] ({name:?}) references unknown or later parent {parent_name:?}; parents must precede children"
                    )
                })?;
                Some(u32::try_from(parent_idx).map_err(|_| "parent bone index exceeds u32")?)
            }
            Some(v) => {
                let parent_u64 = v.as_u64().ok_or_else(|| {
                    format!(
                        "bones[{idx}].parent must be a bone name string, nonnegative integer index, or null"
                    )
                })?;
                if parent_u64 >= idx as u64 {
                    return Err(format!(
                        "bones[{idx}] ({name:?}) parent index {parent_u64} must be < {idx} (parents must precede children)"
                    )
                    .into());
                }
                Some(u32::try_from(parent_u64).map_err(|_| "parent bone index exceeds u32")?)
            }
        };

        let world_pos = optional_vec3_f64(obj, "position")?
            .ok_or_else(|| format!("bones[{idx}] ({name:?}) requires [x, y, z] 'position'"))?;
        let rotation_deg = optional_vec3_f64(obj, "rotation_deg")?.unwrap_or([0.0, 0.0, 0.0]);

        let (rest_local, computed_world_pos, computed_world_rot) = match parent {
            None => {
                let local_t = to_f32_vec3(world_pos, "bone position")?;
                let frame =
                    character_skin::frame_from_translation_euler_deg(local_t, rotation_deg)?;
                let w_pos = frame.translation.map(f64::from);
                let w_rot = frame.rotation.map(|row| row.map(f64::from));
                (frame, w_pos, w_rot)
            }
            Some(parent_idx) => {
                let (p_pos, p_rot) = world_frames[parent_idx as usize];
                let diff = [
                    world_pos[0] - p_pos[0],
                    world_pos[1] - p_pos[1],
                    world_pos[2] - p_pos[2],
                ];
                let local_t_f64 = mat_transpose_mul_vec3(&p_rot, diff);
                let local_t = to_f32_vec3(local_t_f64, "bone local translation")?;
                let frame =
                    character_skin::frame_from_translation_euler_deg(local_t, rotation_deg)?;
                let local_t_actual = frame.translation.map(f64::from);
                let local_r_actual = frame.rotation.map(|row| row.map(f64::from));
                let rotated_t = mat_mul_vec3(&p_rot, local_t_actual);
                let w_pos = [
                    p_pos[0] + rotated_t[0],
                    p_pos[1] + rotated_t[1],
                    p_pos[2] + rotated_t[2],
                ];
                let w_rot = mat_mul(p_rot, local_r_actual);
                (frame, w_pos, w_rot)
            }
        };

        name_to_idx.insert(name.to_owned(), idx);
        world_frames.push((computed_world_pos, computed_world_rot));
        bones.push(character_skin::Bone {
            name: name.to_owned(),
            parent,
            rest_local,
        });
    }

    Ok(bones)
}

type BoneDeltaMap = BTreeMap<String, ([f32; 3], [f64; 3])>;

fn parse_bone_deltas(raw: Option<&Value>, context: &str) -> Result<BoneDeltaMap> {
    let Some(val) = raw.filter(|v| !v.is_null()) else {
        return Ok(BTreeMap::new());
    };
    let obj = val.as_object().ok_or_else(|| {
        format!("{context} 'bones' must be an object mapping bone names to {{ translation?, rotation_deg? }}")
    })?;
    let mut deltas = BTreeMap::new();
    for (bone_name, entry) in obj {
        let entry_obj = entry.as_object().ok_or_else(|| {
            format!(
                "{context} bones[{bone_name:?}] must be an object {{ translation?, rotation_deg? }}"
            )
        })?;
        for key in entry_obj.keys() {
            if !matches!(key.as_str(), "translation" | "rotation_deg") {
                return Err(format!(
                    "{context} bones[{bone_name:?}] contains unknown field {key:?}"
                )
                .into());
            }
        }
        let translation = match optional_vec3_f64(entry_obj, "translation")? {
            Some(v) => to_f32_vec3(v, "bone translation delta")?,
            None => [0.0, 0.0, 0.0],
        };
        let rotation_deg = optional_vec3_f64(entry_obj, "rotation_deg")?.unwrap_or([0.0, 0.0, 0.0]);
        deltas.insert(bone_name.clone(), (translation, rotation_deg));
    }
    Ok(deltas)
}

fn call_auto_rig(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let mesh = session.document.mesh();
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Err(
            "rig_and_skin(action='auto_rig') requires a non-empty active mesh; build or import geometry first"
                .into(),
        );
    }

    let preset_arg = optional_str(args, "preset")?;
    let bones_arg = args.get("bones").filter(|v| !v.is_null());
    let bones = match (preset_arg, bones_arg) {
        (Some(_), Some(_)) => {
            return Err(
                "rig_and_skin(action='auto_rig') accepts either 'preset' or 'bones', not both"
                    .into(),
            );
        }
        (None, None) => {
            return Err(
                "rig_and_skin(action='auto_rig') requires either 'preset' or 'bones'".into(),
            );
        }
        (Some(preset_name), None) => {
            let preset = parse_preset(preset_name)?;
            let chain_bones = match optional_u32(args, "chain_bones")? {
                None => None,
                Some(n) if (MIN_CHAIN_BONES..=MAX_CHAIN_BONES).contains(&n) => Some(n as usize),
                Some(n) => {
                    return Err(format!(
                        "rig_and_skin 'chain_bones' must be in {MIN_CHAIN_BONES}..={MAX_CHAIN_BONES} (got {n})"
                    )
                    .into());
                }
            };
            character_skin::preset_bones(mesh, preset, chain_bones)?
        }
        (None, Some(raw_bones)) => {
            if args.get("chain_bones").is_some_and(|v| !v.is_null()) {
                return Err(
                    "rig_and_skin 'chain_bones' is only valid with 'preset', not custom 'bones'"
                        .into(),
                );
            }
            parse_custom_bones(raw_bones)?
        }
    };

    let mut options = character_skin::AutoSkinOptions::default();
    if let Some(falloff) = optional_f64(args, "falloff")? {
        if falloff <= 0.0 {
            return Err(format!("rig_and_skin 'falloff' must be > 0 (got {falloff})").into());
        }
        options.falloff = falloff;
    }
    if let Some(smooth_iterations) = optional_u32(args, "smooth_iterations")? {
        if smooth_iterations > MAX_SMOOTH_ITERATIONS {
            return Err(format!(
                "rig_and_skin 'smooth_iterations' must be in 0..={MAX_SMOOTH_ITERATIONS} (got {smooth_iterations})"
            )
            .into());
        }
        options.smooth_iterations = smooth_iterations;
    }
    if let Some(smooth_factor) = optional_f64(args, "smooth_factor")? {
        if !(0.0..=1.0).contains(&smooth_factor) {
            return Err(format!(
                "rig_and_skin 'smooth_factor' must be in 0.0..=1.0 (got {smooth_factor})"
            )
            .into());
        }
        options.smooth_factor = smooth_factor;
    }
    if let Some(max_influences) = optional_u32(args, "max_influences")? {
        if !(1..=character_skin::MAX_INFLUENCES as u32).contains(&max_influences) {
            return Err(format!(
                "rig_and_skin 'max_influences' must be in 1..={} (got {max_influences})",
                character_skin::MAX_INFLUENCES
            )
            .into());
        }
        options.max_influences = max_influences as usize;
    }
    if let Some(min_weight) = optional_f64(args, "min_weight")? {
        if !(0.0..1.0).contains(&min_weight) {
            return Err(format!(
                "rig_and_skin 'min_weight' must be in [0.0, 1.0) (got {min_weight})"
            )
            .into());
        }
        options.min_weight = min_weight;
    }

    let binding_mode = optional_str(args, "binding")?.unwrap_or("euclidean");
    let rev = session.document.revision() + 1;
    let (def, bone_summaries, average_influences_per_vertex) = match binding_mode {
        "euclidean" => {
            let report = character_skin::auto_bind(mesh, rev, bones, &options)?;
            (
                report.definition,
                report.bone_summaries,
                report.average_influences_per_vertex,
            )
        }
        "voxel_heat" => {
            let resolution = optional_u32(args, "voxel_resolution")?.unwrap_or(48);
            if !(12..=128).contains(&resolution) {
                return Err(format!(
                    "rig_and_skin 'voxel_resolution' must be in 12..=128 (got {resolution})"
                )
                .into());
            }
            let diffusion_iterations = optional_u32(args, "diffusion_iterations")?.unwrap_or(64);
            if !(1..=2000).contains(&diffusion_iterations) {
                return Err(format!(
                    "rig_and_skin 'diffusion_iterations' must be in 1..=2000 (got {diffusion_iterations})"
                )
                .into());
            }
            let vh_opts = character_skin::VoxelHeatBindOptions {
                resolution,
                diffusion_iterations,
                max_influences: options.max_influences,
            };
            let skeleton = character_skin::Definition {
                version: 1,
                binding: character_skin::Binding {
                    source_revision: rev,
                    vertex_count: mesh.vertices.len(),
                    topology_fingerprint: String::new(),
                    rest_fingerprint: String::new(),
                },
                bones,
                weights: Vec::new(),
                morph_targets: Vec::new(),
                clips: Vec::new(),
            };
            let def = character_skin::auto_bind_voxel_heat(mesh, &skeleton, &vh_opts)?;
            let mut world_frames: Vec<Frame> = Vec::with_capacity(def.bones.len());
            for bone in &def.bones {
                let wf = match bone.parent {
                    Some(p) => world_frames[p as usize].compose(&bone.rest_local),
                    None => bone.rest_local.clone(),
                };
                world_frames.push(wf);
            }
            let mut influenced_counts = vec![0usize; def.bones.len()];
            let mut max_weights = vec![0.0_f32; def.bones.len()];
            let mut total_influences = 0usize;
            for vw in &def.weights {
                total_influences += vw.len();
                for inf in vw {
                    let b = inf.bone as usize;
                    if inf.weight > 0.01 {
                        influenced_counts[b] += 1;
                    }
                    if inf.weight > max_weights[b] {
                        max_weights[b] = inf.weight;
                    }
                }
            }
            let summaries: Vec<character_skin::BoneSummary> = def
                .bones
                .iter()
                .enumerate()
                .map(|(i, bone)| character_skin::BoneSummary {
                    index: i as u32,
                    name: bone.name.clone(),
                    parent: bone.parent,
                    world_position: world_frames[i].translation,
                    influenced_vertices: influenced_counts[i],
                    max_weight: max_weights[i],
                })
                .collect();
            let avg_inf = if def.weights.is_empty() {
                0.0
            } else {
                (total_influences as f64 / def.weights.len() as f64) as f32
            };
            (def, summaries, avg_inf)
        }
        other => {
            return Err(format!(
                "invalid rig_and_skin 'binding' {other:?}; expected \"euclidean\" or \"voxel_heat\""
            )
            .into());
        }
    };
    let bone_count = def.bones.len();
    let vertex_count = def.binding.vertex_count;
    let had_prev_skin = session.character_skin.is_some();
    let committed_rev = session.commit_game_assets_update(|assets, next_rev| {
        reconcile_sockets_for_skin(&mut assets.character_sockets, &def.bones, !had_prev_skin)?;
        let mut stored = def;
        stored.binding.source_revision = next_rev;
        assets.character_ragdoll = None;
        assets.character_skin = Some(stored);
        Ok(())
    })?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "auto_rig",
        "binding": binding_mode,
        "revision": committed_rev,
        "bone_count": bone_count,
        "vertex_count": vertex_count,
        "average_influences_per_vertex": average_influences_per_vertex,
        "bones": bone_summaries,
    })))
}

fn call_smooth_weights(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    character_skin::validate(mesh, rev, def)?;

    let iterations = optional_u32(args, "iterations")?.unwrap_or(DEFAULT_SMOOTH_ITERATIONS);
    if !(1..=MAX_SMOOTH_ITERATIONS).contains(&iterations) {
        return Err(format!(
            "rig_and_skin(action='smooth_weights') 'iterations' must be in 1..={MAX_SMOOTH_ITERATIONS} (got {iterations})"
        )
        .into());
    }
    let factor_f64 = optional_f64(args, "factor")?.unwrap_or(DEFAULT_SMOOTH_FACTOR);
    if !(0.0..=1.0).contains(&factor_f64) {
        return Err(format!(
            "rig_and_skin(action='smooth_weights') 'factor' must be in 0.0..=1.0 (got {factor_f64})"
        )
        .into());
    }
    let factor = factor_f64 as f32;
    let v_count =
        u32::try_from(def.weights.len()).map_err(|_| "skin vertex count exceeds u32 range")?;

    let updated = smooth_weights(
        mesh,
        rev,
        def,
        &WeightSmooth {
            vertices: (0..v_count).collect(),
            factor,
            iterations,
            locked_bones: Vec::new(),
            normalization: WeightNormalization::NormalizeUnlocked,
        },
    )?;

    let bone_count = updated.bones.len();
    let vertex_count = updated.binding.vertex_count;
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "smooth_weights",
        "bone_count": bone_count,
        "vertex_count": vertex_count,
        "iterations": iterations,
        "factor": factor,
    })))
}

fn call_add_clip(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    let ctx = character_skin::DeformContext::new(mesh, rev, def)?;

    let clip_name = require_str(args, "name")?.trim().to_owned();
    if clip_name.is_empty() {
        return Err("rig_and_skin(action='add_clip') 'name' must be non-empty".into());
    }
    let raw_keys = args
        .get("keys")
        .and_then(Value::as_array)
        .ok_or("rig_and_skin(action='add_clip') requires a non-empty 'keys' array")?;
    if raw_keys.is_empty() {
        return Err(
            "rig_and_skin(action='add_clip') 'keys' must contain at least 1 keyframe".into(),
        );
    }
    if raw_keys.len() > character_skin::MAX_KEYS {
        return Err(format!(
            "rig_and_skin(action='add_clip') key count {} exceeds maximum {}",
            raw_keys.len(),
            character_skin::MAX_KEYS
        )
        .into());
    }

    let mut pose_keys = Vec::with_capacity(raw_keys.len());
    let mut prev_time: Option<f32> = None;

    for (idx, item) in raw_keys.iter().enumerate() {
        let key_obj = item
            .as_object()
            .ok_or_else(|| format!("add_clip keys[{idx}] must be an object"))?;
        for field in key_obj.keys() {
            if !matches!(field.as_str(), "time" | "bones" | "morph_weights") {
                return Err(
                    format!("add_clip keys[{idx}] contains unknown field {field:?}").into(),
                );
            }
        }
        let time_f64 = require_f64(key_obj, "time")?;
        if time_f64 < 0.0 {
            return Err(
                format!("add_clip keys[{idx}].time must be non-negative (got {time_f64})").into(),
            );
        }
        let time = time_f64 as f32;
        if !time.is_finite() || time < 0.0 {
            return Err(format!("add_clip keys[{idx}].time exceeds finite f32 range").into());
        }
        if let Some(prev) = prev_time
            && time <= prev
        {
            return Err(format!(
                "add_clip {clip_name:?} keys[{idx}].time ({time}) must strictly increase after {prev}"
            )
            .into());
        }
        prev_time = Some(time);

        let key_ctx = format!("add_clip keys[{idx}]");
        let deltas = parse_bone_deltas(key_obj.get("bones"), &key_ctx)?;
        let morph_weights = parse_morph_weights(def, key_obj.get("morph_weights"), &key_ctx)?;
        let pose = character_skin::pose_from_bone_deltas(def, &deltas, morph_weights)?;
        pose_keys.push(character_skin::PoseKey { time, pose });
    }

    let pose_refs: Vec<&character_skin::Pose> = pose_keys.iter().map(|k| &k.pose).collect();
    let reports = ctx.validate_poses_parallel(def, &pose_refs)?;
    let mut key_reports = Vec::with_capacity(pose_keys.len());
    for (idx, (key, report)) in pose_keys.iter().zip(&reports).enumerate() {
        let time = key.time;
        if !report.geometry_valid {
            return Err(format!(
                "clip {clip_name:?} key[{idx}] at time {time} failed geometry validation: collapsed_triangles={}, reversed_triangles={}, undefined_orientation_triangles={}, intersections={}, intersection_check_error={:?}",
                report.collapsed_triangles.len(),
                report.reversed_triangles.len(),
                report.undefined_orientation_triangles.len(),
                report.intersections.len(),
                report.intersection_check_error,
            )
            .into());
        }

        key_reports.push(json!({
            "time": time,
            "geometry_valid": report.geometry_valid,
            "triangle_count": report.triangle_count,
            "collapsed_triangles": report.collapsed_triangles.len(),
            "reversed_triangles": report.reversed_triangles.len(),
            "max_edge_stretch": report.max_edge_stretch,
            "rest_signed_volume": report.rest_signed_volume,
            "posed_signed_volume": report.posed_signed_volume,
            "intersections": report.intersections.len(),
        }));
    }

    let key_count = pose_keys.len();
    let clip = character_skin::Clip {
        name: clip_name.clone(),
        keys: pose_keys,
        events: Vec::new(),
    };

    let mut updated = def.clone();
    if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == clip_name) {
        *existing = clip;
    } else {
        updated.clips.push(clip);
    }
    ctx.validate_definition(&updated)?;
    let clip_count = updated.clips.len();
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "add_clip",
        "clip_name": clip_name,
        "key_count": key_count,
        "clip_count": clip_count,
        "key_reports": key_reports,
    })))
}

fn call_add_procedural_clip(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    let ctx = character_skin::DeformContext::new(mesh, rev, def)?;

    let anim_preset_str = require_str(args, "anim_preset")?;
    let preset = parse_anim_preset(anim_preset_str)?;
    let requested_name = match optional_str(args, "clip_name")? {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(
                    "rig_and_skin(action='add_procedural_clip') 'clip_name' must be non-empty"
                        .into(),
                );
            }
            Some(trimmed.to_owned())
        }
        None => None,
    };

    let duration_f64 = optional_f64(args, "duration")?.unwrap_or(DEFAULT_PROCEDURAL_DURATION);
    if !duration_f64.is_finite() || duration_f64 <= 0.0 {
        return Err(format!(
            "rig_and_skin(action='add_procedural_clip') 'duration' must be > 0 (got {duration_f64})"
        )
        .into());
    }
    let duration = duration_f64 as f32;
    if !duration.is_finite() || duration <= 0.0 {
        return Err(
            "rig_and_skin(action='add_procedural_clip') 'duration' exceeds finite positive f32 range"
                .into(),
        );
    }

    let amplitude_f64 = optional_f64(args, "amplitude")?.unwrap_or(DEFAULT_PROCEDURAL_AMPLITUDE);
    if !amplitude_f64.is_finite()
        || amplitude_f64 <= 0.0
        || amplitude_f64 > MAX_PROCEDURAL_AMPLITUDE
    {
        return Err(format!(
            "rig_and_skin(action='add_procedural_clip') 'amplitude' must be in (0, {MAX_PROCEDURAL_AMPLITUDE}] (got {amplitude_f64})"
        )
        .into());
    }
    let amplitude = amplitude_f64 as f32;
    if !amplitude.is_finite() || amplitude <= 0.0 {
        return Err(
            "rig_and_skin(action='add_procedural_clip') 'amplitude' exceeds finite positive f32 range"
                .into(),
        );
    }

    let clip = character_skin::procedural_clip(
        def,
        preset,
        duration,
        amplitude,
        requested_name.as_deref(),
    )?;
    let pose_refs: Vec<&character_skin::Pose> = clip.keys.iter().map(|k| &k.pose).collect();
    let reports = ctx.validate_poses_parallel(def, &pose_refs)?;
    for (idx, (key, report)) in clip.keys.iter().zip(&reports).enumerate() {
        if !report.geometry_valid {
            return Err(format!(
                "procedural clip {:?} key[{idx}] at time {} failed geometry validation: collapsed_triangles={}, reversed_triangles={}, undefined_orientation_triangles={}, intersections={}, intersection_check_error={:?}",
                clip.name,
                key.time,
                report.collapsed_triangles.len(),
                report.reversed_triangles.len(),
                report.undefined_orientation_triangles.len(),
                report.intersections.len(),
                report.intersection_check_error,
            )
            .into());
        }
    }

    let resolved_name = clip.name.clone();
    let keyframe_count = clip.keys.len();
    let actual_duration = clip.keys.last().map_or(duration, |k| k.time);

    let mut updated = def.clone();
    if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == resolved_name) {
        *existing = clip;
    } else {
        updated.clips.push(clip);
    }
    ctx.validate_definition(&updated)?;
    let clip_count = updated.clips.len();
    let clips: Vec<String> = updated.clips.iter().map(|c| c.name.clone()).collect();
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "add_procedural_clip",
        "clip_name": resolved_name,
        "anim_preset": anim_preset_str,
        "keyframe_count": keyframe_count,
        "duration": actual_duration,
        "clip_count": clip_count,
        "clips": clips,
        "all_keys_valid": true,
    })))
}

fn call_add_morph_target(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    let ctx = character_skin::DeformContext::new(mesh, rev, def)?;

    let morph_name = require_str(args, "morph_name")?.trim().to_owned();
    if morph_name.is_empty() {
        return Err(
            "rig_and_skin(action='add_morph_target') 'morph_name' must be non-empty".into(),
        );
    }

    let preset_arg = optional_str(args, "morph_preset")?;
    let deltas_arg = args.get("morph_deltas").filter(|v| !v.is_null());
    let target = match (preset_arg, deltas_arg) {
        (Some(_), Some(_)) => {
            return Err(
                "rig_and_skin(action='add_morph_target') accepts either 'morph_preset' or 'morph_deltas', not both"
                    .into(),
            );
        }
        (None, None) => {
            return Err(
                "rig_and_skin(action='add_morph_target') requires either 'morph_preset' or 'morph_deltas'"
                    .into(),
            );
        }
        (Some(preset_name), None) => {
            let preset = parse_morph_preset(preset_name)?;
            let strength_f64 = optional_f64(args, "strength")?.unwrap_or(DEFAULT_MORPH_STRENGTH);
            if !strength_f64.is_finite() {
                return Err(format!(
                    "rig_and_skin(action='add_morph_target') 'strength' must be finite (got {strength_f64})"
                )
                .into());
            }
            let strength = strength_f64 as f32;
            if !strength.is_finite() {
                return Err(
                    "rig_and_skin(action='add_morph_target') 'strength' exceeds finite f32 range"
                        .into(),
                );
            }
            character_skin::procedural_morph_target_for_skin(
                mesh,
                session.character_skin.as_ref(),
                preset,
                morph_name.clone(),
                strength,
            )?
        }
        (None, Some(raw_deltas)) => {
            if args.get("strength").is_some_and(|v| !v.is_null()) {
                return Err(
                    "rig_and_skin(action='add_morph_target') 'strength' is only valid with 'morph_preset', not 'morph_deltas'"
                        .into(),
                );
            }
            let deltas = parse_morph_deltas(raw_deltas, def.binding.vertex_count)?;
            character_skin::MorphTarget {
                name: morph_name.clone(),
                deltas,
            }
        }
    };

    let delta_count = target.deltas.len();
    let mut updated = def.clone();
    let report = ctx.add_or_replace_morph_target(&mut updated, target)?;
    let morph_target_count = updated.morph_targets.len();
    let morph_targets: Vec<String> = updated
        .morph_targets
        .iter()
        .map(|m| m.name.clone())
        .collect();
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "add_morph_target",
        "morph_name": morph_name,
        "delta_count": delta_count,
        "morph_target_count": morph_target_count,
        "morph_targets": morph_targets,
        "geometry_valid": report.geometry_valid,
        "report": report,
    })))
}

fn call_test_pose(session: &Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    let ctx = character_skin::DeformContext::new(mesh, rev, def)?;

    let clip_name = optional_str(args, "clip_name")?;
    let has_bones = args.get("bones").is_some_and(|v| !v.is_null());
    let has_morph_weights = args.get("morph_weights").is_some_and(|v| !v.is_null());
    if clip_name.is_some() && (has_bones || has_morph_weights) {
        return Err(
            "rig_and_skin(action='test_pose') accepts either 'bones'/'morph_weights' or 'clip_name', not both"
                .into(),
        );
    }

    let report = if let Some(name) = clip_name {
        let time_f64 = optional_f64(args, "time")?.unwrap_or(0.0);
        let time = time_f64 as f32;
        if !time.is_finite() {
            return Err("rig_and_skin(action='test_pose') 'time' exceeds finite f32 range".into());
        }
        let clip = def
            .clips
            .iter()
            .find(|c| c.name == name)
            .ok_or("unknown character clip")?;
        let key = clip
            .keys
            .iter()
            .rev()
            .find(|k| k.time <= time)
            .unwrap_or(&clip.keys[0]);
        ctx.deform_pose_report(def, &key.pose)?
    } else {
        let deltas = parse_bone_deltas(args.get("bones"), "test_pose")?;
        let morph_weights = parse_morph_weights(def, args.get("morph_weights"), "test_pose")?;
        let pose = character_skin::pose_from_bone_deltas(def, &deltas, morph_weights)?;
        ctx.deform_pose_report(def, &pose)?
    };

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "test_pose",
        "geometry_valid": report.geometry_valid,
        "triangle_count": report.triangle_count,
        "collapsed_triangles": report.collapsed_triangles.len(),
        "reversed_triangles": report.reversed_triangles.len(),
        "max_edge_stretch": report.max_edge_stretch,
        "rest_signed_volume": report.rest_signed_volume,
        "posed_signed_volume": report.posed_signed_volume,
        "intersections": report.intersections.len(),
    })))
}

fn filter_embedded_textures_for_mesh(
    mesh: &PolyMesh,
    materials: &BTreeMap<u32, export::Material>,
    embedded: &export::EmbeddedTextures,
) -> export::EmbeddedTextures {
    if embedded.is_empty() {
        return export::EmbeddedTextures::new();
    }
    let used_materials: BTreeSet<u32> = mesh.faces.values().map(|f| f.material).collect();
    let referenced_uris: BTreeSet<&str> = materials
        .iter()
        .filter(|(id, _)| used_materials.contains(id))
        .flat_map(|(_, mat)| {
            [
                &mat.base_color_texture,
                &mat.metallic_roughness_texture,
                &mat.normal_texture,
                &mat.occlusion_texture,
            ]
        })
        .flatten()
        .map(|t| t.uri.as_str())
        .collect();
    let filtered: export::EmbeddedTextures = embedded
        .iter()
        .filter(|(uri, _)| referenced_uris.contains(uri.as_str()))
        .map(|(uri, bytes)| (uri.clone(), bytes.clone()))
        .collect();
    if filtered.len() == referenced_uris.len() {
        filtered
    } else {
        export::EmbeddedTextures::new()
    }
}

fn call_export_skinned_glb(session: &Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let path = require_str(args, "path")?.trim();
    if path.is_empty() {
        return Err("rig_and_skin(action='export_skinned_glb') 'path' must be non-empty".into());
    }

    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    let export_options = mesh_model::game::export::Options {
        materials: session.materials.clone(),
        pivot: [0.0; 3],
    };
    let embedded_textures = filter_embedded_textures_for_mesh(
        mesh,
        &export_options.materials,
        &session.embedded_textures,
    );
    let embedded_texture_count = embedded_textures.len();
    let bytes =
        character_skin::glb_with_textures(mesh, rev, def, &export_options, &embedded_textures)?;
    let _summary = character_skin::verify_skinned_glb(&bytes)
        .map_err(|err| format!("skinned GLB verification failed: {err}"))?;
    super::super::tools::write_bytes_atomic(Path::new(path), &bytes)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "export_skinned_glb",
        "path": path,
        "format": "glb",
        "skinned": true,
        "byte_length": bytes.len(),
        "bone_count": def.bones.len(),
        "clip_count": def.clips.len(),
        "morph_target_count": def.morph_targets.len(),
        "vertex_count": def.binding.vertex_count,
        "embedded_textures": embedded_texture_count,
    })))
}

fn call_inspect(session: &Session) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let Some(def) = session.character_skin.as_ref() else {
        return Ok(ToolSuccess::Json(json!({
            "status": "ok",
            "action": "inspect",
            "has_rig": false,
            "valid_for_current_revision": false,
            "bone_count": 0,
            "clip_count": 0,
            "morph_target_count": 0,
            "clips": [],
            "morph_targets": [],
            "bones": [],
        })));
    };

    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    let valid_for_current_revision = character_skin::validate(mesh, rev, def).is_ok();

    let mut world_frames: Vec<Frame> = Vec::with_capacity(def.bones.len());
    for bone in &def.bones {
        let wf = match bone.parent.and_then(|p| world_frames.get(p as usize)) {
            Some(parent_frame) => parent_frame.compose(&bone.rest_local),
            None => bone.rest_local.clone(),
        };
        world_frames.push(wf);
    }

    let mut influenced_vertices = vec![0usize; def.bones.len()];
    let mut max_weight = vec![0.0f32; def.bones.len()];
    for vertex_weights in &def.weights {
        for inf in vertex_weights {
            let bi = inf.bone as usize;
            if bi < def.bones.len() {
                if inf.weight > 0.01 {
                    influenced_vertices[bi] += 1;
                }
                if inf.weight > max_weight[bi] {
                    max_weight[bi] = inf.weight;
                }
            }
        }
    }

    let bones: Vec<Value> = def
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| {
            json!({
                "index": i,
                "name": b.name,
                "parent": b.parent,
                "world_position": world_frames[i].translation,
                "influenced_vertices": influenced_vertices[i],
                "max_weight": max_weight[i],
            })
        })
        .collect();

    let clips: Vec<Value> = def
        .clips
        .iter()
        .map(|c| {
            let duration = c.keys.last().map_or(0.0, |k| k.time);
            json!({
                "name": c.name,
                "key_count": c.keys.len(),
                "duration": duration,
            })
        })
        .collect();

    let morph_targets: Vec<Value> = def
        .morph_targets
        .iter()
        .map(|m| {
            json!({
                "name": m.name,
                "delta_count": m.deltas.len(),
            })
        })
        .collect();

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "inspect",
        "has_rig": true,
        "valid_for_current_revision": valid_for_current_revision,
        "bone_count": def.bones.len(),
        "clip_count": def.clips.len(),
        "morph_target_count": def.morph_targets.len(),
        "vertex_count": def.binding.vertex_count,
        "source_revision": def.binding.source_revision,
        "clips": clips,
        "morph_targets": morph_targets,
        "bones": bones,
        "ragdoll_capsule_count": session
            .character_ragdoll
            .as_ref()
            .map_or(0, |r| r.capsules.len()),
        "socket_count": session.character_sockets.len(),
        "sockets": session.character_sockets,
    })))
}

fn optional_finite_f32_rig(args: &Map<String, Value>, key: &str) -> Result<Option<f32>> {
    match optional_f64(args, key)? {
        None => Ok(None),
        Some(v) => {
            let f = v as f32;
            if !f.is_finite() {
                return Err(format!("rig_and_skin field {key:?} exceeds finite f32 range").into());
            }
            Ok(Some(f))
        }
    }
}

fn call_fit_ragdoll(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    character_skin::validate(mesh, rev, def)?;

    let mut opts = character_skin::RagdollOptions::default();
    if let Some(v) = optional_finite_f32_rig(args, "density_kg_per_m3")? {
        opts.density_kg_per_m3 = v;
    }
    if let Some(v) = optional_finite_f32_rig(args, "min_weight_threshold")? {
        opts.min_weight_threshold = v;
    }
    if let Some(v) = optional_finite_f32_rig(args, "radius_padding")? {
        opts.radius_padding = v;
    }
    if let Some(v) = optional_finite_f32_rig(args, "min_radius")? {
        opts.min_radius = v;
    }

    let spec = character_skin::fit_ragdoll_capsules(mesh, def, &opts)?;
    let spec_for_store = spec.clone();
    session.commit_game_assets_update(|assets, _| {
        assets.character_ragdoll = Some(spec_for_store);
        Ok(())
    })?;
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "fit_ragdoll",
        "capsule_count": spec.capsules.len(),
        "total_mass_kg": spec.total_mass_kg,
        "capsules": spec.capsules,
    })))
}

fn call_blend_clips(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    character_skin::validate(mesh, rev, def)?;

    let clip_a_name = require_str(args, "clip_a")?.trim();
    let clip_b_name = require_str(args, "clip_b")?.trim();
    let out_name = require_str(args, "clip_name")?.trim().to_owned();
    if out_name.is_empty() {
        return Err("rig_and_skin(action='blend_clips') 'clip_name' must be non-empty".into());
    }
    let alpha_f64 = require_f64(args, "alpha")?;
    if !(0.0..=1.0).contains(&alpha_f64) {
        return Err(format!(
            "rig_and_skin(action='blend_clips') 'alpha' must be in 0.0..=1.0 (got {alpha_f64})"
        )
        .into());
    }
    let alpha = alpha_f64 as f32;
    let sample_count = optional_u32(args, "sample_count")?.unwrap_or(9) as usize;

    let clip_a = def
        .clips
        .iter()
        .find(|c| c.name == clip_a_name)
        .ok_or_else(|| {
            format!("rig_and_skin(action='blend_clips') unknown clip_a {clip_a_name:?}")
        })?;
    let clip_b = def
        .clips
        .iter()
        .find(|c| c.name == clip_b_name)
        .ok_or_else(|| {
            format!("rig_and_skin(action='blend_clips') unknown clip_b {clip_b_name:?}")
        })?;

    let blended = character_skin::blend_clips_to_clip(
        &def.bones,
        clip_a,
        clip_b,
        alpha,
        out_name.clone(),
        sample_count,
    )?;
    let key_count = blended.keys.len();
    let duration_sec =
        blended.keys.last().map_or(0.0, |k| k.time) - blended.keys.first().map_or(0.0, |k| k.time);

    let mut updated = def.clone();
    if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == out_name) {
        *existing = blended;
    } else {
        updated.clips.push(blended);
    }
    character_skin::validate(mesh, rev, &updated)?;
    let total_clips = updated.clips.len();
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "blend_clips",
        "clip_name": out_name,
        "clip_a": clip_a_name,
        "clip_b": clip_b_name,
        "alpha": alpha,
        "key_count": key_count,
        "duration_sec": duration_sec,
        "total_clips": total_clips,
    })))
}

fn call_extract_root_motion(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    character_skin::validate(mesh, rev, def)?;

    let clip_name = require_str(args, "clip_name")?.trim().to_owned();
    let root_bone_index = optional_u32(args, "root_bone_index")?.unwrap_or(0) as usize;
    let replace_clip = optional_bool(args, "replace_clip", true)?;

    let clip = def
        .clips
        .iter()
        .find(|c| c.name == clip_name)
        .ok_or_else(|| {
            format!("rig_and_skin(action='extract_root_motion') unknown clip {clip_name:?}")
        })?;

    let extracted = character_skin::extract_root_motion(clip, root_bone_index)?;
    if replace_clip {
        let mut updated = def.clone();
        if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == clip_name) {
            *existing = extracted.in_place_clip;
        }
        character_skin::validate(mesh, rev, &updated)?;
        commit_updated_skin(session, updated)?;
    }

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "extract_root_motion",
        "clip_name": clip_name,
        "root_bone_index": root_bone_index,
        "replaced_clip": replace_clip,
        "motion": {
            "total_translation": extracted.motion.total_translation,
            "horizontal_distance": extracted.motion.horizontal_distance,
            "vertical_delta": extracted.motion.vertical_delta,
            "duration_sec": extracted.motion.duration_sec,
        },
    })))
}

fn call_solve_two_bone_ik(args: &Map<String, Value>) -> Result<ToolSuccess> {
    let root = to_f32_vec3(parse_vec3_f64(args, "root")?, "solve_two_bone_ik root")?;
    let mid = to_f32_vec3(parse_vec3_f64(args, "mid")?, "solve_two_bone_ik mid")?;
    let end = to_f32_vec3(parse_vec3_f64(args, "end")?, "solve_two_bone_ik end")?;
    let target = to_f32_vec3(parse_vec3_f64(args, "target")?, "solve_two_bone_ik target")?;
    let pole_dir = to_f32_vec3(
        parse_vec3_f64(args, "pole_dir")?,
        "solve_two_bone_ik pole_dir",
    )?;

    let solved = character_skin::solve_two_bone_ik(root, mid, end, target, pole_dir)?;
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "solve_two_bone_ik",
        "upper_rotation": solved.upper_rotation,
        "lower_rotation": solved.lower_rotation,
        "solved_mid": solved.solved_mid,
        "solved_end": solved.solved_end,
        "reach_error": solved.reach_error,
        "clamped": solved.clamped,
    })))
}

fn optional_rgb_f32_rig(args: &Map<String, Value>, key: &str) -> Result<Option<[f32; 3]>> {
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

fn parse_hair_style(name: &str) -> Result<(HairStyle, &'static str)> {
    match name {
        "short_crop" => Ok((HairStyle::ShortCrop, "short_crop")),
        "swept_back" => Ok((HairStyle::SweptBack, "swept_back")),
        "ponytail" => Ok((HairStyle::Ponytail, "ponytail")),
        "braid" => Ok((HairStyle::Braid, "braid")),
        "mohawk" => Ok((HairStyle::Mohawk, "mohawk")),
        "beard" => Ok((HairStyle::Beard, "beard")),
        "eyebrows" => Ok((HairStyle::Eyebrows, "eyebrows")),
        "fur_collar" => Ok((HairStyle::FurCollar, "fur_collar")),
        "shoulder_pelt" => Ok((HairStyle::ShoulderPelt, "shoulder_pelt")),
        other => Err(format!(
            "invalid rig_and_skin hair_style {other:?}; expected \"short_crop\", \"swept_back\", \"ponytail\", \"braid\", \"mohawk\", \"beard\", \"eyebrows\", \"fur_collar\", or \"shoulder_pelt\""
        )
        .into()),
    }
}

fn parse_hair_geometry_mode(name: &str) -> Result<(HairGeometryMode, &'static str)> {
    match name {
        "alpha_cards" => Ok((HairGeometryMode::AlphaCards, "alpha_cards")),
        "stylized_clumps" => Ok((HairGeometryMode::StylizedClumps, "stylized_clumps")),
        other => Err(format!(
            "invalid rig_and_skin geometry_mode {other:?}; expected \"alpha_cards\" or \"stylized_clumps\""
        )
        .into()),
    }
}

fn parse_chain_bones_opt(args: &Map<String, Value>) -> Result<Option<usize>> {
    match optional_u32(args, "chain_bones")? {
        None => Ok(None),
        Some(n) if (MIN_CHAIN_BONES..=MAX_CHAIN_BONES).contains(&n) => Ok(Some(n as usize)),
        Some(n) => Err(format!(
            "rig_and_skin 'chain_bones' must be in {MIN_CHAIN_BONES}..={MAX_CHAIN_BONES} (got {n})"
        )
        .into()),
    }
}

fn infer_head_center_and_radius(session: &Session) -> Option<([f32; 3], f32)> {
    let mesh = session.document.mesh();
    let mut iter = mesh.vertices.values();
    let first = *iter.next()?;
    let mut min = first.map(f64::from);
    let mut max = min;
    for p in iter {
        for k in 0..3 {
            let v = f64::from(p[k]);
            min[k] = min[k].min(v);
            max[k] = max[k].max(v);
        }
    }
    let sx = max[0] - min[0];
    let sy = max[1] - min[1];
    let sz = max[2] - min[2];
    let is_full_body = sy > 1e-6 && sz / sy >= 2.0;

    let head_center = if let Some(def) = session.character_skin.as_ref()
        && let Some(head_idx) = def.bones.iter().position(|b| b.name == "head").or_else(|| {
            def.bones
                .iter()
                .position(|b| b.name.eq_ignore_ascii_case("head"))
        }) {
        let mut world_frames: Vec<Frame> = Vec::with_capacity(def.bones.len());
        for bone in &def.bones {
            let wf = match bone.parent.and_then(|p| world_frames.get(p as usize)) {
                Some(parent_frame) => parent_frame.compose(&bone.rest_local),
                None => bone.rest_local.clone(),
            };
            world_frames.push(wf);
        }
        world_frames[head_idx].translation
    } else if is_full_body {
        [
            (0.5 * (min[0] + max[0])) as f32,
            (0.5 * (min[1] + max[1])) as f32,
            (min[2] + 0.88 * sz) as f32,
        ]
    } else {
        [
            (0.5 * (min[0] + max[0])) as f32,
            (0.5 * (min[1] + max[1])) as f32,
            (0.5 * (min[2] + max[2])) as f32,
        ]
    };

    let head_radius = if is_full_body {
        ((0.085 * sz).min(0.45 * sx.min(sy))).max(0.02) as f32
    } else {
        (0.45 * sx.min(sy).min(sz)).max(0.02) as f32
    };
    Some((head_center, head_radius))
}

fn call_transfer_weights(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let source_glb_path = optional_str(args, "source_glb_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let target_glb_path = optional_str(args, "target_glb_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let export_glb_path = optional_str(args, "export_glb_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let transfer_mode_str =
        optional_str(args, "transfer_mode")?.unwrap_or("smooth_nearest_surface");
    let mode = match transfer_mode_str {
        "smooth_nearest_surface" => character_skin::WeightTransferMode::SmoothNearestSurface,
        "nearest_vertex" => character_skin::WeightTransferMode::NearestVertex,
        other => {
            return Err(format!(
                "invalid rig_and_skin transfer_mode {other:?}; expected \"smooth_nearest_surface\" or \"nearest_vertex\""
            )
            .into());
        }
    };
    let smooth_iterations = optional_u32(args, "smooth_iterations")?.unwrap_or(2);
    if smooth_iterations > 16 {
        return Err(format!(
            "rig_and_skin(action='transfer_weights') 'smooth_iterations' must be in 0..=16 (got {smooth_iterations})"
        )
        .into());
    }
    let smooth_factor_f64 = optional_f64(args, "smooth_factor")?.unwrap_or(0.35);
    if !(0.0..=1.0).contains(&smooth_factor_f64) {
        return Err(format!(
            "rig_and_skin(action='transfer_weights') 'smooth_factor' must be in 0.0..=1.0 (got {smooth_factor_f64})"
        )
        .into());
    }
    let max_influences =
        optional_u32(args, "max_influences")?.unwrap_or(DEFAULT_MAX_INFLUENCES) as usize;
    if !(1..=character_skin::MAX_INFLUENCES).contains(&max_influences) {
        return Err(format!(
            "rig_and_skin(action='transfer_weights') 'max_influences' must be in 1..={} (got {max_influences})",
            character_skin::MAX_INFLUENCES
        )
        .into());
    }
    let copy_clips = optional_bool(args, "copy_clips", true)?;
    let opts = character_skin::WeightTransferOptions {
        mode,
        smooth_iterations,
        smooth_factor: smooth_factor_f64 as f32,
        max_influences,
        copy_clips,
    };

    match (source_glb_path, target_glb_path) {
        (Some(_), Some(_)) => Err(
            "rig_and_skin(action='transfer_weights') accepts either 'source_glb_path' or 'target_glb_path', not both"
                .into(),
        ),
        (None, None) => Err(
            "rig_and_skin(action='transfer_weights') requires either 'source_glb_path' or 'target_glb_path'"
                .into(),
        ),
        (Some(src_path), None) => {
            let active_mesh = session.document.mesh();
            if active_mesh.vertices.is_empty() || active_mesh.faces.is_empty() {
                return Err(
                    "rig_and_skin(action='transfer_weights') with 'source_glb_path' requires a non-empty active mesh"
                        .into(),
                );
            }
            let src_bytes = std::fs::read(src_path).map_err(|e| {
                format!("rig_and_skin(action='transfer_weights') failed to read {src_path:?}: {e}")
            })?;
            let src_import = import_glb(&src_bytes, &ImportOptions::default())?;
            let src_skin = src_import.skin.ok_or_else(|| {
                format!("source GLB {src_path:?} does not contain a skeletal skin definition")
            })?;
            let active_rev = session.active_content_revision();
            let (transferred_def, report) = character_skin::transfer_skin_weights(
                &src_import.mesh,
                &src_skin,
                active_mesh,
                active_rev,
                &opts,
            )?;

            let mut embedded_texture_count = 0usize;
            if let Some(out_path) = export_glb_path {
                let export_options = export::Options {
                    materials: session.materials.clone(),
                    pivot: [0.0; 3],
                };
                let embedded_textures = filter_embedded_textures_for_mesh(
                    active_mesh,
                    &export_options.materials,
                    &session.embedded_textures,
                );
                embedded_texture_count = embedded_textures.len();
                let bytes = character_skin::glb_with_textures(
                    active_mesh,
                    active_rev,
                    &transferred_def,
                    &export_options,
                    &embedded_textures,
                )?;
                let _summary = character_skin::verify_skinned_glb(&bytes)
                    .map_err(|err| format!("transferred skinned GLB verification failed: {err}"))?;
                super::super::tools::write_bytes_atomic(Path::new(out_path), &bytes)?;
            }

            let bone_count = transferred_def.bones.len();
            let clip_count = transferred_def.clips.len();
            commit_updated_skin(session, transferred_def)?;

            let mut out = json!({
                "status": "ok",
                "action": "transfer_weights",
                "transferred_vertices": report.transferred_vertices,
                "max_surface_distance": report.max_surface_distance,
                "mean_surface_distance": report.mean_surface_distance,
                "mode": transfer_mode_str,
                "bones": bone_count,
                "clips": clip_count,
            });
            if let (Some(out_path), Some(obj)) = (export_glb_path, out.as_object_mut()) {
                obj.insert("export_glb_path".into(), json!(out_path));
                obj.insert("embedded_textures".into(), json!(embedded_texture_count));
            }
            Ok(ToolSuccess::Json(out))
        }
        (None, Some(tgt_path)) => {
            let active_def = active_skin(session)?;
            let active_mesh = session.document.mesh();
            let active_rev = session.active_content_revision();
            character_skin::validate(active_mesh, active_rev, active_def)?;

            let tgt_bytes = std::fs::read(tgt_path).map_err(|e| {
                format!("rig_and_skin(action='transfer_weights') failed to read {tgt_path:?}: {e}")
            })?;
            let tgt_import = import_glb(&tgt_bytes, &ImportOptions::default())?;
            let (transferred_def, report) = character_skin::transfer_skin_weights(
                active_mesh,
                active_def,
                &tgt_import.mesh,
                0,
                &opts,
            )?;

            let mut embedded_texture_count = 0usize;
            if let Some(out_path) = export_glb_path {
                let export_options = export::Options {
                    materials: tgt_import.materials,
                    pivot: [0.0; 3],
                };
                let embedded_textures = filter_embedded_textures_for_mesh(
                    &tgt_import.mesh,
                    &export_options.materials,
                    &tgt_import.embedded_textures,
                );
                embedded_texture_count = embedded_textures.len();
                let bytes = character_skin::glb_with_textures(
                    &tgt_import.mesh,
                    0,
                    &transferred_def,
                    &export_options,
                    &embedded_textures,
                )?;
                let _summary = character_skin::verify_skinned_glb(&bytes)
                    .map_err(|err| format!("transferred skinned GLB verification failed: {err}"))?;
                super::super::tools::write_bytes_atomic(Path::new(out_path), &bytes)?;
            }

            let mut out = json!({
                "status": "ok",
                "action": "transfer_weights",
                "transferred_vertices": report.transferred_vertices,
                "max_surface_distance": report.max_surface_distance,
                "mean_surface_distance": report.mean_surface_distance,
                "mode": transfer_mode_str,
                "bones": transferred_def.bones.len(),
                "clips": transferred_def.clips.len(),
            });
            if let (Some(out_path), Some(obj)) = (export_glb_path, out.as_object_mut()) {
                obj.insert("export_glb_path".into(), json!(out_path));
                obj.insert("embedded_textures".into(), json!(embedded_texture_count));
            }
            Ok(ToolSuccess::Json(out))
        }
    }
}

fn call_attach_rigid(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let mesh = session.document.mesh();
    if mesh.vertices.is_empty() || mesh.faces.is_empty() {
        return Err(
            "rig_and_skin(action='attach_rigid') requires a non-empty active mesh; build or import geometry first"
                .into(),
        );
    }

    let source_glb_path = optional_str(args, "source_glb_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let preset_name = optional_str(args, "preset")?;
    let export_glb_path = optional_str(args, "export_glb_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let copy_clips = optional_bool(args, "copy_clips", true)?;

    if source_glb_path.is_some() && preset_name.is_some() {
        return Err(
            "rig_and_skin(action='attach_rigid') accepts either 'source_glb_path' or 'preset', not both"
                .into(),
        );
    }

    let (bones, inherited_clips) = if let Some(src_path) = source_glb_path {
        let src_bytes = std::fs::read(src_path).map_err(|e| {
            format!("rig_and_skin(action='attach_rigid') failed to read {src_path:?}: {e}")
        })?;
        let src_import = import_glb(&src_bytes, &ImportOptions::default())?;
        let src_skin = src_import.skin.ok_or_else(|| {
            format!("source GLB {src_path:?} does not contain a skeletal skin definition")
        })?;
        let clips = if copy_clips {
            src_skin
                .clips
                .into_iter()
                .map(|mut clip| {
                    for key in &mut clip.keys {
                        key.pose.morph_weights.clear();
                    }
                    clip
                })
                .collect()
        } else {
            Vec::new()
        };
        (src_skin.bones, clips)
    } else if let Some(preset_name) = preset_name {
        let preset = parse_preset(preset_name)?;
        let chain_bones = parse_chain_bones_opt(args)?;
        (
            character_skin::preset_bones(mesh, preset, chain_bones)?,
            Vec::new(),
        )
    } else if let Some(def) = session.character_skin.as_ref() {
        (def.bones.clone(), Vec::new())
    } else {
        return Err(
            "rig_and_skin(action='attach_rigid') requires an active rig, 'source_glb_path', or 'preset' (\"biped\", \"hero_biped\", \"spine_chain\", or \"hinge\")"
                .into(),
        );
    };

    let bone_name_arg = optional_str(args, "bone_name")?.map(str::trim);
    let bone_index_arg = optional_u32(args, "bone_index")?;
    let rev = session.active_content_revision();
    let (mut def, resolved_index, resolved_name) = match (bone_name_arg, bone_index_arg) {
        (Some(_), Some(_)) => {
            return Err(
                "rig_and_skin(action='attach_rigid') accepts either 'bone_name' or 'bone_index', not both"
                    .into(),
            );
        }
        (None, None) => {
            return Err(
                "rig_and_skin(action='attach_rigid') requires either 'bone_name' or 'bone_index'"
                    .into(),
            );
        }
        (Some(name), None) => {
            if name.is_empty() {
                return Err(
                    "rig_and_skin(action='attach_rigid') 'bone_name' must be non-empty".into(),
                );
            }
            let def = character_skin::attach_rigid_to_bone_by_name(mesh, &bones, name, rev)?;
            let idx = def.bones.iter().position(|b| b.name == name).unwrap_or(0);
            (def, idx, name.to_owned())
        }
        (None, Some(idx_u32)) => {
            let idx = idx_u32 as usize;
            let def = character_skin::attach_rigid_to_bone(mesh, &bones, idx, rev)?;
            let name = def.bones[idx].name.clone();
            (def, idx, name)
        }
    };

    if !inherited_clips.is_empty() {
        def.clips = inherited_clips;
        character_skin::validate(mesh, rev, &def)?;
    }

    let mut embedded_texture_count = 0usize;
    if let Some(out_path) = export_glb_path {
        let export_options = export::Options {
            materials: session.materials.clone(),
            pivot: [0.0; 3],
        };
        let embedded_textures = filter_embedded_textures_for_mesh(
            mesh,
            &export_options.materials,
            &session.embedded_textures,
        );
        embedded_texture_count = embedded_textures.len();
        let bytes = character_skin::glb_with_textures(
            mesh,
            rev,
            &def,
            &export_options,
            &embedded_textures,
        )?;
        let _summary = character_skin::verify_skinned_glb(&bytes)
            .map_err(|err| format!("rigidly attached skinned GLB verification failed: {err}"))?;
        super::super::tools::write_bytes_atomic(Path::new(out_path), &bytes)?;
    }

    let bound_vertices = def.binding.vertex_count;
    let bone_count = def.bones.len();
    let clip_count = def.clips.len();
    commit_updated_skin(session, def)?;

    let mut out = json!({
        "status": "ok",
        "action": "attach_rigid",
        "bone_index": resolved_index,
        "bone_name": resolved_name,
        "bound_vertices": bound_vertices,
        "bones": bone_count,
        "clips": clip_count,
    });
    if let (Some(out_path), Some(obj)) = (export_glb_path, out.as_object_mut()) {
        obj.insert("export_glb_path".into(), json!(out_path));
        obj.insert("embedded_textures".into(), json!(embedded_texture_count));
    }
    Ok(ToolSuccess::Json(out))
}

fn call_mirror_weights(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    character_skin::validate(mesh, rev, def)?;

    let source_positive_x = optional_bool(args, "source_positive_x", true)?;
    let center_tolerance = optional_finite_f32_rig(args, "center_tolerance")?.unwrap_or(1e-3);
    if center_tolerance < 0.0 {
        return Err(
            "rig_and_skin(action='mirror_weights') 'center_tolerance' must be >= 0.0".into(),
        );
    }
    let max_influences =
        optional_u32(args, "max_influences")?.unwrap_or(DEFAULT_MAX_INFLUENCES) as usize;
    if !(1..=character_skin::MAX_INFLUENCES).contains(&max_influences) {
        return Err(format!(
            "rig_and_skin(action='mirror_weights') 'max_influences' must be in 1..={} (got {max_influences})",
            character_skin::MAX_INFLUENCES
        )
        .into());
    }

    let opts = character_skin::MirrorWeightsOptions {
        source_positive_x,
        center_tolerance,
        max_influences,
    };
    let (mirrored_def, report) = character_skin::mirror_skin_weights(mesh, def, &opts)?;
    commit_updated_skin(session, mirrored_def)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "mirror_weights",
        "mirrored_vertices": report.mirrored_vertices,
        "centerline_vertices": report.centerline_vertices,
        "paired_bones": report.paired_bones,
        "max_mirror_match_distance": report.max_mirror_match_distance,
    })))
}

fn call_mirror_morph(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    let ctx = character_skin::DeformContext::new(mesh, rev, def)?;

    let source_morph_name = require_str(args, "source_morph_name")?.trim().to_owned();
    if source_morph_name.is_empty() {
        return Err(
            "rig_and_skin(action='mirror_morph') 'source_morph_name' must be non-empty".into(),
        );
    }
    let morph_name = require_str(args, "morph_name")?.trim().to_owned();
    if morph_name.is_empty() {
        return Err("rig_and_skin(action='mirror_morph') 'morph_name' must be non-empty".into());
    }
    let center_tolerance = optional_finite_f32_rig(args, "center_tolerance")?.unwrap_or(1e-3);
    if center_tolerance < 0.0 {
        return Err("rig_and_skin(action='mirror_morph') 'center_tolerance' must be >= 0.0".into());
    }

    let source_target = def
        .morph_targets
        .iter()
        .find(|m| m.name == source_morph_name)
        .ok_or_else(|| {
            format!(
                "rig_and_skin(action='mirror_morph') unknown source_morph_name {source_morph_name:?}"
            )
        })?;
    let mirrored = character_skin::mirror_morph_target(
        mesh,
        source_target,
        morph_name.clone(),
        center_tolerance,
    )?;
    let vertex_deltas = mirrored.deltas.len();

    let mut updated = def.clone();
    let _report = ctx.add_or_replace_morph_target(&mut updated, mirrored)?;
    let total_morph_targets = updated.morph_targets.len();
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "mirror_morph",
        "source_morph_name": source_morph_name,
        "morph_name": morph_name,
        "vertex_deltas": vertex_deltas,
        "total_morph_targets": total_morph_targets,
    })))
}

fn call_add_hair(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;

    let mut opts = HairOptions::default();
    let style_raw = optional_str(args, "hair_style")?.unwrap_or("swept_back");
    let (style, hair_style_str) = parse_hair_style(style_raw)?;
    opts.style = style;

    let mode_raw = optional_str(args, "geometry_mode")?.unwrap_or("alpha_cards");
    let (geometry_mode, geometry_mode_str) = parse_hair_geometry_mode(mode_raw)?;
    opts.geometry_mode = geometry_mode;

    let snap_to_active = optional_bool(args, "snap_to_active", true)?;
    let replace = optional_bool(args, "replace", false)?;

    let inferred = infer_head_center_and_radius(session);
    if let Some(center) = optional_vec3_f64(args, "head_center")? {
        opts.head_center = to_f32_vec3(center, "add_hair head_center")?;
    } else if let Some((inferred_center, _)) = inferred {
        opts.head_center = inferred_center;
    }

    if let Some(radius) = optional_finite_f32_rig(args, "head_radius")? {
        opts.head_radius = radius;
    } else if let Some((_, inferred_radius)) = inferred
        && args.get("head_center").is_none_or(Value::is_null)
    {
        opts.head_radius = inferred_radius;
    }

    if let Some(v) = optional_u32(args, "strand_count")? {
        opts.strand_count = v;
    }
    if let Some(v) = optional_finite_f32_rig(args, "strand_length")? {
        opts.strand_length = v;
    }
    if let Some(v) = optional_finite_f32_rig(args, "strand_width")? {
        opts.strand_width = v;
    }
    if let Some(v) = optional_finite_f32_rig(args, "curl")? {
        opts.curl = v;
    }
    if let Some(v) = optional_finite_f32_rig(args, "gravity")? {
        opts.gravity = v;
    }
    if let Some(v) = optional_u64(args, "seed")? {
        opts.seed = v;
    }
    if let Some(c) = optional_rgb_f32_rig(args, "base_color")? {
        opts.base_color = c;
    }
    if let Some(c) = optional_rgb_f32_rig(args, "tip_color")? {
        opts.tip_color = c;
    }
    if let Some(res) = optional_u32(args, "texture_resolution")? {
        opts.texture_resolution = res;
    }

    let export_glb_path = optional_str(args, "export_glb_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let snap_surface = if snap_to_active && !session.document.mesh().faces.is_empty() {
        Some(session.document.mesh())
    } else {
        None
    };
    let asset = build_character_hair(&opts, snap_surface)?;

    if let Some(out_path) = export_glb_path {
        let mut export_opts = export::Options::default();
        export_opts.materials.insert(0, asset.material.clone());
        let asset_name = format!("hair_{hair_style_str}");
        let glb_bytes = if asset.is_alpha_masked {
            mesh_model::spatial::with_intersection_audit_reuse(|| {
                mesh_model::spatial::remember_validated_mesh(&asset.mesh);
                export::glb_with_textures_named(
                    &asset.mesh,
                    &export_opts,
                    &asset.embedded_textures,
                    &asset_name,
                )
            })?
        } else {
            export::glb_with_textures_named(
                &asset.mesh,
                &export_opts,
                &asset.embedded_textures,
                &asset_name,
            )?
        };
        super::super::tools::write_bytes_atomic(Path::new(out_path), &glb_bytes)?;
    }

    let target_slot = if replace || session.document.mesh().faces.is_empty() {
        0
    } else {
        session
            .materials
            .keys()
            .copied()
            .chain(session.document.mesh().faces.values().map(|f| f.material))
            .max()
            .map_or(0, |m| m.saturating_add(1))
    };

    let mut hair_mesh = asset.mesh;
    if target_slot != 0 {
        for face in hair_mesh.faces.values_mut() {
            face.material = target_slot;
        }
    }

    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("add_hair");
    let embedded_texture_count = asset.embedded_textures.len();
    let mat = asset.material;
    let embedded_textures = asset.embedded_textures;
    let mat_name = mat
        .name
        .clone()
        .unwrap_or_else(|| format!("hair_{hair_style_str}"));

    session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(hair_mesh),
                    replace,
                    allow_self_intersections: asset.is_alpha_masked,
                }),
                output_prefix: None,
            }],
            false,
            ResponseDetail::Compact,
            |_mesh, _rev, assets| {
                if replace {
                    assets.clear();
                } else {
                    assets.lods.clear();
                    assets.colliders.clear();
                    assets.character_skin = None;
                }
                assets.materials.insert(target_slot, mat);
                assets.material_names.insert(mat_name, target_slot);
                for (uri, bytes) in embedded_textures {
                    assets.embedded_textures.insert(uri, bytes);
                }
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    let mut out = json!({
        "status": "ok",
        "action": "add_hair",
        "hair_style": hair_style_str,
        "geometry_mode": geometry_mode_str,
        "strand_count": asset.strand_count,
        "triangle_count": asset.triangle_count,
        "is_alpha_masked": asset.is_alpha_masked,
        "snapped_to_surface": asset.snapped_to_surface,
        "embedded_textures": embedded_texture_count,
        "material_slot": target_slot,
    });
    if let (Some(out_path), Some(obj)) = (export_glb_path, out.as_object_mut()) {
        obj.insert("export_glb_path".into(), json!(out_path));
    }
    Ok(ToolSuccess::Json(out))
}

fn bone_world_frames(bones: &[character_skin::Bone]) -> Vec<Frame> {
    let mut world_frames: Vec<Frame> = Vec::with_capacity(bones.len());
    for bone in bones {
        let wf = match bone.parent.and_then(|p| world_frames.get(p as usize)) {
            Some(parent_frame) => parent_frame.compose(&bone.rest_local),
            None => bone.rest_local.clone(),
        };
        world_frames.push(wf);
    }
    world_frames
}

fn world_point_to_bone_local(wf: &Frame, world_pos: [f64; 3]) -> Result<[f32; 3]> {
    let diff = [
        world_pos[0] - f64::from(wf.translation[0]),
        world_pos[1] - f64::from(wf.translation[1]),
        world_pos[2] - f64::from(wf.translation[2]),
    ];
    let rot = wf.rotation.map(|row| row.map(f64::from));
    to_f32_vec3(
        mat_transpose_mul_vec3(&rot, diff),
        "socket local_translation",
    )
}

fn resolve_socket_bone_index(
    bones: &[character_skin::Bone],
    world_frames: &[Frame],
    requested_name: &str,
    world_pos: [f64; 3],
) -> usize {
    if let Some(i) = bones.iter().position(|b| b.name == requested_name) {
        return i;
    }
    if let Some(i) = bones
        .iter()
        .position(|b| b.name.eq_ignore_ascii_case(requested_name))
    {
        return i;
    }
    let aliases: &[&str] = match requested_name {
        "hand_l" => &["forearm_l", "arm_l"],
        "hand_r" => &["forearm_r", "arm_r"],
        "hips" | "pelvis" => &["root", "spine"],
        "torso" => &["chest", "spine", "root"],
        _ => &[],
    };
    for &alias in aliases {
        if let Some(i) = bones.iter().position(|b| b.name == alias) {
            return i;
        }
    }
    let mut best_idx = 0usize;
    let mut best_d2 = f64::INFINITY;
    for (i, wf) in world_frames.iter().enumerate() {
        let dx = world_pos[0] - f64::from(wf.translation[0]);
        let dy = world_pos[1] - f64::from(wf.translation[1]);
        let dz = world_pos[2] - f64::from(wf.translation[2]);
        let d2 = dx * dx + dy * dy + dz * dz;
        if d2 < best_d2 {
            best_d2 = d2;
            best_idx = i;
        }
    }
    best_idx
}

fn mat3_to_quat_f64(r: [[f64; 3]; 3]) -> [f64; 4] {
    let trace = r[0][0] + r[1][1] + r[2][2];
    let q = if trace > 0.0 {
        let s = (trace + 1.0).sqrt() * 2.0;
        [
            (r[2][1] - r[1][2]) / s,
            (r[0][2] - r[2][0]) / s,
            (r[1][0] - r[0][1]) / s,
            0.25 * s,
        ]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).max(0.0).sqrt() * 2.0;
        [
            0.25 * s,
            (r[0][1] + r[1][0]) / s,
            (r[0][2] + r[2][0]) / s,
            (r[2][1] - r[1][2]) / s,
        ]
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).max(0.0).sqrt() * 2.0;
        [
            (r[0][1] + r[1][0]) / s,
            0.25 * s,
            (r[1][2] + r[2][1]) / s,
            (r[0][2] - r[2][0]) / s,
        ]
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).max(0.0).sqrt() * 2.0;
        [
            (r[0][2] + r[2][0]) / s,
            (r[1][2] + r[2][1]) / s,
            0.25 * s,
            (r[1][0] - r[0][1]) / s,
        ]
    };
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-15 {
        [q[0] / len, q[1] / len, q[2] / len, q[3] / len]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

fn world_quat_to_bone_local(wf: &Frame, world_quat: [f32; 4]) -> [f32; 4] {
    let q_bone = mat3_to_quat_f64(wf.rotation.map(|row| row.map(f64::from)));
    let inv = [-q_bone[0], -q_bone[1], -q_bone[2], q_bone[3]];
    let qw = world_quat.map(f64::from);
    let q = [
        inv[3] * qw[0] + inv[0] * qw[3] + inv[1] * qw[2] - inv[2] * qw[1],
        inv[3] * qw[1] - inv[0] * qw[2] + inv[1] * qw[3] + inv[2] * qw[0],
        inv[3] * qw[2] + inv[0] * qw[1] - inv[1] * qw[0] + inv[2] * qw[3],
        inv[3] * qw[3] - inv[0] * qw[0] - inv[1] * qw[1] - inv[2] * qw[2],
    ];
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-15 {
        [
            (q[0] / len) as f32,
            (q[1] / len) as f32,
            (q[2] / len) as f32,
            (q[3] / len) as f32,
        ]
    } else {
        world_quat
    }
}

fn character_sockets_to_pack_sockets(
    sockets: &[CharacterSocket],
    bones: Option<&[character_skin::Bone]>,
) -> Result<Vec<PackSocket>> {
    let mut out = Vec::with_capacity(sockets.len());
    if let Some(bones) = bones
        && !bones.is_empty()
    {
        let world_frames = bone_world_frames(bones);
        for s in sockets {
            let bi = resolve_socket_bone_index(bones, &world_frames, &s.bone_name, s.position);
            let local_translation = world_point_to_bone_local(&world_frames[bi], s.position)?;
            let local_rotation_quat = world_quat_to_bone_local(&world_frames[bi], s.rotation_quat);
            out.push(PackSocket {
                name: s.name.clone(),
                bone_index: bi as u32,
                bone_name: bones[bi].name.clone(),
                local_translation,
                local_rotation_quat,
            });
        }
    } else {
        for s in sockets {
            out.push(PackSocket {
                name: s.name.clone(),
                bone_index: 0,
                bone_name: s.bone_name.clone(),
                local_translation: to_f32_vec3(s.position, "socket world position")?,
                local_rotation_quat: s.rotation_quat,
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

fn reconcile_sockets_for_skin(
    sockets: &mut Vec<PackSocket>,
    bones: &[character_skin::Bone],
    from_unrigged_world: bool,
) -> Result<()> {
    if sockets.is_empty() || bones.is_empty() {
        return Ok(());
    }
    let world_frames = bone_world_frames(bones);
    if from_unrigged_world {
        for sock in sockets.iter_mut() {
            let world_pos = sock.local_translation.map(f64::from);
            let bi = resolve_socket_bone_index(bones, &world_frames, &sock.bone_name, world_pos);
            sock.bone_index = bi as u32;
            sock.bone_name = bones[bi].name.clone();
            sock.local_translation = world_point_to_bone_local(&world_frames[bi], world_pos)?;
        }
    } else {
        sockets.retain_mut(|sock| {
            if let Some(bi) = bones.iter().position(|b| b.name == sock.bone_name) {
                sock.bone_index = bi as u32;
                true
            } else {
                false
            }
        });
    }
    sockets.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(())
}

fn parse_character_archetype(name: &str) -> Result<CharacterArchetype> {
    match name {
        "heroic" => Ok(CharacterArchetype::Heroic),
        "stylized" => Ok(CharacterArchetype::Stylized),
        "athletic" => Ok(CharacterArchetype::Athletic),
        "stout" => Ok(CharacterArchetype::Stout),
        "quadruped" => Ok(CharacterArchetype::Quadruped),
        other => Err(format!(
            "invalid rig_and_skin archetype {other:?}; expected \"heroic\", \"stylized\", \"athletic\", \"stout\", or \"quadruped\""
        )
        .into()),
    }
}

fn parse_character_pose(name: &str) -> Result<(CharacterPose, &'static str)> {
    match name {
        "a_pose" => Ok((CharacterPose::APose, "a_pose")),
        "t_pose" => Ok((CharacterPose::TPose, "t_pose")),
        other => Err(format!(
            "invalid rig_and_skin pose {other:?}; expected \"a_pose\" or \"t_pose\""
        )
        .into()),
    }
}

fn parse_auto_smooth_deg(args: &Map<String, Value>, action: &str) -> Result<f64> {
    let angle = optional_f64(args, "auto_smooth_deg")?.unwrap_or(60.0);
    if !angle.is_finite() || !(0.0..=180.0).contains(&angle) {
        return Err(format!(
            "rig_and_skin(action='{action}') 'auto_smooth_deg' must be in 0.0..=180.0 (got {angle})"
        )
        .into());
    }
    Ok(angle)
}

fn apply_auto_smooth_in_place(mesh: &mut PolyMesh, angle_deg: f64) -> Result<()> {
    if angle_deg <= 0.0 || mesh.faces.is_empty() {
        return Ok(());
    }
    let all_faces: Vec<FaceId> = mesh.faces.keys().copied().collect();
    let plan = mesh_model::shading::auto_smooth_edges(mesh, &all_faces, angle_deg as f32)?;
    for fid in plan.smooth_faces {
        if let Some(face) = mesh.faces.get_mut(&fid) {
            face.shading = mesh_model::FaceShading::Smooth;
        }
    }
    for eid in plan.sharp_edges {
        if let Some(edge) = mesh.edges.get_mut(&eid) {
            edge.crease = 1.0;
        }
    }
    for eid in plan.soft_edges {
        if let Some(edge) = mesh.edges.get_mut(&eid) {
            edge.crease = 0.0;
        }
    }
    Ok(())
}

fn call_build_character_base(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;

    let use_gpu = optional_bool(args, "use_gpu", false)?;
    if use_gpu {
        return Err(
            "character_sculpt(action='build_character_base') does not support use_gpu=true directly; use action='sdf_sculpt' with use_gpu=true or set use_gpu=false"
                .into(),
        );
    }
    let archetype =
        parse_character_archetype(optional_str(args, "archetype")?.unwrap_or("heroic"))?;
    let (pose, pose_str) = parse_character_pose(optional_str(args, "pose")?.unwrap_or("a_pose"))?;
    let mut opts = CharacterBaseOptions::for_archetype(archetype);
    opts.pose = pose;
    if let Some(v) = optional_f64(args, "height")? {
        opts.height = v;
    }
    if let Some(v) = optional_f64(args, "head_ratio")? {
        opts.head_ratio = v;
    }
    if let Some(v) = optional_f64(args, "shoulder_width")? {
        opts.shoulder_width = v;
    }
    if let Some(v) = optional_f64(args, "hip_width")? {
        opts.hip_width = v;
    }
    if let Some(v) = optional_f64(args, "torso_taper")? {
        opts.torso_taper = v;
    }
    if let Some(v) = optional_f64(args, "limb_thickness")? {
        opts.limb_thickness = v;
    }
    if let Some(r) = optional_u32(args, "resolution")? {
        if !(16..=48).contains(&r) {
            return Err(format!(
                "rig_and_skin(action='build_character_base') 'resolution' must be in 16..=48 (got {r})"
            )
            .into());
        }
        opts.resolution = r as usize;
    }
    let auto_rig = optional_bool(args, "auto_rig", false)?;
    let auto_rig_preset_str = optional_str(args, "auto_rig_preset")?.unwrap_or("biped");
    let biped_preset = match auto_rig_preset_str {
        "biped" => character_skin::RigPreset::Biped,
        "hero_biped" => character_skin::RigPreset::HeroBiped,
        other => {
            return Err(format!(
                "invalid rig_and_skin(action='build_character_base') auto_rig_preset {other:?}; expected \"biped\" or \"hero_biped\""
            )
            .into());
        }
    };
    let auto_smooth_deg = parse_auto_smooth_deg(args, "build_character_base")?;

    let mut res = build_character_base(&opts)?;
    apply_auto_smooth_in_place(&mut res.mesh, auto_smooth_deg)?;
    let vertex_count = res.mesh.vertices.len();
    let triangle_count = res.mesh.faces.len();

    let mut commands = Vec::with_capacity(1 + res.role_faces.len());
    commands.push(DocumentCommand::Operation {
        operation: Operation::Game(GameOperation::LoadMesh {
            mesh: Box::new(res.mesh),
            replace: true,
            allow_self_intersections: false,
        }),
        output_prefix: None,
    });
    let mut roles_map = Map::new();
    for (role, faces) in &res.role_faces {
        if !faces.is_empty() {
            commands.push(DocumentCommand::SetSelection {
                name: role.clone(),
                selection: mesh_document::Selection::faces(faces.clone()),
            });
            roles_map.insert(format!("${role}"), json!(faces.len()));
        }
    }

    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("character_base");
    let mut bone_count = 0usize;
    let mut pack_sockets: Vec<PackSocket> = Vec::new();
    let effective_rig_preset_str = if archetype == CharacterArchetype::Quadruped {
        "spine_chain"
    } else {
        auto_rig_preset_str
    };
    let res_sockets = &res.sockets;
    session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            commands,
            false,
            ResponseDetail::Compact,
            |new_mesh, new_rev, assets| {
                assets.clear();
                if auto_rig {
                    let (rig_preset, chain_len) = if archetype == CharacterArchetype::Quadruped {
                        (character_skin::RigPreset::SpineChain, Some(6))
                    } else {
                        (biped_preset, None)
                    };
                    let bones = character_skin::preset_bones(new_mesh, rig_preset, chain_len)?;
                    let report = character_skin::auto_bind(
                        new_mesh,
                        new_rev,
                        bones,
                        &character_skin::AutoSkinOptions::default(),
                    )?;
                    bone_count = report.definition.bones.len();
                    assets.character_skin = Some(report.definition);
                }
                let sockets = character_sockets_to_pack_sockets(
                    res_sockets,
                    assets.character_skin.as_ref().map(|d| d.bones.as_slice()),
                )?;
                pack_sockets = sockets.clone();
                assets.character_sockets = sockets;
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    let mut out = json!({
        "status": "ok",
        "executor": "cpu",
        "action": "build_character_base",
        "archetype": res.archetype.as_str(),
        "pose": pose_str,
        "height": res.height,
        "vertex_count": vertex_count,
        "triangle_count": triangle_count,
        "symmetry_error": res.symmetry_error,
        "auto_smooth_deg": auto_smooth_deg,
        "roles": Value::Object(roles_map),
        "sockets": pack_sockets,
        "auto_rigged": auto_rig,
    });
    if auto_rig && let Some(obj) = out.as_object_mut() {
        obj.insert("bone_count".into(), json!(bone_count));
        obj.insert("auto_rig_preset".into(), json!(effective_rig_preset_str));
    }
    Ok(ToolSuccess::Json(out))
}

fn call_extract_garment_shell(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    if session.document.mesh().faces.is_empty() {
        return Err(
            "rig_and_skin(action='extract_garment_shell') requires a non-empty active body mesh"
                .into(),
        );
    }

    let roles_arg = args.get("roles").filter(|v| !v.is_null());
    let faces_opt = parse_face_ids_arg(args)?;
    let face_ids: Vec<FaceId> = match (roles_arg, faces_opt) {
        (Some(_), Some(_)) => {
            return Err(
                "rig_and_skin(action='extract_garment_shell') accepts either 'roles' or 'faces', not both"
                    .into(),
            );
        }
        (None, None) => {
            return Err(
                "rig_and_skin(action='extract_garment_shell') requires either 'roles' or 'faces'"
                    .into(),
            );
        }
        (Some(raw_roles), None) => {
            let role_names: Vec<String> = serde_json::from_value(raw_roles.clone()).map_err(|e| {
                format!("rig_and_skin(action='extract_garment_shell') 'roles' must be an array of strings: {e}")
            })?;
            if role_names.is_empty() {
                return Err(
                    "rig_and_skin(action='extract_garment_shell') 'roles' must be non-empty".into(),
                );
            }
            let content = session.document.content();
            let mut merged = BTreeSet::new();
            for role in &role_names {
                let tref = ensure_dollar(role)?;
                let resolved = content.resolve_faces(&tref)?;
                merged.extend(resolved);
            }
            merged.into_iter().collect()
        }
        (None, Some(fids)) => fids,
    };
    if face_ids.is_empty() {
        return Err(
            "rig_and_skin(action='extract_garment_shell') resolved zero faces from selection"
                .into(),
        );
    }

    let mut opts = GarmentShellOptions::default();
    if let Some(v) = optional_f64(args, "ease")? {
        opts.ease = v;
    }
    if let Some(v) = optional_f64(args, "thickness")? {
        opts.thickness = v;
    }
    if let Some(v) = optional_f64(args, "hem_flare")? {
        opts.hem_flare = v;
    }
    if let Some(v) = optional_u32(args, "smooth_iterations")? {
        if v > 4 {
            return Err(format!(
                "rig_and_skin(action='extract_garment_shell') 'smooth_iterations' must be in 0..=4 (got {v})"
            )
            .into());
        }
        opts.smooth_iterations = v as usize;
    }
    let auto_transfer_weights = optional_bool(args, "auto_transfer_weights", true)?;
    let replace = optional_bool(args, "replace", true)?;
    let export_glb_path = optional_str(args, "export_glb_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let body_mesh = session.document.mesh().clone();
    let body_rev = session.active_content_revision();
    let body_skin = if auto_transfer_weights {
        if let Some(ref def) = session.character_skin {
            character_skin::validate(&body_mesh, body_rev, def)?;
            Some(def.clone())
        } else {
            None
        }
    } else {
        None
    };

    let shell = extract_garment_shell(&body_mesh, &face_ids, &opts)?;
    let shell_mesh_for_export = shell.mesh.clone();

    let mut transferred_skin: Option<character_skin::Definition> = None;
    if replace {
        let expected_revision = session.document.revision();
        let request_id = session.next_mcp_request_id("garment_shell");
        session
            .apply_or_prepare_commands_with_assets(
                request_id,
                expected_revision,
                vec![DocumentCommand::Operation {
                    operation: Operation::Game(GameOperation::LoadMesh {
                        mesh: Box::new(shell.mesh),
                        replace: true,
                        allow_self_intersections: false,
                    }),
                    output_prefix: None,
                }],
                false,
                ResponseDetail::Compact,
                |new_mesh, new_rev, assets| {
                    assets.lods.clear();
                    assets.colliders.clear();
                    assets.character_ragdoll = None;
                    if let Some(ref bskin) = body_skin {
                        let (skin_def, _report) = character_skin::transfer_skin_weights(
                            &body_mesh,
                            bskin,
                            new_mesh,
                            new_rev,
                            &character_skin::WeightTransferOptions::default(),
                        )?;
                        transferred_skin = Some(skin_def.clone());
                        assets.character_skin = Some(skin_def);
                    } else {
                        assets.character_skin = None;
                    }
                    Ok(())
                },
            )
            .map_err(crate::mcp::tools::sanitize_mcp_error)?;
    } else if let Some(ref bskin) = body_skin {
        let (skin_def, _report) = character_skin::transfer_skin_weights(
            &body_mesh,
            bskin,
            &shell_mesh_for_export,
            0,
            &character_skin::WeightTransferOptions::default(),
        )?;
        transferred_skin = Some(skin_def);
    }

    let weights_transferred = transferred_skin.is_some();
    let bones = transferred_skin.as_ref().map_or(0, |s| s.bones.len());

    let mut exported_skinned = false;
    let mut embedded_texture_count = 0usize;
    if let Some(ref out_path) = export_glb_path {
        let export_opts = export::Options {
            materials: session.materials.clone(),
            pivot: [0.0; 3],
        };
        let embedded_textures = filter_embedded_textures_for_mesh(
            &shell_mesh_for_export,
            &export_opts.materials,
            &session.embedded_textures,
        );
        embedded_texture_count = embedded_textures.len();
        let bytes = if let Some(ref skin_def) = transferred_skin {
            let skinned_try = character_skin::glb_with_textures(
                &shell_mesh_for_export,
                skin_def.binding.source_revision,
                skin_def,
                &export_opts,
                &embedded_textures,
            )
            .or_else(|_| {
                let mut bind_only = skin_def.clone();
                bind_only.clips.clear();
                character_skin::glb_with_textures(
                    &shell_mesh_for_export,
                    bind_only.binding.source_revision,
                    &bind_only,
                    &export_opts,
                    &embedded_textures,
                )
            });
            match skinned_try {
                Ok(b) => {
                    let _summary = character_skin::verify_skinned_glb(&b)
                        .map_err(|err| format!("garment skinned GLB verification failed: {err}"))?;
                    exported_skinned = true;
                    b
                }
                Err(_) => {
                    // Ultra-thin double-walled garment shells whose rim edges fall below glTF's
                    // 1e-3 minimum-edge f32 rounding bound on multi-bone weights fall back to
                    // exporting a verified static GLB while retaining transferred skin weights
                    // on the session (usable for MOLDPAK1 & posed preview).
                    export::glb_with_textures_named(
                        &shell_mesh_for_export,
                        &export_opts,
                        &embedded_textures,
                        "garment_shell",
                    )?
                }
            }
        } else {
            export::glb_with_textures_named(
                &shell_mesh_for_export,
                &export_opts,
                &embedded_textures,
                "garment_shell",
            )?
        };
        super::super::tools::write_bytes_atomic(Path::new(out_path), &bytes)?;
    }

    let mut out = json!({
        "status": "ok",
        "action": "extract_garment_shell",
        "source_face_count": shell.source_face_count,
        "vertex_count": shell.vertex_count,
        "triangle_count": shell.triangle_count,
        "ease": shell.ease,
        "thickness": shell.thickness,
        "weights_transferred": weights_transferred,
        "bones": bones,
    });
    if let (Some(out_path), Some(obj)) = (export_glb_path, out.as_object_mut()) {
        obj.insert("export_glb_path".into(), json!(out_path));
        obj.insert("exported_skinned".into(), json!(exported_skinned));
        obj.insert("embedded_textures".into(), json!(embedded_texture_count));
    }
    Ok(ToolSuccess::Json(out))
}

fn parse_sdf_nodes(raw: &Value) -> Result<Vec<SdfNode>> {
    let items = raw
        .as_array()
        .ok_or("rig_and_skin(action='sdf_sculpt') requires a non-empty 'nodes' array")?;
    if items.is_empty() {
        return Err(
            "rig_and_skin(action='sdf_sculpt') 'nodes' must contain at least 1 node".into(),
        );
    }
    let mut nodes = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("sdf_sculpt nodes[{idx}] must be an object"))?;
        let kind_str = require_str(obj, "kind")?;
        let kind = match kind_str {
            "sphere" => SdfPrimitiveKind::Sphere {
                center: parse_vec3_f64(obj, "center")?,
                radius: require_f64(obj, "radius")?,
            },
            "capsule" => {
                let start = parse_vec3_f64(obj, "start")?;
                let end = parse_vec3_f64(obj, "end")?;
                let fallback_r = optional_f64(obj, "radius")?;
                let radius_start = optional_f64(obj, "radius_start")?
                    .or(fallback_r)
                    .ok_or_else(|| {
                        format!(
                            "sdf_sculpt nodes[{idx}] capsule requires 'radius_start' (or 'radius')"
                        )
                    })?;
                let radius_end = optional_f64(obj, "radius_end")?
                    .or(fallback_r)
                    .unwrap_or(radius_start);
                SdfPrimitiveKind::Capsule {
                    start,
                    end,
                    radius_start,
                    radius_end,
                }
            }
            "ellipsoid" => SdfPrimitiveKind::Ellipsoid {
                center: parse_vec3_f64(obj, "center")?,
                radii: parse_vec3_f64(obj, "radii")?,
                rotation_deg: optional_vec3_f64(obj, "rotation_deg")?.unwrap_or([0.0; 3]),
            },
            "rounded_box" => SdfPrimitiveKind::RoundedBox {
                center: parse_vec3_f64(obj, "center")?,
                half_extents: parse_vec3_f64(obj, "half_extents")?,
                radius: optional_f64(obj, "radius")?.unwrap_or(0.0),
                rotation_deg: optional_vec3_f64(obj, "rotation_deg")?.unwrap_or([0.0; 3]),
            },
            "torus" => SdfPrimitiveKind::Torus {
                center: parse_vec3_f64(obj, "center")?,
                major_radius: require_f64(obj, "major_radius")?,
                minor_radius: require_f64(obj, "minor_radius")?,
                axis: optional_vec3_f64(obj, "axis")?.unwrap_or([0.0, 0.0, 1.0]),
            },
            other => {
                return Err(format!(
                    "sdf_sculpt nodes[{idx}] invalid kind {other:?}; expected \"sphere\", \"capsule\", \"ellipsoid\", \"rounded_box\", or \"torus\""
                )
                .into());
            }
        };
        let op = match optional_str(obj, "op")?.unwrap_or("smooth_union") {
            "smooth_union" => SdfBoolOp::SmoothUnion,
            "smooth_subtract" => SdfBoolOp::SmoothSubtract,
            "smooth_intersect" => SdfBoolOp::SmoothIntersect,
            other => {
                return Err(format!(
                    "sdf_sculpt nodes[{idx}] invalid op {other:?}; expected \"smooth_union\", \"smooth_subtract\", or \"smooth_intersect\""
                )
                .into());
            }
        };
        let blend_radius = optional_f64(obj, "blend_radius")?.unwrap_or(0.0);
        let mirror_x = optional_bool(obj, "mirror_x", false)?;
        let label = match optional_str(obj, "label")? {
            None => None,
            Some(raw_lbl) => {
                let trimmed = strip_dollar(raw_lbl.trim());
                if trimmed.is_empty() {
                    return Err(format!("sdf_sculpt nodes[{idx}].label must be non-empty").into());
                }
                Some(trimmed.to_owned())
            }
        };
        nodes.push(SdfNode {
            kind,
            op,
            blend_radius,
            mirror_x,
            label,
        });
    }
    Ok(nodes)
}

fn call_sdf_sculpt(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let raw_nodes = args
        .get("nodes")
        .ok_or("rig_and_skin(action='sdf_sculpt') requires 'nodes'")?;
    let nodes = parse_sdf_nodes(raw_nodes)?;

    let use_gpu = optional_bool(args, "use_gpu", false)?;
    let max_res = if use_gpu { 128 } else { 64 };
    let mut opts = SdfBlendOptions::default();
    if let Some(r) = optional_u32(args, "resolution")? {
        if !(12..=max_res).contains(&r) {
            return Err(format!(
                "rig_and_skin(action='sdf_sculpt') 'resolution' must be in 12..={max_res} (got {r})"
            )
            .into());
        }
        opts.resolution = r as usize;
    }
    if let Some(v) = optional_f64(args, "padding")? {
        opts.padding = v;
    }
    if let Some(v) = optional_u32(args, "smooth_iterations")? {
        if v > 8 {
            return Err(format!(
                "rig_and_skin(action='sdf_sculpt') 'smooth_iterations' must be in 0..=8 (got {v})"
            )
            .into());
        }
        opts.smooth_iterations = v as usize;
    }
    opts.project_to_surface = optional_bool(args, "project_to_surface", opts.project_to_surface)?;
    opts.ground_z = optional_bool(args, "ground_z", opts.ground_z)?;
    let auto_smooth_deg = parse_auto_smooth_deg(args, "sdf_sculpt")?;

    let mut res = if use_gpu {
        build_sdf_blend_mesh_gpu(&nodes, &opts)?
    } else {
        build_sdf_blend_mesh(&nodes, &opts)?
    };
    let executor = if use_gpu { "wgpu_compute" } else { "cpu" };
    apply_auto_smooth_in_place(&mut res.mesh, auto_smooth_deg)?;

    let mut commands = Vec::with_capacity(1 + res.node_labels.len());
    commands.push(DocumentCommand::Operation {
        operation: Operation::Game(GameOperation::LoadMesh {
            mesh: Box::new(res.mesh),
            replace: true,
            allow_self_intersections: false,
        }),
        output_prefix: None,
    });
    let mut labels_map = Map::new();
    for (lbl, faces) in &res.node_labels {
        if !faces.is_empty() {
            commands.push(DocumentCommand::SetSelection {
                name: lbl.clone(),
                selection: mesh_document::Selection::faces(faces.clone()),
            });
            labels_map.insert(format!("${lbl}"), json!(faces.len()));
        }
    }

    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("sdf_sculpt");
    session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            commands,
            false,
            ResponseDetail::Compact,
            |_mesh, _rev, assets| {
                assets.clear();
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "executor": executor,
        "action": "sdf_sculpt",
        "vertex_count": res.vertex_count,
        "triangle_count": res.triangle_count,
        "resolution": res.resolution,
        "grid_dims": res.grid_dims,
        "primitive_count": res.primitive_count,
        "auto_smooth_deg": auto_smooth_deg,
        "labels": Value::Object(labels_map),
    })))
}

fn sdf_node_aabb(node: &SdfNode) -> ([f64; 3], [f64; 3]) {
    let (lo, hi) = match node.kind {
        SdfPrimitiveKind::Sphere { center, radius } => (
            [center[0] - radius, center[1] - radius, center[2] - radius],
            [center[0] + radius, center[1] + radius, center[2] + radius],
        ),
        SdfPrimitiveKind::Capsule {
            start,
            end,
            radius_start,
            radius_end,
        } => {
            let r = radius_start.max(radius_end);
            (
                [
                    start[0].min(end[0]) - r,
                    start[1].min(end[1]) - r,
                    start[2].min(end[2]) - r,
                ],
                [
                    start[0].max(end[0]) + r,
                    start[1].max(end[1]) + r,
                    start[2].max(end[2]) + r,
                ],
            )
        }
        SdfPrimitiveKind::Ellipsoid { center, radii, .. } => {
            let r = radii[0].max(radii[1]).max(radii[2]);
            (
                [center[0] - r, center[1] - r, center[2] - r],
                [center[0] + r, center[1] + r, center[2] + r],
            )
        }
        SdfPrimitiveKind::RoundedBox {
            center,
            half_extents,
            ..
        } => {
            let r = (half_extents[0] * half_extents[0]
                + half_extents[1] * half_extents[1]
                + half_extents[2] * half_extents[2])
                .sqrt();
            (
                [center[0] - r, center[1] - r, center[2] - r],
                [center[0] + r, center[1] + r, center[2] + r],
            )
        }
        SdfPrimitiveKind::Torus {
            center,
            major_radius,
            minor_radius,
            ..
        } => {
            let r = major_radius + minor_radius;
            (
                [center[0] - r, center[1] - r, center[2] - r],
                [center[0] + r, center[1] + r, center[2] + r],
            )
        }
    };
    if node.mirror_x {
        (
            [lo[0].min(-hi[0]), lo[1], lo[2]],
            [hi[0].max(-lo[0]), hi[1], hi[2]],
        )
    } else {
        (lo, hi)
    }
}

fn sdf_node_center(node: &SdfNode) -> [f64; 3] {
    match node.kind {
        SdfPrimitiveKind::Sphere { center, .. }
        | SdfPrimitiveKind::Ellipsoid { center, .. }
        | SdfPrimitiveKind::RoundedBox { center, .. }
        | SdfPrimitiveKind::Torus { center, .. } => center,
        SdfPrimitiveKind::Capsule { start, end, .. } => [
            0.5 * (start[0] + end[0]),
            0.5 * (start[1] + end[1]),
            0.5 * (start[2] + end[2]),
        ],
    }
}

fn build_sdf_blend_mesh_gpu(
    nodes: &[SdfNode],
    opts: &SdfBlendOptions,
) -> Result<mesh_model::game::sdf_blend::SdfBlendResult> {
    use mesh_gpu::GpuContext;
    use mesh_gpu::sdf_compute::GpuSdfEvaluator;
    use mesh_model::{EdgeId, FaceId, FaceShading, PolyEdge, PolyFace, VertexId};

    if nodes.is_empty() {
        return Err("sdf_sculpt(use_gpu=true) requires at least 1 SDF node".into());
    }
    let ctx = GpuContext::new().map_err(|e| {
        format!("character_sculpt(action='sdf_sculpt', use_gpu=true) GPU unavailable: {e}")
    })?;

    let mut aabb_min = [f64::INFINITY; 3];
    let mut aabb_max = [f64::NEG_INFINITY; 3];
    let mut max_blend = 0.0_f64;
    for node in nodes {
        max_blend = max_blend.max(node.blend_radius.max(0.0));
        if node.op == SdfBoolOp::SmoothUnion {
            let (lo, hi) = sdf_node_aabb(node);
            for i in 0..3 {
                aabb_min[i] = aabb_min[i].min(lo[i]);
                aabb_max[i] = aabb_max[i].max(hi[i]);
            }
        }
    }
    if aabb_min.iter().any(|v| !v.is_finite()) || aabb_max.iter().any(|v| !v.is_finite()) {
        return Err("sdf_sculpt(use_gpu=true) produced empty or non-finite AABB".into());
    }

    let margin = opts.padding.max(0.0) + max_blend * 0.5;
    let lo = [
        aabb_min[0] - margin,
        aabb_min[1] - margin,
        aabb_min[2] - margin,
    ];
    let hi = [
        aabb_max[0] + margin,
        aabb_max[1] + margin,
        aabb_max[2] + margin,
    ];
    let extent = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let max_extent = extent[0].max(extent[1]).max(extent[2]);
    if !max_extent.is_finite() || max_extent <= 1e-9 {
        return Err("sdf_sculpt(use_gpu=true) bounding extent is degenerate".into());
    }

    let cell_size = max_extent / opts.resolution as f64;
    const BOUNDARY_CELLS: usize = 2;
    let cells_x = ((extent[0] / cell_size).ceil() as usize).max(1) + 2 * BOUNDARY_CELLS;
    let cells_y = ((extent[1] / cell_size).ceil() as usize).max(1) + 2 * BOUNDARY_CELLS;
    let cells_z = ((extent[2] / cell_size).ceil() as usize).max(1) + 2 * BOUNDARY_CELLS;
    let nx = (cells_x + 1).min(mesh_gpu::sdf_compute::MAX_SDF_GRID_DIM as usize);
    let ny = (cells_y + 1).min(mesh_gpu::sdf_compute::MAX_SDF_GRID_DIM as usize);
    let nz = (cells_z + 1).min(mesh_gpu::sdf_compute::MAX_SDF_GRID_DIM as usize);
    let origin = [
        (0.5 * (lo[0] + hi[0]) - 0.5 * ((nx - 1) as f64 * cell_size)) as f32,
        (0.5 * (lo[1] + hi[1]) - 0.5 * ((ny - 1) as f64 * cell_size)) as f32,
        (0.5 * (lo[2] + hi[2]) - 0.5 * ((nz - 1) as f64 * cell_size)) as f32,
    ];
    let step = cell_size as f32;
    let dims = [nx as u32, ny as u32, nz as u32];

    let evaluator = GpuSdfEvaluator::new(&ctx)
        .map_err(|e| format!("sdf_sculpt(use_gpu=true) GPU pipeline error: {e}"))?;
    let mut grid = evaluator
        .evaluate_nodes(&ctx, nodes, origin, step, dims)
        .map_err(|e| format!("sdf_sculpt(use_gpu=true) GPU SDF evaluation failed: {e}"))?;

    // Guarantee strictly positive exterior boundary so Marching Tetrahedra is closed & watertight.
    let boundary_min = (step * 0.25).max(1.0e-4);
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                if x == 0 || x + 1 == nx || y == 0 || y + 1 == ny || z == 0 || z + 1 == nz {
                    let idx = x + nx * (y + ny * z);
                    if grid.values[idx] < boundary_min {
                        grid.values[idx] = boundary_min;
                    }
                }
            }
        }
    }

    // Standard positively-oriented Kuhn 6-tetrahedron cube decomposition.
    const KUHN_TETS: [[usize; 4]; 6] = [
        [0, 1, 3, 7],
        [0, 1, 7, 5],
        [0, 2, 6, 7],
        [0, 2, 7, 3],
        [0, 4, 5, 7],
        [0, 4, 7, 6],
    ];
    fn tet_tris(mask: u8) -> &'static [[(usize, usize); 3]] {
        const EMPTY: &[[(usize, usize); 3]] = &[];
        const C01: &[[(usize, usize); 3]] = &[[(0, 1), (0, 2), (0, 3)]];
        const C02: &[[(usize, usize); 3]] = &[[(1, 0), (1, 3), (1, 2)]];
        const C03: &[[(usize, usize); 3]] = &[[(0, 2), (0, 3), (1, 3)], [(0, 2), (1, 3), (1, 2)]];
        const C04: &[[(usize, usize); 3]] = &[[(2, 0), (2, 1), (2, 3)]];
        const C05: &[[(usize, usize); 3]] = &[[(0, 3), (0, 1), (2, 1)], [(0, 3), (2, 1), (2, 3)]];
        const C06: &[[(usize, usize); 3]] = &[[(1, 0), (1, 3), (2, 3)], [(1, 0), (2, 3), (2, 0)]];
        const C07: &[[(usize, usize); 3]] = &[[(3, 0), (3, 1), (3, 2)]];
        const C08: &[[(usize, usize); 3]] = &[[(3, 0), (3, 2), (3, 1)]];
        const C09: &[[(usize, usize); 3]] = &[[(0, 1), (0, 2), (3, 2)], [(0, 1), (3, 2), (3, 1)]];
        const C10: &[[(usize, usize); 3]] = &[[(1, 2), (1, 0), (3, 0)], [(1, 2), (3, 0), (3, 2)]];
        const C11: &[[(usize, usize); 3]] = &[[(2, 0), (2, 3), (2, 1)]];
        const C12: &[[(usize, usize); 3]] = &[[(2, 0), (2, 1), (3, 1)], [(2, 0), (3, 1), (3, 0)]];
        const C13: &[[(usize, usize); 3]] = &[[(1, 0), (1, 2), (1, 3)]];
        const C14: &[[(usize, usize); 3]] = &[[(0, 1), (0, 3), (0, 2)]];
        match mask {
            1 => C01,
            2 => C02,
            3 => C03,
            4 => C04,
            5 => C05,
            6 => C06,
            7 => C07,
            8 => C08,
            9 => C09,
            10 => C10,
            11 => C11,
            12 => C12,
            13 => C13,
            14 => C14,
            _ => EMPTY,
        }
    }

    let mut edge_to_vid: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    let mut positions: Vec<[f64; 3]> = Vec::new();
    let mut tris: Vec<[usize; 3]> = Vec::new();

    let grid_pos = |ix: usize, iy: usize, iz: usize| -> [f64; 3] {
        [
            f64::from(grid.origin[0]) + ix as f64 * f64::from(grid.step),
            f64::from(grid.origin[1]) + iy as f64 * f64::from(grid.step),
            f64::from(grid.origin[2]) + iz as f64 * f64::from(grid.step),
        ]
    };

    for iz in 0..(nz - 1) {
        for iy in 0..(ny - 1) {
            for ix in 0..(nx - 1) {
                let mut c_idx = [0usize; 8];
                let mut c_val = [0.0_f64; 8];
                let mut c_pos = [[0.0_f64; 3]; 8];
                let mut has_neg = false;
                let mut has_pos = false;
                for c in 0..8 {
                    let dx = c & 1;
                    let dy = (c >> 1) & 1;
                    let dz = (c >> 2) & 1;
                    let gidx = (ix + dx) + nx * ((iy + dy) + ny * (iz + dz));
                    let v = f64::from(grid.values[gidx]);
                    c_idx[c] = gidx;
                    c_val[c] = v;
                    c_pos[c] = grid_pos(ix + dx, iy + dy, iz + dz);
                    if v < 0.0 {
                        has_neg = true;
                    } else {
                        has_pos = true;
                    }
                }
                if !has_neg || !has_pos {
                    continue;
                }
                for tet in KUHN_TETS {
                    let mut mask = 0u8;
                    for (k, &corner) in tet.iter().enumerate() {
                        if c_val[corner] < 0.0 {
                            mask |= 1u8 << k;
                        }
                    }
                    if mask == 0 || mask == 15 {
                        continue;
                    }
                    for &tri_edges in tet_tris(mask) {
                        let mut tri = [0usize; 3];
                        for (slot, &(ea, eb)) in tri_edges.iter().enumerate() {
                            let ca = tet[ea];
                            let cb = tet[eb];
                            let ia = c_idx[ca];
                            let ib = c_idx[cb];
                            let key = if ia < ib { (ia, ib) } else { (ib, ia) };
                            let vid = *edge_to_vid.entry(key).or_insert_with(|| {
                                let (va, vb, pa, pb) = if ia < ib {
                                    (c_val[ca], c_val[cb], c_pos[ca], c_pos[cb])
                                } else {
                                    (c_val[cb], c_val[ca], c_pos[cb], c_pos[ca])
                                };
                                let denom = vb - va;
                                let t = if denom.abs() > 1e-12 {
                                    (-va / denom).clamp(0.08, 0.92)
                                } else {
                                    0.5
                                };
                                let pos = [
                                    pa[0] + t * (pb[0] - pa[0]),
                                    pa[1] + t * (pb[1] - pa[1]),
                                    pa[2] + t * (pb[2] - pa[2]),
                                ];
                                let id = positions.len();
                                positions.push(pos);
                                id
                            });
                            tri[slot] = vid;
                        }
                        if tri[0] != tri[1] && tri[1] != tri[2] && tri[2] != tri[0] {
                            tris.push(tri);
                        }
                    }
                }
            }
        }
    }

    if tris.is_empty() || positions.is_empty() {
        return Err("sdf_sculpt(use_gpu=true) produced empty isosurface".into());
    }

    let raw_positions = positions.clone();

    // Optional Taubin smoothing (lambda = 0.42, mu = -0.43) with validation fallback.
    if opts.smooth_iterations > 0 {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); positions.len()];
        for &[a, b, c] in &tris {
            adj[a].push(b);
            adj[a].push(c);
            adj[b].push(a);
            adj[b].push(c);
            adj[c].push(a);
            adj[c].push(b);
        }
        for nbs in &mut adj {
            nbs.sort_unstable();
            nbs.dedup();
        }
        let mut scratch = positions.clone();
        for _ in 0..opts.smooth_iterations {
            for factor in [0.42_f64, -0.43_f64] {
                for (i, nbs) in adj.iter().enumerate() {
                    if nbs.is_empty() {
                        scratch[i] = positions[i];
                        continue;
                    }
                    let mut avg = [0.0_f64; 3];
                    for &nb in nbs {
                        avg[0] += positions[nb][0];
                        avg[1] += positions[nb][1];
                        avg[2] += positions[nb][2];
                    }
                    let inv = 1.0 / nbs.len() as f64;
                    scratch[i] = [
                        positions[i][0] + factor * (avg[0] * inv - positions[i][0]),
                        positions[i][1] + factor * (avg[1] * inv - positions[i][1]),
                        positions[i][2] + factor * (avg[2] * inv - positions[i][2]),
                    ];
                }
                positions.copy_from_slice(&scratch);
            }
        }
    }

    let build_candidate_mesh = |pts_in: &[[f64; 3]],
                                tris_in: &[[usize; 3]],
                                ground_z: bool|
     -> (PolyMesh, BTreeMap<String, Vec<FaceId>>) {
        let mut pts = pts_in.to_vec();
        if ground_z {
            let min_z = pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
            if min_z.is_finite() {
                for p in &mut pts {
                    p[2] -= min_z;
                }
            }
        }
        let mut oriented = tris_in.to_vec();
        let signed_vol6: f64 = oriented
            .iter()
            .map(|&[a, b, c]| {
                let pa = pts[a];
                let pb = pts[b];
                let pc = pts[c];
                pa[0] * (pb[1] * pc[2] - pb[2] * pc[1])
                    + pa[1] * (pb[2] * pc[0] - pb[0] * pc[2])
                    + pa[2] * (pb[0] * pc[1] - pb[1] * pc[0])
            })
            .sum();
        if signed_vol6 < 0.0 {
            for tri in &mut oriented {
                tri.swap(1, 2);
            }
        }
        let mut pmin = [f64::INFINITY; 3];
        let mut pmax = [f64::NEG_INFINITY; 3];
        for p in &pts {
            for k in 0..3 {
                pmin[k] = pmin[k].min(p[k]);
                pmax[k] = pmax[k].max(p[k]);
            }
        }
        let span = [
            (pmax[0] - pmin[0]).max(1e-6),
            (pmax[1] - pmin[1]).max(1e-6),
            (pmax[2] - pmin[2]).max(1e-6),
        ];

        let mut mesh = PolyMesh::default();
        let mut next_id = 1u64;
        let mut vids = Vec::with_capacity(pts.len());
        for pos in &pts {
            let vid = VertexId(next_id);
            next_id += 1;
            mesh.vertices
                .insert(vid, [pos[0] as f32, pos[1] as f32, pos[2] as f32]);
            vids.push(vid);
        }
        let labeled_nodes: Vec<(&str, [f64; 3], bool)> = nodes
            .iter()
            .filter_map(|n| {
                n.label
                    .as_deref()
                    .map(|lbl| (lbl, sdf_node_center(n), n.mirror_x))
            })
            .collect();
        let mut node_labels: BTreeMap<String, Vec<FaceId>> = BTreeMap::new();
        let mut edge_set: BTreeSet<(VertexId, VertexId)> = BTreeSet::new();
        for &[a, b, c] in &oriented {
            let pa = pts[a];
            let pb = pts[b];
            let pc = pts[c];
            let ab = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            let ac = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
            let ax = (ab[1] * ac[2] - ab[2] * ac[1]).abs();
            let ay = (ab[2] * ac[0] - ab[0] * ac[2]).abs();
            let az = (ab[0] * ac[1] - ab[1] * ac[0]).abs();
            let project_uv = |p: [f64; 3]| -> [f32; 2] {
                let (u, v) = if az >= ax && az >= ay {
                    ((p[0] - pmin[0]) / span[0], (p[1] - pmin[1]) / span[1])
                } else if ay >= ax {
                    ((p[0] - pmin[0]) / span[0], (p[2] - pmin[2]) / span[2])
                } else {
                    ((p[1] - pmin[1]) / span[1], (p[2] - pmin[2]) / span[2])
                };
                [u as f32, v as f32]
            };
            let va = vids[a];
            let vb = vids[b];
            let vc = vids[c];
            for (u, v) in [(va, vb), (vb, vc), (vc, va)] {
                edge_set.insert(if u < v { (u, v) } else { (v, u) });
            }
            let fid = FaceId(next_id);
            next_id += 1;
            mesh.faces.insert(
                fid,
                PolyFace {
                    quad_diagonal: None,
                    shading: FaceShading::Flat,
                    vertices: vec![va, vb, vc],
                    corner_uvs: vec![project_uv(pa), project_uv(pb), project_uv(pc)],
                    material: 0,
                    hole_starts: Vec::new(),
                    hole_names: Vec::new(),
                },
            );
            if !labeled_nodes.is_empty() {
                let centroid = [
                    (pa[0] + pb[0] + pc[0]) / 3.0,
                    (pa[1] + pb[1] + pc[1]) / 3.0,
                    (pa[2] + pb[2] + pc[2]) / 3.0,
                ];
                let mut best_lbl = labeled_nodes[0].0;
                let mut best_d2 = f64::INFINITY;
                for &(lbl, ctr, mir) in &labeled_nodes {
                    let d2 = (centroid[0] - ctr[0]).powi(2)
                        + (centroid[1] - ctr[1]).powi(2)
                        + (centroid[2] - ctr[2]).powi(2);
                    if d2 < best_d2 {
                        best_d2 = d2;
                        best_lbl = lbl;
                    }
                    if mir {
                        let md2 = (centroid[0] + ctr[0]).powi(2)
                            + (centroid[1] - ctr[1]).powi(2)
                            + (centroid[2] - ctr[2]).powi(2);
                        if md2 < best_d2 {
                            best_d2 = md2;
                            best_lbl = lbl;
                        }
                    }
                }
                node_labels
                    .entry(best_lbl.to_owned())
                    .or_default()
                    .push(fid);
            }
        }
        for (u, v) in edge_set {
            let eid = EdgeId(next_id);
            next_id += 1;
            mesh.edges.insert(
                eid,
                PolyEdge {
                    vertices: [u, v],
                    seam: false,
                    crease: 0.0,
                },
            );
        }
        mesh.next_id = next_id;
        (mesh, node_labels)
    };

    let (mut mesh, mut node_labels) = build_candidate_mesh(&positions, &tris, opts.ground_z);
    if mesh_model::validate(&mesh).is_err() && opts.smooth_iterations > 0 {
        let fallback = build_candidate_mesh(&raw_positions, &tris, opts.ground_z);
        mesh = fallback.0;
        node_labels = fallback.1;
    }

    mesh_model::validate(&mesh)
        .map_err(|e| format!("sdf_sculpt(use_gpu=true) extracted mesh failed validation: {e}"))?;

    Ok(mesh_model::game::sdf_blend::SdfBlendResult {
        vertex_count: mesh.vertices.len(),
        triangle_count: mesh.faces.len(),
        mesh,
        resolution: opts.resolution,
        grid_dims: [nx, ny, nz],
        primitive_count: nodes.len(),
        node_labels,
    })
}

fn call_add_socket(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    character_skin::validate(mesh, rev, def)?;

    let socket_name = require_str(args, "socket_name")?.trim().to_owned();
    if socket_name.is_empty()
        || socket_name.chars().count() > 128
        || socket_name.chars().any(char::is_control)
    {
        return Err(
            "rig_and_skin(action='add_socket') 'socket_name' must be 1..=128 non-control characters"
                .into(),
        );
    }
    let bone_name = require_str(args, "bone_name")?.trim().to_owned();
    let bone_index = def
        .bones
        .iter()
        .position(|b| b.name == bone_name)
        .ok_or_else(|| {
            let known: Vec<&str> = def.bones.iter().map(|b| b.name.as_str()).collect();
            format!(
                "rig_and_skin(action='add_socket') unknown bone_name {bone_name:?} (known bones: {known:?})"
            )
        })?;

    let local_t_opt = optional_vec3_f64(args, "local_translation")?;
    let world_p_opt = optional_vec3_f64(args, "world_position")?;
    if local_t_opt.is_some() && world_p_opt.is_some() {
        return Err(
            "rig_and_skin(action='add_socket') accepts either 'local_translation' or 'world_position', not both"
                .into(),
        );
    }

    let local_translation = if let Some(lt) = local_t_opt {
        to_f32_vec3(lt, "socket local_translation")?
    } else if let Some(wp) = world_p_opt {
        let world_frames = bone_world_frames(&def.bones);
        world_point_to_bone_local(&world_frames[bone_index], wp)?
    } else {
        [0.0, 0.0, 0.0]
    };

    let local_rotation_quat = match args.get("local_rotation_quat") {
        None | Some(Value::Null) => [0.0_f32, 0.0, 0.0, 1.0],
        Some(v) => {
            let q: [f64; 4] = serde_json::from_value(v.clone()).map_err(|e| {
                format!("rig_and_skin(action='add_socket') 'local_rotation_quat' must be [x, y, z, w]: {e}")
            })?;
            if q.iter().any(|c| !c.is_finite()) {
                return Err(
                    "rig_and_skin(action='add_socket') 'local_rotation_quat' must contain finite numbers"
                        .into(),
                );
            }
            let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
            if len <= 1e-12 {
                return Err(
                    "rig_and_skin(action='add_socket') 'local_rotation_quat' must be nonzero"
                        .into(),
                );
            }
            [
                (q[0] / len) as f32,
                (q[1] / len) as f32,
                (q[2] / len) as f32,
                (q[3] / len) as f32,
            ]
        }
    };

    let socket = PackSocket {
        name: socket_name.clone(),
        bone_index: bone_index as u32,
        bone_name: bone_name.clone(),
        local_translation,
        local_rotation_quat,
    };

    let socket_name_for_update = socket_name.clone();
    session.commit_game_assets_update(|assets, _| {
        if let Some(existing) = assets
            .character_sockets
            .iter_mut()
            .find(|s| s.name == socket_name_for_update)
        {
            *existing = socket;
        } else {
            assets.character_sockets.push(socket);
        }
        assets.character_sockets.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(())
    })?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "add_socket",
        "socket_name": socket_name,
        "bone_index": bone_index,
        "bone_name": bone_name,
        "local_translation": local_translation,
        "local_rotation_quat": local_rotation_quat,
        "total_sockets": session.character_sockets.len(),
    })))
}

fn call_export_skinned_moldpack(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let path = require_str(args, "path")?.trim().to_owned();
    if path.is_empty() {
        return Err(
            "rig_and_skin(action='export_skinned_moldpack') 'path' must be non-empty".into(),
        );
    }
    let asset_name = optional_str(args, "asset_name")?.unwrap_or("character");
    if asset_name.is_empty()
        || asset_name.chars().count() > 128
        || asset_name.chars().any(char::is_control)
    {
        return Err(
            "rig_and_skin(action='export_skinned_moldpack') 'asset_name' must be 1..=128 non-control characters"
                .into(),
        );
    }
    let include_ragdoll = optional_bool(args, "include_ragdoll", true)?;
    let include_sockets = optional_bool(args, "include_sockets", true)?;
    let indexed = optional_bool(args, "indexed", true)?;

    let def = active_skin(session)?.clone();
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    character_skin::validate(mesh, rev, &def)?;

    let ragdoll_capsules: Vec<PackRagdollCapsule> = if include_ragdoll {
        let spec = if let Some(ref existing) = session.character_ragdoll
            && existing
                .capsules
                .iter()
                .all(|c| c.bone_index < def.bones.len())
        {
            existing.clone()
        } else {
            let fitted = character_skin::fit_ragdoll_capsules(
                mesh,
                &def,
                &character_skin::RagdollOptions::default(),
            )?;
            let fitted_for_store = fitted.clone();
            session.commit_game_assets_update(|assets, _| {
                assets.character_ragdoll = Some(fitted_for_store);
                Ok(())
            })?;
            fitted
        };
        spec.capsules
            .iter()
            .map(PackRagdollCapsule::from_bone_capsule)
            .collect()
    } else {
        Vec::new()
    };

    let mut sockets: Vec<PackSocket> = if include_sockets {
        session.character_sockets.clone()
    } else {
        Vec::new()
    };
    sockets.sort_by(|a, b| a.name.cmp(&b.name));

    let cur_rev = session.active_content_revision();
    let lod_entries: Vec<(usize, PolyMesh, f32, f32)> = session
        .lods
        .iter()
        .filter(|lod| lod.source_revision == cur_rev)
        .map(|lod| {
            (
                lod.level,
                lod.mesh.clone(),
                lod.max_distance_error,
                lod.max_normal_error_deg,
            )
        })
        .collect();
    let collider_entries: Vec<(String, String, PolyMesh)> = session
        .colliders
        .iter()
        .filter(|col| col.source_revision == cur_rev)
        .map(|col| (col.name.clone(), col.kind.clone(), col.mesh.clone()))
        .collect();

    let mut asset = session.with_validated_mesh_reuse(|| {
        Ok(pack_asset_from_mesh(
            asset_name,
            session.document.mesh(),
            &lod_entries,
            &collider_entries,
            &session.materials,
            &session.embedded_textures,
            Some(&def),
        )?)
    })?;

    let ragdoll_count = ragdoll_capsules.len();
    let socket_count = sockets.len();
    if let Some(pack_skin) = asset.skin.as_mut() {
        pack_skin.ragdoll_capsules = ragdoll_capsules;
        pack_skin.sockets = sockets;
    }

    let pack = MoldPack {
        assets: vec![asset],
        scenes: Vec::new(),
    };
    let bytes = if indexed {
        pack.to_bytes()?
    } else {
        pack.to_bytes_unindexed()?
    };

    let hdr = if indexed {
        MoldPack::inspect_index(&bytes)?.header
    } else {
        MoldPack::verify_checksum(&bytes)?
    };
    let verified = MoldPack::from_bytes(&bytes)?;
    if verified.assets.len() != 1 {
        return Err("exported skinned MOLDPAK1 verification failed: unexpected asset count".into());
    }

    super::super::tools::write_bytes_atomic(Path::new(&path), &bytes)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "export_skinned_moldpack",
        "path": path,
        "asset_name": asset_name,
        "bytes": bytes.len(),
        "flags": hdr.flags,
        "indexed": (hdr.flags & MOLDPAK_FLAG_INDEXED) != 0,
        "extended_skin": (hdr.flags & MOLDPAK_FLAG_EXTENDED_SKIN) != 0,
        "bones": def.bones.len(),
        "morph_targets": def.morph_targets.len(),
        "clips": def.clips.len(),
        "ragdoll_capsules": ragdoll_count,
        "sockets": socket_count,
        "content_hash": format!("{:016x}", hdr.content_hash),
    })))
}

fn glb_has_double_sided_mask_material(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[0..4] != b"glTF" {
        return false;
    }
    let total_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    if total_len < 12 || total_len > bytes.len() {
        return false;
    }
    let mut offset = 12usize;
    while offset + 8 <= total_len {
        let chunk_len = u32::from_le_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]) as usize;
        let chunk_type = u32::from_le_bytes([
            bytes[offset + 4],
            bytes[offset + 5],
            bytes[offset + 6],
            bytes[offset + 7],
        ]);
        let data_start = offset + 8;
        let Some(data_end) = data_start.checked_add(chunk_len) else {
            return false;
        };
        if data_end > total_len {
            return false;
        }
        if chunk_type == 0x4E4F_534A {
            let Ok(doc) = serde_json::from_slice::<Value>(&bytes[data_start..data_end]) else {
                return false;
            };
            return doc
                .get("materials")
                .and_then(Value::as_array)
                .is_some_and(|mats| {
                    mats.iter().any(|mat| {
                        mat.get("alphaMode").and_then(Value::as_str) == Some("MASK")
                            && mat.get("doubleSided").and_then(Value::as_bool) == Some(true)
                    })
                });
        }
        offset = data_end;
    }
    false
}

fn remap_face_selections_after_retopo(
    old_mesh: &PolyMesh,
    new_mesh: &PolyMesh,
    old_selections: &BTreeMap<String, mesh_document::Selection>,
) -> Result<Vec<DocumentCommand>> {
    let old_face_sels: Vec<(String, BTreeSet<FaceId>)> = old_selections
        .iter()
        .filter_map(|(name, sel)| {
            let faces: BTreeSet<FaceId> = sel
                .entities
                .iter()
                .filter_map(|e| match e {
                    mesh_document::EntityRef::Face(fid) => Some(*fid),
                    _ => None,
                })
                .collect();
            if !faces.is_empty() && faces.len() == sel.entities.len() {
                Some((name.clone(), faces))
            } else {
                None
            }
        })
        .collect();
    if old_face_sels.is_empty() || new_mesh.faces.is_empty() {
        return Ok(Vec::new());
    }

    let index = mesh_model::spatial::SpatialIndex::new(old_mesh)?;
    let old_tri = mesh_model::triangulate(old_mesh)?;
    let mut new_fids = Vec::with_capacity(new_mesh.faces.len());
    let mut centroids = Vec::with_capacity(new_mesh.faces.len());
    for (&fid, face) in &new_mesh.faces {
        let mut sum = [0.0_f64; 3];
        let mut count = 0.0_f64;
        for vid in &face.vertices {
            if let Some(pos) = new_mesh.vertices.get(vid) {
                sum[0] += f64::from(pos[0]);
                sum[1] += f64::from(pos[1]);
                sum[2] += f64::from(pos[2]);
                count += 1.0;
            }
        }
        let inv = if count > 0.0 { 1.0 / count } else { 0.0 };
        new_fids.push(fid);
        centroids.push([sum[0] * inv, sum[1] * inv, sum[2] * inv]);
    }
    let hits = index.nearest_batch(&centroids)?;
    let mut mapped_old_fids: Vec<(FaceId, FaceId)> = Vec::with_capacity(new_fids.len());
    for (new_fid, hit_opt) in new_fids.into_iter().zip(hits) {
        if let Some(hit) = hit_opt
            && let Some(&old_fid) = old_tri.triangle_faces.get(hit.triangle)
        {
            mapped_old_fids.push((new_fid, old_fid));
        }
    }

    let mut commands = Vec::new();
    for (name, old_set) in old_face_sels {
        let remapped: Vec<FaceId> = mapped_old_fids
            .iter()
            .filter_map(|&(new_fid, old_fid)| old_set.contains(&old_fid).then_some(new_fid))
            .collect();
        if !remapped.is_empty() {
            commands.push(DocumentCommand::SetSelection {
                name,
                selection: mesh_document::Selection::faces(remapped),
            });
        }
    }
    Ok(commands)
}

fn call_quad_retopo(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    if session.document.mesh().vertices.is_empty() || session.document.mesh().faces.is_empty() {
        return Err(
            "rig_and_skin(action='quad_retopo') requires a non-empty active mesh; build or import geometry first"
                .into(),
        );
    }

    let mut opts = QuadRetopoOptions::default();
    if let Some(v) = optional_f64(args, "max_dihedral_deg")? {
        if !(1.0..=85.0).contains(&v) {
            return Err(format!(
                "rig_and_skin(action='quad_retopo') 'max_dihedral_deg' must be in 1.0..=85.0 (got {v})"
            )
            .into());
        }
        opts.max_dihedral_deg = v;
    }
    if let Some(v) = optional_f64(args, "planarity_flatten")? {
        if !(0.0..=1.0).contains(&v) {
            return Err(format!(
                "rig_and_skin(action='quad_retopo') 'planarity_flatten' must be in 0.0..=1.0 (got {v})"
            )
            .into());
        }
        opts.planarity_flatten = v;
    }
    opts.preserve_symmetry_x =
        optional_bool(args, "preserve_symmetry_x", opts.preserve_symmetry_x)?;
    if let Some(v) = optional_u32(args, "smooth_iterations")? {
        if v > 4 {
            return Err(format!(
                "rig_and_skin(action='quad_retopo') 'smooth_iterations' must be in 0..=4 (got {v})"
            )
            .into());
        }
        opts.smooth_iterations = v as usize;
    }
    let auto_retransfer = optional_bool(args, "auto_retransfer", true)?;

    let old_mesh = session.document.mesh().clone();
    let old_rev = session.active_content_revision();
    let old_selections = session.document.content().selections.clone();
    let old_skin = if auto_retransfer {
        session
            .character_skin
            .as_ref()
            .filter(|def| character_skin::validate(&old_mesh, old_rev, def).is_ok())
            .cloned()
    } else {
        None
    };

    let res = quad_retopo_mesh(&old_mesh, &opts)?;
    let remapped_sels = remap_face_selections_after_retopo(&old_mesh, &res.mesh, &old_selections)?;

    let mut commands = Vec::with_capacity(1 + remapped_sels.len());
    commands.push(DocumentCommand::Operation {
        operation: Operation::Game(GameOperation::LoadMesh {
            mesh: Box::new(res.mesh),
            replace: true,
            allow_self_intersections: false,
        }),
        output_prefix: None,
    });
    commands.extend(remapped_sels);

    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("quad_retopo");
    let mut weights_retransferred = false;
    let mut bones = 0usize;
    session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            commands,
            false,
            ResponseDetail::Compact,
            |new_mesh, new_rev, assets| {
                assets.lods.clear();
                assets.colliders.clear();
                assets.character_ragdoll = None;
                if let Some(ref src_skin) = old_skin {
                    let (transferred_def, _report) = character_skin::transfer_skin_weights(
                        &old_mesh,
                        src_skin,
                        new_mesh,
                        new_rev,
                        &character_skin::WeightTransferOptions::default(),
                    )?;
                    bones = transferred_def.bones.len();
                    weights_retransferred = true;
                    assets.character_skin = Some(transferred_def);
                } else {
                    assets.character_skin = None;
                }
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "quad_retopo",
        "input_faces": res.input_faces,
        "output_faces": res.output_faces,
        "quad_count": res.quad_count,
        "triangle_count": res.triangle_count,
        "quad_ratio": res.quad_ratio,
        "mean_quad_quality": res.mean_quad_quality,
        "weights_retransferred": weights_retransferred,
        "bones": bones,
    })))
}

fn load_compose_attachment(idx: usize, item: &Value) -> Result<CharacterPartInput> {
    let obj = item
        .as_object()
        .ok_or_else(|| format!("compose_character attachments[{idx}] must be an object"))?;
    for key in obj.keys() {
        if !matches!(
            key.as_str(),
            "name" | "glb_path" | "rigid_bone_name" | "allow_self_intersections"
        ) {
            return Err(format!(
                "compose_character attachments[{idx}] contains unknown field {key:?}"
            )
            .into());
        }
    }
    let name = require_str(obj, "name")?.trim().to_owned();
    if name.is_empty() || name.chars().count() > 128 || name.chars().any(char::is_control) {
        return Err(format!(
            "compose_character attachments[{idx}].name must be 1..=128 non-control characters"
        )
        .into());
    }
    let glb_path = require_str(obj, "glb_path")?.trim();
    if glb_path.is_empty() {
        return Err(
            format!("compose_character attachments[{idx}].glb_path must be non-empty").into(),
        );
    }
    let rigid_bone_name = optional_str(obj, "rigid_bone_name")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let explicit_allow = match obj.get("allow_self_intersections") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_bool().ok_or_else(|| {
            format!(
                "compose_character attachments[{idx}].allow_self_intersections must be a boolean"
            )
        })?),
    };

    let bytes = std::fs::read(glb_path).map_err(|e| {
        format!(
            "rig_and_skin(action='compose_character') failed to read attachment {name:?} ({glb_path:?}): {e}"
        )
    })?;
    let auto_mask_allow = glb_has_double_sided_mask_material(&bytes);
    let allow_self_intersections = explicit_allow.unwrap_or(false) || auto_mask_allow;
    let import_opts = ImportOptions {
        allow_self_intersections,
        ..ImportOptions::default()
    };
    let imported = import_glb(&bytes, &import_opts)?;

    let (skin, rigid_bone) = if let Some(bone_name) = rigid_bone_name {
        (None, Some(bone_name))
    } else {
        let att_skin = imported.skin.ok_or_else(|| {
            format!(
                "compose_character attachment {name:?} ({glb_path:?}) has no embedded skeletal skin; provide 'rigid_bone_name' for rigid attachment"
            )
        })?;
        (Some(att_skin), None)
    };

    Ok(CharacterPartInput {
        name,
        mesh: imported.mesh,
        skin,
        rigid_bone_name: rigid_bone,
        materials: imported.materials,
        embedded_textures: imported.embedded_textures,
        allow_self_intersections,
    })
}

fn call_compose_character(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;

    let body_glb_path = optional_str(args, "body_glb_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let raw_attachments = args.get("attachments").and_then(Value::as_array).ok_or(
        "rig_and_skin(action='compose_character') requires a non-empty 'attachments' array",
    )?;
    if raw_attachments.is_empty() {
        return Err(
            "rig_and_skin(action='compose_character') 'attachments' must contain at least 1 item"
                .into(),
        );
    }

    let asset_name = optional_str(args, "asset_name")?.unwrap_or("composed_character");
    if asset_name.is_empty()
        || asset_name.chars().count() > 128
        || asset_name.chars().any(char::is_control)
    {
        return Err(
            "rig_and_skin(action='compose_character') 'asset_name' must be 1..=128 non-control characters"
                .into(),
        );
    }
    let atlas_opaque_materials = optional_bool(args, "atlas_opaque_materials", true)?;
    let atlas_resolution = optional_u32(args, "atlas_resolution")?.unwrap_or(512);
    if !(128..=2048).contains(&atlas_resolution) {
        return Err(format!(
            "rig_and_skin(action='compose_character') 'atlas_resolution' must be in 128..=2048 (got {atlas_resolution})"
        )
        .into());
    }
    let include_ragdoll = optional_bool(args, "include_ragdoll", true)?;
    let include_sockets = optional_bool(args, "include_sockets", true)?;
    let export_glb_path = optional_str(args, "export_glb_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let export_moldpack_path = optional_str(args, "export_moldpack_path")?
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let (body_part, sockets) = if let Some(ref body_path) = body_glb_path {
        let body_bytes = std::fs::read(body_path).map_err(|e| {
            format!(
                "rig_and_skin(action='compose_character') failed to read body_glb_path {body_path:?}: {e}"
            )
        })?;
        let allow_self = glb_has_double_sided_mask_material(&body_bytes);
        let body_import = import_glb(
            &body_bytes,
            &ImportOptions {
                allow_self_intersections: allow_self,
                ..ImportOptions::default()
            },
        )?;
        let body_skin = body_import.skin.ok_or_else(|| {
            format!("body GLB {body_path:?} does not contain a skeletal skin definition")
        })?;
        (
            CharacterPartInput {
                name: "body".to_owned(),
                mesh: body_import.mesh,
                skin: Some(body_skin),
                rigid_bone_name: None,
                materials: body_import.materials,
                embedded_textures: body_import.embedded_textures,
                allow_self_intersections: allow_self,
            },
            Vec::new(),
        )
    } else {
        let active_mesh = session.document.mesh();
        if active_mesh.vertices.is_empty() || active_mesh.faces.is_empty() {
            return Err(
                "rig_and_skin(action='compose_character') without 'body_glb_path' requires a non-empty active body mesh"
                    .into(),
            );
        }
        let active_def = active_skin(session)?;
        let active_rev = session.active_content_revision();
        character_skin::validate(active_mesh, active_rev, active_def)?;
        let mut session_sockets = if include_sockets {
            session.character_sockets.clone()
        } else {
            Vec::new()
        };
        session_sockets.sort_by(|a, b| a.name.cmp(&b.name));
        (
            CharacterPartInput {
                name: "body".to_owned(),
                mesh: active_mesh.clone(),
                skin: Some(active_def.clone()),
                rigid_bone_name: None,
                materials: session.materials.clone(),
                embedded_textures: session.embedded_textures.clone(),
                allow_self_intersections: false,
            },
            session_sockets,
        )
    };

    let mut att_parts = Vec::with_capacity(raw_attachments.len());
    for (idx, item) in raw_attachments.iter().enumerate() {
        att_parts.push(load_compose_attachment(idx, item)?);
    }

    let opts = ComposeCharacterOptions {
        name: asset_name.to_owned(),
        atlas_opaque_materials,
        atlas_resolution,
        include_ragdoll,
        sockets,
    };
    let res = compose_skinned_character(&body_part, &att_parts, &opts)?;

    if let Some(ref glb_path) = export_glb_path {
        if !res.allow_self_intersections {
            let _summary = character_skin::verify_skinned_glb(&res.glb_bytes)
                .map_err(|err| format!("composed skinned GLB verification failed: {err}"))?;
        } else if res.glb_bytes.len() < 20 || &res.glb_bytes[0..4] != b"glTF" {
            return Err("composed skinned GLB missing valid glTF header".into());
        } else {
            let _summary = character_skin::verify_skinned_glb(&res.glb_bytes)
                .map_err(|err| format!("composed skinned GLB verification failed: {err}"))?;
        }
        super::super::tools::write_bytes_atomic(Path::new(glb_path), &res.glb_bytes)?;
    }

    let glb_bytes_len = res.glb_bytes.len();
    let bones_len = res.skin.bones.len();
    let morph_targets_len = res.skin.morph_targets.len();
    let clips_len = res.skin.clips.len();
    let embedded_textures_len = res.embedded_textures.len();

    let mut moldpack_bytes_len = 0usize;
    let mut moldpack_flags = 0u32;
    if let Some(ref pack_path) = export_moldpack_path {
        let pack = MoldPack {
            assets: vec![res.pack_asset],
            scenes: Vec::new(),
        };
        let pack_bytes = pack.to_bytes()?;
        let index = MoldPack::inspect_index(&pack_bytes)?;
        moldpack_bytes_len = pack_bytes.len();
        moldpack_flags = index.header.flags;
        super::super::tools::write_bytes_atomic(Path::new(pack_path), &pack_bytes)?;
    }

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "compose_character",
        "asset_name": res.name,
        "part_count": res.part_count,
        "total_vertices": res.total_vertices,
        "total_triangles": res.total_triangles,
        "draw_calls": res.draw_calls,
        "opaque_slots": res.opaque_slots,
        "alpha_mask_slots": res.alpha_mask_slots,
        "bones": bones_len,
        "morph_targets": morph_targets_len,
        "clips": clips_len,
        "embedded_textures": embedded_textures_len,
        "export_glb_path": export_glb_path,
        "export_moldpack_path": export_moldpack_path,
        "glb_bytes": glb_bytes_len,
        "moldpack_bytes": moldpack_bytes_len,
        "moldpack_flags": moldpack_flags,
    })))
}

fn call_bake_spring_chain(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    character_skin::validate(mesh, rev, def)?;

    let clip_name = require_str(args, "clip_name")?.trim().to_owned();
    if clip_name.is_empty() {
        return Err(
            "rig_and_skin(action='bake_spring_chain') 'clip_name' must be non-empty".into(),
        );
    }
    let src_clip = def
        .clips
        .iter()
        .find(|c| c.name == clip_name)
        .ok_or_else(|| {
            format!("rig_and_skin(action='bake_spring_chain') unknown clip {clip_name:?}")
        })?;

    let raw_bone_names = args
        .get("bone_names")
        .ok_or("rig_and_skin(action='bake_spring_chain') requires 'bone_names'")?;
    let bone_names: Vec<String> = serde_json::from_value(raw_bone_names.clone()).map_err(|e| {
        format!(
            "rig_and_skin(action='bake_spring_chain') 'bone_names' must be an array of strings: {e}"
        )
    })?;
    if bone_names.is_empty() || bone_names.iter().any(|b| b.trim().is_empty()) {
        return Err(
            "rig_and_skin(action='bake_spring_chain') 'bone_names' must be a non-empty array of non-empty bone names"
                .into(),
        );
    }
    let bone_names: Vec<String> = bone_names
        .into_iter()
        .map(|b| b.trim().to_owned())
        .collect();

    let spring_name = optional_str(args, "spring_name")?
        .unwrap_or("spring_chain")
        .trim()
        .to_owned();
    if spring_name.is_empty()
        || spring_name.chars().count() > 128
        || spring_name.chars().any(char::is_control)
    {
        return Err(
            "rig_and_skin(action='bake_spring_chain') 'spring_name' must be 1..=128 non-control characters"
                .into(),
        );
    }

    let target_clip_name = match optional_str(args, "output_clip_name")? {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty()
                || trimmed.chars().count() > 128
                || trimmed.chars().any(char::is_control)
            {
                return Err(
                    "rig_and_skin(action='bake_spring_chain') 'output_clip_name' must be 1..=128 non-control characters"
                        .into(),
                );
            }
            trimmed.to_owned()
        }
        None => clip_name.clone(),
    };

    let defaults = character_skin::SpringChainConfig::default();
    let stiffness = match optional_f64(args, "stiffness")? {
        Some(v) => {
            if v <= 0.0 || !(v as f32).is_finite() {
                return Err(format!(
                    "rig_and_skin(action='bake_spring_chain') 'stiffness' must be finite and > 0 (got {v})"
                )
                .into());
            }
            v as f32
        }
        None => defaults.stiffness,
    };
    let damping = match optional_f64(args, "damping")? {
        Some(v) => {
            if !(0.0..=1.0).contains(&v) {
                return Err(format!(
                    "rig_and_skin(action='bake_spring_chain') 'damping' must be in 0.0..=1.0 (got {v})"
                )
                .into());
            }
            v as f32
        }
        None => defaults.damping,
    };
    let gravity = match optional_vec3_f64(args, "gravity")? {
        Some(g) => to_f32_vec3(g, "bake_spring_chain gravity")?,
        None => defaults.gravity,
    };
    let wind = match optional_vec3_f64(args, "wind")? {
        Some(w) => to_f32_vec3(w, "bake_spring_chain wind")?,
        None => defaults.wind,
    };
    let max_angle_rad = match optional_f64(args, "max_angle_rad")? {
        Some(v) => {
            if !(0.0..=std::f64::consts::PI).contains(&v) {
                return Err(format!(
                    "rig_and_skin(action='bake_spring_chain') 'max_angle_rad' must be in 0.0..=PI (got {v})"
                )
                .into());
            }
            v as f32
        }
        None => defaults.max_angle_rad,
    };
    let warmup_cycles = optional_u32(args, "warmup_cycles")?.unwrap_or(2);
    if !(1..=8).contains(&warmup_cycles) {
        return Err(format!(
            "rig_and_skin(action='bake_spring_chain') 'warmup_cycles' must be in 1..=8 (got {warmup_cycles})"
        )
        .into());
    }

    let config = character_skin::SpringChainConfig {
        name: spring_name,
        bone_names: bone_names.clone(),
        stiffness,
        damping,
        gravity,
        wind,
        max_angle_rad,
    };

    let mut baked =
        character_skin::bake_spring_chain_to_clip(def, src_clip, &config, warmup_cycles as usize)?;
    baked.name = target_clip_name.clone();
    let keyframes = baked.keys.len();

    let mut updated = def.clone();
    if let Some(existing) = updated
        .clips
        .iter_mut()
        .find(|c| c.name == target_clip_name)
    {
        *existing = baked;
    } else {
        updated.clips.push(baked);
    }
    character_skin::validate(mesh, rev, &updated)?;
    let total_clips = updated.clips.len();
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "bake_spring_chain",
        "clip_name": target_clip_name,
        "source_clip_name": clip_name,
        "bone_names": bone_names,
        "keyframes": keyframes,
        "total_clips": total_clips,
    })))
}

fn call_solve_fabrik_ik(args: &Map<String, Value>) -> Result<ToolSuccess> {
    let raw_positions = args.get("positions").and_then(Value::as_array).ok_or(
        "animate_character(action='solve_fabrik_ik') requires 'positions' array (>= 2 points)",
    )?;
    if raw_positions.len() < 2 {
        return Err(
            "animate_character(action='solve_fabrik_ik') requires at least 2 joint positions"
                .into(),
        );
    }
    let mut positions = Vec::with_capacity(raw_positions.len());
    for (idx, item) in raw_positions.iter().enumerate() {
        let arr = item
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or_else(|| format!("solve_fabrik_ik positions[{idx}] must be [x, y, z]"))?;
        let mut p = [0.0_f32; 3];
        for (k, val) in arr.iter().enumerate() {
            let n = val
                .as_f64()
                .ok_or_else(|| format!("solve_fabrik_ik positions[{idx}][{k}] must be a number"))?;
            let f = n as f32;
            if !f.is_finite() {
                return Err(format!("solve_fabrik_ik positions[{idx}][{k}] must be finite").into());
            }
            p[k] = f;
        }
        positions.push(p);
    }

    let target_f64 = optional_vec3_f64(args, "target")?
        .ok_or("animate_character(action='solve_fabrik_ik') requires 'target' [x, y, z]")?;
    let target = to_f32_vec3(target_f64, "solve_fabrik_ik target")?;

    let joint_limits: Option<Vec<character_skin::JointLimit>> = if let Some(raw_limits) =
        args.get("joint_limits").filter(|v| !v.is_null())
    {
        let parsed: Vec<character_skin::JointLimit> = serde_json::from_value(raw_limits.clone())
            .map_err(|e| format!("solve_fabrik_ik invalid 'joint_limits': {e}"))?;
        Some(parsed)
    } else {
        None
    };

    let max_iters = optional_u32(args, "max_iters")?.unwrap_or(32) as usize;
    if !(1..=256).contains(&max_iters) {
        return Err(
            format!("solve_fabrik_ik 'max_iters' must be in 1..=256 (got {max_iters})").into(),
        );
    }
    let tol_f64 = optional_f64(args, "tolerance")?.unwrap_or(1e-3);
    if tol_f64 < 0.0 || !(tol_f64 as f32).is_finite() {
        return Err("solve_fabrik_ik 'tolerance' must be finite and >= 0".into());
    }

    let res = character_skin::solve_fabrik_ik(
        &positions,
        target,
        joint_limits.as_deref(),
        max_iters,
        tol_f64 as f32,
    )?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "solve_fabrik_ik",
        "positions": res.positions,
        "iterations": res.iterations,
        "reach_error": res.reach_error,
        "reached": res.reached,
        "clamped": res.clamped,
    })))
}

fn parse_bone_map(args: &Map<String, Value>) -> Result<BTreeMap<String, String>> {
    let Some(val) = args.get("bone_map").filter(|v| !v.is_null()) else {
        return Ok(BTreeMap::new());
    };
    let obj = val.as_object().ok_or(
        "rig_and_skin(action='retarget_clip') 'bone_map' must be an object mapping source bone names to target bone names",
    )?;
    let mut map = BTreeMap::new();
    for (src_name, dst_val) in obj {
        let src_trimmed = src_name.trim();
        let dst_trimmed = dst_val
            .as_str()
            .ok_or_else(|| {
                format!(
                    "rig_and_skin(action='retarget_clip') bone_map[{src_name:?}] must be a string"
                )
            })?
            .trim();
        if src_trimmed.is_empty() || dst_trimmed.is_empty() {
            return Err(
                "rig_and_skin(action='retarget_clip') 'bone_map' keys and values must be non-empty"
                    .into(),
            );
        }
        map.insert(src_trimmed.to_owned(), dst_trimmed.to_owned());
    }
    Ok(map)
}

fn optional_non_empty_str(
    args: &Map<String, Value>,
    key: &str,
    action: &str,
) -> Result<Option<String>> {
    match optional_str(args, key)? {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(
                    format!("rig_and_skin(action='{action}') '{key}' must be non-empty").into(),
                );
            }
            Ok(Some(trimmed.to_owned()))
        }
        None => Ok(None),
    }
}

fn call_retarget_clip(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "animate_character")?;
    let target_def = active_skin(session)?.clone();
    let mesh = session.document.mesh();
    let rev = session.active_content_revision();
    with_validated_session_mesh(session, || {
        Ok(character_skin::validate(mesh, rev, &target_def)?)
    })?;

    let retarget_all = optional_bool(args, "retarget_all", false)?;
    let clip_name = optional_non_empty_str(args, "clip_name", "retarget_clip")?;
    let output_clip_name = optional_non_empty_str(args, "output_clip_name", "retarget_clip")?;
    if retarget_all && clip_name.is_some() {
        return Err(
            "rig_and_skin(action='retarget_clip') cannot combine 'retarget_all=true' with 'clip_name'"
                .into(),
        );
    }
    if retarget_all && output_clip_name.is_some() {
        return Err(
            "rig_and_skin(action='retarget_clip') cannot combine 'retarget_all=true' with 'output_clip_name'"
                .into(),
        );
    }

    let scale_root_translation = optional_bool(args, "scale_root_translation", true)?;
    let preserve_morph_weights = optional_bool(args, "preserve_morph_weights", true)?;
    let bone_map = parse_bone_map(args)?;

    let source_glb_path = optional_non_empty_str(args, "source_glb_path", "retarget_clip")?;
    let src_def = if let Some(ref src_path) = source_glb_path {
        let src_bytes = std::fs::read(src_path).map_err(|e| {
            format!("rig_and_skin(action='retarget_clip') failed to read {src_path:?}: {e}")
        })?;
        let src_import = import_glb(
            &src_bytes,
            &ImportOptions {
                allow_self_intersections: true,
                ..ImportOptions::default()
            },
        )?;
        src_import.skin.ok_or_else(|| {
            format!("source GLB {src_path:?} does not contain a skeletal skin definition")
        })?
    } else {
        target_def.clone()
    };
    if src_def.clips.is_empty() {
        return Err("retarget_clip source skin does not contain any animation clips".into());
    }

    let selected_clips: Vec<&character_skin::Clip> = if retarget_all {
        src_def.clips.iter().collect()
    } else if let Some(ref name) = clip_name {
        let found = src_def
            .clips
            .iter()
            .find(|c| c.name == *name)
            .ok_or_else(|| {
                let available: Vec<&str> = src_def.clips.iter().map(|c| c.name.as_str()).collect();
                format!(
                    "rig_and_skin(action='retarget_clip') unknown source clip {name:?} (available: {available:?})"
                )
            })?;
        vec![found]
    } else {
        vec![&src_def.clips[0]]
    };

    let mut updated = target_def.clone();
    let mut reports: Vec<character_skin::RetargetReport> = Vec::with_capacity(selected_clips.len());
    for src_clip in selected_clips {
        let opts = character_skin::RetargetOptions {
            bone_map: bone_map.clone(),
            scale_root_translation,
            preserve_morph_weights,
            output_clip_name: if retarget_all {
                None
            } else {
                output_clip_name.clone()
            },
        };
        let (retargeted, report) =
            character_skin::retarget::retarget_clip(&src_def.bones, &target_def, src_clip, &opts)?;
        if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == retargeted.name) {
            *existing = retargeted;
        } else {
            updated.clips.push(retargeted);
        }
        reports.push(report);
    }

    with_validated_session_mesh(session, || {
        Ok(character_skin::validate(mesh, rev, &updated)?)
    })?;
    let total_clips = updated.clips.len();
    commit_updated_skin(session, updated)?;

    let first = &reports[0];
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "retarget_clip",
        "source_glb_path": source_glb_path,
        "clip_name": first.clip_name,
        "retargeted_clips": reports,
        "matched_bones": first.matched_bones,
        "skipped_source_bones": first.skipped_source_bones,
        "root_height_scale": first.root_height_scale,
        "keyframes": first.keyframes,
        "copied_morph_tracks": first.copied_morph_tracks,
        "total_clips": total_clips,
    })))
}

fn parse_clip_event_kind(raw: &str) -> character_skin::ClipEventKind {
    match raw.trim().to_ascii_lowercase().as_str() {
        "hit_frame" => character_skin::ClipEventKind::HitFrame,
        "footstep_left" => character_skin::ClipEventKind::FootstepLeft,
        "footstep_right" => character_skin::ClipEventKind::FootstepRight,
        "vfx_trigger" => character_skin::ClipEventKind::VfxTrigger,
        "sound_cue" => character_skin::ClipEventKind::SoundCue,
        other => character_skin::ClipEventKind::Custom(other.to_string()),
    }
}

fn call_lock_feet_ik(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "animate_character")?;
    let def = active_skin(session)?.clone();
    let mesh = session.document.mesh().clone();
    let rev = session.active_content_revision();
    let clip_name = require_str(args, "clip_name")?;
    let src_clip = def
        .clips
        .iter()
        .find(|c| c.name == clip_name)
        .ok_or_else(|| format!("unknown animation clip '{clip_name}'"))?
        .clone();

    let mut opts = character_skin::FootIkLockOptions::default();
    if let Some(raw) = args.get("left_chain") {
        opts.left_chain = serde_json::from_value(raw.clone())
            .map_err(|e| format!("'left_chain' must be a 3-string array: {e}"))?;
    }
    if let Some(raw) = args.get("right_chain") {
        opts.right_chain = serde_json::from_value(raw.clone())
            .map_err(|e| format!("'right_chain' must be a 3-string array: {e}"))?;
    }
    if let Some(v) = optional_f64(args, "stance_height_threshold")? {
        opts.stance_height_threshold = v as f32;
    }
    if let Some(v) = optional_f64(args, "ground_z")? {
        opts.ground_z = v as f32;
    }
    opts.emit_footstep_events = optional_bool(args, "emit_footstep_events", true)?;

    let (mut locked_clip, report) =
        character_skin::lock_feet_to_ground(&def, &src_clip, None, &opts)?;
    let out_name = optional_str(args, "output_clip_name")?
        .unwrap_or(clip_name)
        .to_string();
    let replace_clip = optional_bool(args, "replace_clip", true)?;
    locked_clip.name = out_name.clone();

    let mut updated = def;
    if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == out_name) {
        if replace_clip {
            *existing = locked_clip;
        } else {
            return Err(format!("clip '{out_name}' already exists (set replace_clip=true)").into());
        }
    } else {
        updated.clips.push(locked_clip);
    }
    with_validated_session_mesh(session, || {
        Ok(character_skin::validate(&mesh, rev, &updated)?)
    })?;
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "lock_feet_ik",
        "clip_name": out_name,
        "report": report,
    })))
}

fn call_add_clip_events(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "animate_character")?;
    let mut updated = active_skin(session)?.clone();
    let mesh = session.document.mesh().clone();
    let rev = session.active_content_revision();
    let clip_name = require_str(args, "clip_name")?;
    let raw_events = args
        .get("events")
        .and_then(Value::as_array)
        .ok_or("animate_character(action='add_clip_events') requires 'events' array")?;
    let replace_events = optional_bool(args, "replace_events", false)?;

    let mut parsed = Vec::with_capacity(raw_events.len());
    for (idx, item) in raw_events.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("events[{idx}] must be an object"))?;
        let time = obj
            .get("time")
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("events[{idx}] requires numeric 'time'"))?
            as f32;
        let kind_str = obj
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("events[{idx}] requires string 'kind'"))?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("events[{idx}] requires string 'name'"))?
            .to_string();
        let bone = obj
            .get("bone")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let weight = obj.get("weight").and_then(Value::as_f64).unwrap_or(1.0) as f32;
        parsed.push(character_skin::ClipEvent {
            time,
            kind: parse_clip_event_kind(kind_str),
            name,
            bone,
            weight,
        });
    }

    let clip = updated
        .clips
        .iter_mut()
        .find(|c| c.name == clip_name)
        .ok_or_else(|| format!("unknown animation clip '{clip_name}'"))?;
    if replace_events {
        clip.events = parsed;
    } else {
        clip.events.extend(parsed);
    }
    clip.events.sort_by(|a, b| {
        a.time
            .total_cmp(&b.time)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.name.cmp(&b.name))
    });
    let events_out = clip.events.clone();

    with_validated_session_mesh(session, || {
        Ok(character_skin::validate(&mesh, rev, &updated)?)
    })?;
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "add_clip_events",
        "clip_name": clip_name,
        "event_count": events_out.len(),
        "events": events_out,
    })))
}

fn call_bake_cloth_sim(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "animate_character")?;
    let def = active_skin(session)?.clone();
    let mesh = session.document.mesh().clone();
    let rev = session.active_content_revision();
    let clip_name = require_str(args, "clip_name")?;
    let src_clip = def
        .clips
        .iter()
        .find(|c| c.name == clip_name)
        .ok_or_else(|| format!("unknown animation clip '{clip_name}'"))?
        .clone();

    let raw_bones = args
        .get("bone_names")
        .ok_or("animate_character(action='bake_cloth_sim') requires 'bone_names' array")?;
    let bone_names: Vec<String> = serde_json::from_value(raw_bones.clone())
        .map_err(|e| format!("'bone_names' must be a string array: {e}"))?;

    let mut cfg = character_skin::ClothChainConfig {
        name: optional_str(args, "spring_name")?
            .unwrap_or("cape")
            .to_string(),
        bone_names: bone_names.clone(),
        ..character_skin::ClothChainConfig::default()
    };
    if let Some(v) = optional_f64(args, "stiffness")? {
        cfg.stiffness = (v as f32).clamp(0.0, 1.0);
    }
    if let Some(v) = optional_f64(args, "damping")? {
        cfg.damping = v as f32;
    }
    if let Some(v) = optional_u64(args, "substeps")? {
        cfg.substeps = v as usize;
    }
    if let Some(v) = optional_u64(args, "warmup_cycles")? {
        cfg.warmup_cycles = v as usize;
    }
    if let Some(v) = optional_f64(args, "particle_radius")? {
        cfg.particle_radius = v as f32;
    }
    if let Some(raw_g) = args.get("gravity") {
        cfg.gravity = serde_json::from_value(raw_g.clone())
            .map_err(|e| format!("'gravity' must be [x, y, z]: {e}"))?;
    }
    if let Some(raw_w) = args.get("wind") {
        cfg.wind = serde_json::from_value(raw_w.clone())
            .map_err(|e| format!("'wind' must be [x, y, z]: {e}"))?;
    }
    if optional_bool(args, "auto_body_capsules", true)? {
        let cloth_set: BTreeSet<&str> = bone_names.iter().map(String::as_str).collect();
        if let Some(ragdoll) = session.document.game_assets().character_ragdoll.clone() {
            cfg.collision_capsules = ragdoll
                .capsules
                .into_iter()
                .filter(|c| !cloth_set.contains(c.bone_name.as_str()))
                .collect();
        } else if let Ok(ragdoll) = character_skin::fit_ragdoll_capsules(
            &mesh,
            &def,
            &character_skin::RagdollOptions::default(),
        ) {
            cfg.collision_capsules = ragdoll
                .capsules
                .into_iter()
                .filter(|c| !cloth_set.contains(c.bone_name.as_str()))
                .collect();
        }
    }

    let (mut baked_clip, report) = character_skin::bake_cloth_sim_to_clip(&def, &src_clip, &[cfg])?;
    let out_name = optional_str(args, "output_clip_name")?
        .unwrap_or(clip_name)
        .to_string();
    let replace_clip = optional_bool(args, "replace_clip", true)?;
    baked_clip.name = out_name.clone();

    let mut updated = def;
    if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == out_name) {
        if replace_clip {
            *existing = baked_clip;
        } else {
            return Err(format!("clip '{out_name}' already exists (set replace_clip=true)").into());
        }
    } else {
        updated.clips.push(baked_clip);
    }
    with_validated_session_mesh(session, || {
        Ok(character_skin::validate(&mesh, rev, &updated)?)
    })?;
    commit_updated_skin(session, updated)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "bake_cloth_sim",
        "clip_name": out_name,
        "report": report,
    })))
}

fn call_clear(session: &mut Session) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    session.commit_game_assets_update(|assets, _| {
        assets.character_skin = None;
        assets.character_ragdoll = None;
        assets.character_sockets.clear();
        Ok(())
    })?;
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "clear",
        "cleared": true,
    })))
}

fn call_test_morph(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let mut res = call_test_pose(session, args)?;
    if let ToolSuccess::Json(Value::Object(ref mut obj)) = res {
        obj.insert("action".into(), json!("test_morph"));
    }
    Ok(res)
}

fn parse_equipment_slot(raw: &str) -> EquipmentSlot {
    match raw.trim().to_ascii_lowercase().as_str() {
        "head" => EquipmentSlot::Head,
        "chest" | "torso" => EquipmentSlot::Chest,
        "shoulders" => EquipmentSlot::Shoulders,
        "forearms" => EquipmentSlot::Forearms,
        "hands" => EquipmentSlot::Hands,
        "waist" => EquipmentSlot::Waist,
        "legs" | "thighs" => EquipmentSlot::Legs,
        "shins" => EquipmentSlot::Shins,
        "feet" => EquipmentSlot::Feet,
        "back" => EquipmentSlot::Back,
        other => EquipmentSlot::Custom(other.to_string()),
    }
}

fn parse_skinning_eval_mode(args: &Map<String, Value>) -> Result<SkinningEvalMode> {
    match optional_str(args, "skinning")?.unwrap_or("lbs") {
        "lbs" => Ok(SkinningEvalMode::Lbs),
        "dqs" => Ok(SkinningEvalMode::Dqs),
        other => {
            Err(format!("invalid 'skinning' mode {other:?}; expected \"lbs\" or \"dqs\"").into())
        }
    }
}

fn parse_pose_clipping_options(args: &Map<String, Value>) -> Result<PoseClippingOptions> {
    let mut opts = PoseClippingOptions {
        skinning: parse_skinning_eval_mode(args)?,
        ..PoseClippingOptions::default()
    };
    if let Some(v) = optional_f64(args, "penetration_tolerance")? {
        opts.penetration_tolerance = v as f32;
    }
    if let Some(v) = optional_f64(args, "max_search_distance")? {
        opts.max_search_distance = v as f32;
    }
    if let Some(raw_clips) = args.get("clip_names") {
        opts.clip_names = serde_json::from_value(raw_clips.clone())
            .map_err(|e| format!("'clip_names' must be an array of strings: {e}"))?;
    }
    Ok(opts)
}

fn call_mask_body_regions(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let body_mesh = session.document.mesh().clone();
    let body_rev = session.active_content_revision();
    let body_skin = active_skin(session)?.clone();
    character_skin::validate(&body_mesh, body_rev, &body_skin)?;

    let mut masked_roles: Vec<String> = Vec::new();
    if let Some(raw_roles) = args.get("roles") {
        masked_roles = serde_json::from_value(raw_roles.clone()).map_err(|e| {
            format!(
                "character_sculpt(action='mask_body_regions') 'roles' must be string array: {e}"
            )
        })?;
    }
    let mut occupied_slots = Vec::new();
    if let Some(raw_slots) = args.get("occupied_slots") {
        let slot_strs: Vec<String> = serde_json::from_value(raw_slots.clone()).map_err(|e| {
            format!(
                "character_sculpt(action='mask_body_regions') 'occupied_slots' must be string array: {e}"
            )
        })?;
        occupied_slots = slot_strs.iter().map(|s| parse_equipment_slot(s)).collect();
    }
    if masked_roles.is_empty() && occupied_slots.is_empty() {
        return Err(
            "character_sculpt(action='mask_body_regions') requires 'roles' and/or 'occupied_slots'"
                .into(),
        );
    }

    let content = session.document.content();
    let mut role_faces: BTreeMap<String, Vec<FaceId>> = BTreeMap::new();
    let mut lookup_names: BTreeSet<String> = BTreeSet::new();
    for r in &masked_roles {
        lookup_names.insert(r.trim().trim_start_matches('$').to_string());
    }
    for slot in &occupied_slots {
        for r in slot.default_masked_regions() {
            lookup_names.insert(r);
        }
    }
    for name in lookup_names {
        let tref = ensure_dollar(&name)?;
        if let Ok(resolved) = content.resolve_faces(&tref)
            && !resolved.is_empty()
        {
            role_faces.insert(name, resolved);
        }
    }

    let opts = MaskBodyRegionsOptions {
        masked_roles,
        occupied_slots,
        target_revision: body_rev,
    };
    let masked = mask_body_regions(&body_mesh, &body_skin, &role_faces, &opts)?;
    let report = masked.report.clone();
    let masked_skin_template = masked.skin;

    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("mask_body_regions");
    session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(masked.mesh),
                    replace: true,
                    allow_self_intersections: true,
                }),
                output_prefix: None,
            }],
            false,
            ResponseDetail::Compact,
            |new_mesh, new_rev, assets| {
                assets.lods.clear();
                assets.colliders.clear();
                let mut rebound = character_skin::bind(
                    new_mesh,
                    new_rev,
                    masked_skin_template.bones.clone(),
                    masked_skin_template.weights.clone(),
                )?;
                rebound.morph_targets = masked_skin_template.morph_targets.clone();
                rebound.clips = masked_skin_template.clips.clone();
                assets.character_skin = Some(rebound);
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "mask_body_regions",
        "report": report,
    })))
}

fn call_fit_equipment(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let body_glb_path = require_str(args, "body_glb_path")?;
    let body_bytes = std::fs::read(body_glb_path).map_err(|e| {
        format!("character_sculpt(action='fit_equipment') failed to read {body_glb_path:?}: {e}")
    })?;
    let body_import = import_glb(
        &body_bytes,
        &ImportOptions {
            allow_self_intersections: true,
            ..ImportOptions::default()
        },
    )?;
    let body_skin = body_import.skin.ok_or_else(|| {
        format!("body GLB {body_glb_path:?} does not contain a skeletal skin definition")
    })?;

    let mut opts = FitEquipmentOptions::default();
    if let Some(v) = optional_f64(args, "min_clearance")? {
        opts.min_clearance = v as f32;
    }
    if let Some(v) = optional_f64(args, "max_shrinkwrap_distance")? {
        opts.max_shrinkwrap_distance = v as f32;
    }
    if let Some(v) = optional_f64(args, "shrinkwrap_strength")? {
        opts.shrinkwrap_strength = v as f32;
    }
    if let Some(v) = optional_u32(args, "smooth_iterations")? {
        opts.smooth_iterations = v;
    }

    let eq_mesh = session.document.mesh().clone();
    let fitted = fit_equipment_to_body(&eq_mesh, &body_import.mesh, &body_skin, &opts)?;
    let report = fitted.report.clone();
    let fitted_skin_template = fitted.skin;

    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("fit_equipment");
    session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(fitted.mesh),
                    replace: true,
                    allow_self_intersections: true,
                }),
                output_prefix: None,
            }],
            false,
            ResponseDetail::Compact,
            |new_mesh, new_rev, assets| {
                assets.lods.clear();
                assets.colliders.clear();
                let mut rebound = character_skin::bind(
                    new_mesh,
                    new_rev,
                    fitted_skin_template.bones.clone(),
                    fitted_skin_template.weights.clone(),
                )?;
                rebound.morph_targets = fitted_skin_template.morph_targets.clone();
                rebound.clips = fitted_skin_template.clips.clone();
                assets.character_skin = Some(rebound);
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "fit_equipment",
        "report": report,
    })))
}

fn call_audit_pose_clipping(session: &Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let body_glb_path = require_str(args, "body_glb_path")?;
    let body_bytes = std::fs::read(body_glb_path).map_err(|e| {
        format!(
            "character_sculpt(action='audit_pose_clipping') failed to read {body_glb_path:?}: {e}"
        )
    })?;
    let body_import = import_glb(
        &body_bytes,
        &ImportOptions {
            allow_self_intersections: true,
            ..ImportOptions::default()
        },
    )?;
    let body_skin = body_import.skin.ok_or_else(|| {
        format!("body GLB {body_glb_path:?} does not contain a skeletal skin definition")
    })?;

    let garm_mesh = session.document.mesh();
    let garm_skin = active_skin(session)?;
    let opts = parse_pose_clipping_options(args)?;
    let report = audit_pose_clipping(
        &body_import.mesh,
        &body_skin,
        garm_mesh,
        garm_skin,
        &body_skin.clips,
        &opts,
    )?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "audit_pose_clipping",
        "report": report,
    })))
}

fn call_resolve_pose_clipping(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let body_glb_path = require_str(args, "body_glb_path")?;
    let body_bytes = std::fs::read(body_glb_path).map_err(|e| {
        format!(
            "character_sculpt(action='resolve_pose_clipping') failed to read {body_glb_path:?}: {e}"
        )
    })?;
    let body_import = import_glb(
        &body_bytes,
        &ImportOptions {
            allow_self_intersections: true,
            ..ImportOptions::default()
        },
    )?;
    let body_skin = body_import.skin.ok_or_else(|| {
        format!("body GLB {body_glb_path:?} does not contain a skeletal skin definition")
    })?;

    let garm_mesh = session.document.mesh().clone();
    let garm_skin = active_skin(session)?.clone();

    let mut opts = ResolveClippingOptions {
        audit: parse_pose_clipping_options(args)?,
        ..ResolveClippingOptions::default()
    };
    if let Some(v) = optional_u32(args, "max_iterations")? {
        opts.max_iterations = v;
    }
    if let Some(v) = optional_f64(args, "safety_margin")? {
        opts.safety_margin = v as f32;
    }
    if let Some(v) = optional_f64(args, "max_pushout_per_vertex")? {
        opts.max_pushout_per_vertex = v as f32;
    }

    let resolved = resolve_pose_clipping(
        &body_import.mesh,
        &body_skin,
        &garm_mesh,
        &garm_skin,
        &body_skin.clips,
        &opts,
    )?;
    let before = resolved.before;
    let after = resolved.after;
    let iterations_run = resolved.iterations_run;
    let vertices_adjusted = resolved.vertices_adjusted;
    let max_vertex_pushout = resolved.max_vertex_pushout;
    let resolved_skin_template = resolved.skin;

    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("resolve_pose_clipping");
    session
        .apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::LoadMesh {
                    mesh: Box::new(resolved.mesh),
                    replace: true,
                    allow_self_intersections: true,
                }),
                output_prefix: None,
            }],
            false,
            ResponseDetail::Compact,
            |new_mesh, new_rev, assets| {
                assets.lods.clear();
                assets.colliders.clear();
                let mut rebound = character_skin::bind(
                    new_mesh,
                    new_rev,
                    resolved_skin_template.bones.clone(),
                    resolved_skin_template.weights.clone(),
                )?;
                rebound.morph_targets = resolved_skin_template.morph_targets.clone();
                rebound.clips = resolved_skin_template.clips.clone();
                assets.character_skin = Some(rebound);
                Ok(())
            },
        )
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "resolve_pose_clipping",
        "iterations_run": iterations_run,
        "vertices_adjusted": vertices_adjusted,
        "max_vertex_pushout": max_vertex_pushout,
        "before": before,
        "after": after,
    })))
}

pub(super) fn call_rig_tool(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let action = require_str(args, "action")?;
    match name {
        "character_sculpt" => match action {
            "build_character_base" => call_build_character_base(session, args),
            "sdf_sculpt" => call_sdf_sculpt(session, args),
            "quad_retopo" => call_quad_retopo(session, args),
            "extract_garment_shell" => call_extract_garment_shell(session, args),
            "add_hair" => call_add_hair(session, args),
            "compose_character" => call_compose_character(session, args),
            "mask_body_regions" => call_mask_body_regions(session, args),
            "fit_equipment" => call_fit_equipment(session, args),
            "audit_pose_clipping" => call_audit_pose_clipping(session, args),
            "resolve_pose_clipping" => call_resolve_pose_clipping(session, args),
            "lock_feet_ik" => call_lock_feet_ik(session, args),
            "add_clip_events" => call_add_clip_events(session, args),
            "bake_cloth_sim" => call_bake_cloth_sim(session, args),
            other => Err(format!(
                "invalid character_sculpt action {other:?}; expected \"build_character_base\", \"sdf_sculpt\", \"quad_retopo\", \"extract_garment_shell\", \"add_hair\", \"compose_character\", \"mask_body_regions\", \"fit_equipment\", \"audit_pose_clipping\", or \"resolve_pose_clipping\""
            )
            .into()),
        },
        "animate_character" => match action {
            "test_pose" => call_test_pose(session, args),
            "add_clip" => call_add_clip(session, args),
            "add_procedural_clip" => call_add_procedural_clip(session, args),
            "blend_clips" => call_blend_clips(session, args),
            "extract_root_motion" => call_extract_root_motion(session, args),
            "solve_two_bone_ik" => call_solve_two_bone_ik(args),
            "solve_fabrik_ik" => call_solve_fabrik_ik(args),
            "retarget_clip" => call_retarget_clip(session, args),
            "bake_spring_chain" => call_bake_spring_chain(session, args),
            "lock_feet_ik" => call_lock_feet_ik(session, args),
            "add_clip_events" => call_add_clip_events(session, args),
            "bake_cloth_sim" => call_bake_cloth_sim(session, args),
            other => Err(format!(
                "invalid animate_character action {other:?}; expected \"test_pose\", \"add_clip\", \"add_procedural_clip\", \"blend_clips\", \"extract_root_motion\", \"solve_two_bone_ik\", \"solve_fabrik_ik\", \"retarget_clip\", \"bake_spring_chain\", \"lock_feet_ik\", \"add_clip_events\", or \"bake_cloth_sim\""
            )
            .into()),
        },
        "morph_character" => match action {
            "add_morph_target" => call_add_morph_target(session, args),
            "mirror_morph" => call_mirror_morph(session, args),
            "test_morph" => call_test_morph(session, args),
            other => Err(format!(
                "invalid morph_character action {other:?}; expected \"add_morph_target\", \"mirror_morph\", or \"test_morph\""
            )
            .into()),
        },
        "rig_and_skin" => match action {
            "auto_rig" => call_auto_rig(session, args),
            "smooth_weights" => call_smooth_weights(session, args),
            "transfer_weights" => call_transfer_weights(session, args),
            "attach_rigid" => call_attach_rigid(session, args),
            "mirror_weights" => call_mirror_weights(session, args),
            "add_socket" => call_add_socket(session, args),
            "fit_ragdoll" => call_fit_ragdoll(session, args),
            "inspect_rig" | "inspect" => call_inspect(session),
            "export_skinned_glb" => call_export_skinned_glb(session, args),
            "export_skinned_moldpack" => call_export_skinned_moldpack(session, args),
            "clear" => call_clear(session),
            // Backward-compatible routing for legacy rig_and_skin callers.
            "add_clip" => call_add_clip(session, args),
            "add_procedural_clip" => call_add_procedural_clip(session, args),
            "add_morph_target" => call_add_morph_target(session, args),
            "test_pose" => call_test_pose(session, args),
            "test_morph" => call_test_morph(session, args),
            "blend_clips" => call_blend_clips(session, args),
            "extract_root_motion" => call_extract_root_motion(session, args),
            "solve_two_bone_ik" => call_solve_two_bone_ik(args),
            "solve_fabrik_ik" => call_solve_fabrik_ik(args),
            "retarget_clip" => call_retarget_clip(session, args),
            "mirror_morph" => call_mirror_morph(session, args),
            "add_hair" => call_add_hair(session, args),
            "build_character_base" => call_build_character_base(session, args),
            "extract_garment_shell" => call_extract_garment_shell(session, args),
            "sdf_sculpt" => call_sdf_sculpt(session, args),
            "quad_retopo" => call_quad_retopo(session, args),
            "compose_character" => call_compose_character(session, args),
            "mask_body_regions" => call_mask_body_regions(session, args),
            "fit_equipment" => call_fit_equipment(session, args),
            "audit_pose_clipping" => call_audit_pose_clipping(session, args),
            "resolve_pose_clipping" => call_resolve_pose_clipping(session, args),
            "lock_feet_ik" => call_lock_feet_ik(session, args),
            "add_clip_events" => call_add_clip_events(session, args),
            "bake_cloth_sim" => call_bake_cloth_sim(session, args),
            "bake_spring_chain" => call_bake_spring_chain(session, args),
            other => Err(format!(
                "invalid rig_and_skin action {other:?}; expected \"auto_rig\", \"smooth_weights\", \"transfer_weights\", \"attach_rigid\", \"mirror_weights\", \"add_socket\", \"fit_ragdoll\", \"inspect_rig\", \"export_skinned_glb\", \"export_skinned_moldpack\", or \"clear\""
            )
            .into()),
        },
        other => Err(format!("unknown rig modeling tool {other:?}").into()),
    }
}

#[cfg(test)]
mod gpu_sdf_mcp_tests {
    use super::*;

    #[test]
    fn character_sculpt_sdf_gpu_reports_wgpu_compute_and_produces_valid_mesh() {
        let mut session = Session::new(true).expect("reference session");
        let mut args = Map::new();
        args.insert("action".into(), json!("sdf_sculpt"));
        args.insert("resolution".into(), json!(32));
        args.insert("use_gpu".into(), json!(true));
        args.insert(
            "nodes".into(),
            json!([
                {
                    "kind": "sphere",
                    "center": [0.0, 0.0, 0.5],
                    "radius": 0.45,
                    "op": "smooth_union",
                    "blend_radius": 0.08,
                    "label": "torso"
                },
                {
                    "kind": "capsule",
                    "start": [0.0, 0.0, 0.85],
                    "end": [0.0, 0.0, 1.25],
                    "radius_start": 0.22,
                    "radius_end": 0.26,
                    "op": "smooth_union",
                    "blend_radius": 0.08,
                    "label": "head"
                }
            ]),
        );

        let has_adapter = mesh_gpu::GpuContext::new().is_ok();
        let start = std::time::Instant::now();
        let result = call_sdf_sculpt(&mut session, &args);
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

        if has_adapter {
            let ToolSuccess::Json(val) = result.expect("GPU sdf_sculpt should succeed") else {
                panic!("expected JSON ToolSuccess");
            };
            assert_eq!(val["executor"], json!("wgpu_compute"));
            assert!(val["vertex_count"].as_u64().unwrap_or(0) > 100);
            assert!(val["triangle_count"].as_u64().unwrap_or(0) > 200);
            println!(
                "MCP character_sculpt(sdf_sculpt, use_gpu=true, res=32): executor={}, verts={}, tris={}, elapsed={elapsed_ms:.2}ms",
                val["executor"], val["vertex_count"], val["triangle_count"]
            );
        } else {
            assert!(result.is_err());
        }
    }
}
