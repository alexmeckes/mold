//! Phase 16 flat rigging, auto-skinning, animation, pose verification & skinned GLB export MCP verb (`rig_and_skin`).
use super::*;
use mesh_model::{
    assembly::Frame,
    character_skin,
    character_weights::{WeightNormalization, WeightSmooth, smooth_weights},
    game::{
        CharacterArchetype, CharacterBaseOptions, CharacterPartInput, CharacterPose,
        CharacterSocket, ComposeCharacterOptions, GameOperation, GarmentShellOptions,
        HairGeometryMode, HairOptions, HairStyle, QuadRetopoOptions, SdfBlendOptions, SdfBoolOp,
        SdfNode, SdfPrimitiveKind, build_character_base, build_character_hair,
        build_sdf_blend_mesh, compose_skinned_character, export, extract_garment_shell,
        quad_retopo_mesh,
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
    name == "rig_and_skin"
}

fn custom_bone_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "description": "Unique bone name (1..=128 non-control characters)."
            },
            "parent": {
                "description": "Optional parent bone name or zero-based index of an earlier bone (parents must precede children).",
                "oneOf": [
                    { "type": "string" },
                    { "type": "integer", "minimum": 0 },
                    { "type": "null" }
                ]
            },
            "position": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "World-space joint rest position [x, y, z]."
            },
            "rotation_deg": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "default": [0.0, 0.0, 0.0],
                "description": "Optional local XYZ Euler rest rotation in degrees [rx, ry, rz]."
            }
        },
        "required": ["name", "position"],
        "additionalProperties": false
    })
}

fn pose_bone_delta_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "translation": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "default": [0.0, 0.0, 0.0],
                "description": "Optional local bone translation delta [dx, dy, dz] added to rest_local."
            },
            "rotation_deg": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "default": [0.0, 0.0, 0.0],
                "description": "Optional local XYZ Euler rotation delta in degrees [rx, ry, rz] composed onto rest_local."
            }
        },
        "additionalProperties": false
    })
}

fn morph_delta_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "vertex": {
                "type": "integer",
                "minimum": 0,
                "description": "Zero-based vertex ordinal in ascending VertexId order."
            },
            "offset": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "Bind-space displacement vector [dx, dy, dz]."
            }
        },
        "required": ["vertex", "offset"],
        "additionalProperties": false
    })
}

fn clip_key_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "time": {
                "type": "number",
                "minimum": 0.0,
                "description": "Strictly increasing non-negative keyframe timestamp in seconds."
            },
            "bones": {
                "type": "object",
                "description": "Optional map of bone name -> { translation?, rotation_deg? } local pose deltas.",
                "additionalProperties": pose_bone_delta_schema()
            },
            "morph_weights": {
                "type": "object",
                "description": "Optional map of morph target name -> scalar weight (finite, magnitude <= 16).",
                "additionalProperties": { "type": "number" }
            }
        },
        "required": ["time"],
        "additionalProperties": false
    })
}

fn rig_and_skin_schema_part_a() -> Value {
    json!({
        "action": {
            "type": "string",
            "enum": [
                "auto_rig",
                "smooth_weights",
                "add_clip",
                "add_procedural_clip",
                "add_morph_target",
                "test_pose",
                "fit_ragdoll",
                "blend_clips",
                "extract_root_motion",
                "solve_two_bone_ik",
                "transfer_weights",
                "attach_rigid",
                "mirror_weights",
                "mirror_morph",
                "add_hair",
                "build_character_base",
                "extract_garment_shell",
                "sdf_sculpt",
                "add_socket",
                "quad_retopo",
                "compose_character",
                "bake_spring_chain",
                "retarget_clip",
                "export_skinned_glb",
                "export_skinned_moldpack",
                "inspect",
                "clear"
            ],
            "description": "Rigging and skinning action to execute."
        },
        "preset": {
            "type": "string",
            "enum": ["biped", "hero_biped", "spine_chain", "hinge"],
            "description": "Skeleton preset for action='auto_rig' ('biped' = 13 bones, 'hero_biped' = 22 bones with clavicles/hands/feet/neck/jaw/eyes, 'spine_chain', 'hinge'; mutually exclusive with custom 'bones' array) or optional skeleton preset for action='attach_rigid' when no rig is active."
        },
        "chain_bones": {
            "type": "integer",
            "minimum": MIN_CHAIN_BONES,
            "maximum": MAX_CHAIN_BONES,
            "description": "Optional bone count (2..=32) for preset='spine_chain'."
        },
        "bones": {
            "description": "For action='auto_rig': ordered array of custom world-space bone definitions [{ name, parent?, position, rotation_deg? }]. For action='test_pose': map of bone name -> { translation?, rotation_deg? } pose deltas.",
            "oneOf": [
                {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": character_skin::MAX_BONES,
                    "items": custom_bone_schema()
                },
                {
                    "type": "object",
                    "additionalProperties": pose_bone_delta_schema()
                }
            ]
        },
        "falloff": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "default": DEFAULT_FALLOFF,
            "description": "Distance-weight falloff exponent for action='auto_rig' (default 3.0)."
        },
        "smooth_iterations": {
            "type": "integer",
            "minimum": 0,
            "maximum": MAX_SMOOTH_ITERATIONS,
            "default": DEFAULT_AUTO_SMOOTH_ITERATIONS,
            "description": "Smoothing iterations for action='auto_rig' (default 4), 'transfer_weights' (default 2, max 16), 'extract_garment_shell' (default 1, max 4), 'sdf_sculpt' (default 2, max 8), or 'quad_retopo' (default 1, max 4)."
        },
        "smooth_factor": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "default": DEFAULT_AUTO_SMOOTH_FACTOR,
            "description": "Automatic weight smoothing blend factor for action='auto_rig' (default 0.45) or action='transfer_weights' (default 0.35)."
        },
        "max_influences": {
            "type": "integer",
            "minimum": 1,
            "maximum": character_skin::MAX_INFLUENCES,
            "default": DEFAULT_MAX_INFLUENCES,
            "description": "Maximum bone influences per vertex for action='auto_rig', 'transfer_weights', or 'mirror_weights' (1..=4, default 4)."
        },
        "min_weight": {
            "type": "number",
            "minimum": 0.0,
            "exclusiveMaximum": 1.0,
            "default": DEFAULT_MIN_WEIGHT,
            "description": "Minimum influence weight threshold before normalization for action='auto_rig' (default 1e-4)."
        },
        "iterations": {
            "type": "integer",
            "minimum": 1,
            "maximum": MAX_SMOOTH_ITERATIONS,
            "default": DEFAULT_SMOOTH_ITERATIONS,
            "description": "Smoothing passes for action='smooth_weights' (1..=32, default 2)."
        },
        "factor": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "default": DEFAULT_SMOOTH_FACTOR,
            "description": "Laplacian blend factor for action='smooth_weights' (0.0..=1.0, default 0.4)."
        },
        "name": {
            "type": "string",
            "description": "Clip name for action='add_clip'."
        },
        "keys": {
            "type": "array",
            "minItems": 1,
            "maxItems": character_skin::MAX_KEYS,
            "items": clip_key_schema(),
            "description": "Ordered STEP animation keyframes for action='add_clip'."
        },
        "anim_preset": {
            "type": "string",
            "enum": [
                "idle_breathe",
                "walk_cycle",
                "wind_sway",
                "hinge_swing",
                "attack_swing",
                "run_cycle",
                "jump_land",
                "crouch_idle",
                "dodge_roll",
                "sword_slash",
                "bow_draw",
                "hit_react",
                "death_collapse"
            ],
            "description": "Procedural animation clip preset for action='add_procedural_clip'."
        },
        "duration": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "default": DEFAULT_PROCEDURAL_DURATION,
            "description": "Clip duration in seconds for action='add_procedural_clip' (default 2.0)."
        },
        "amplitude": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "maximum": MAX_PROCEDURAL_AMPLITUDE,
            "default": DEFAULT_PROCEDURAL_AMPLITUDE,
            "description": "Motion amplitude scale in (0, 3] for action='add_procedural_clip' (default 1.0)."
        }
    })
}

fn rig_and_skin_schema_part_b() -> Value {
    json!({
        "morph_name": {
            "type": "string",
            "description": "Unique morph target name for action='add_morph_target' or output name for action='mirror_morph'."
        },
        "morph_preset": {
            "type": "string",
            "enum": [
                "inflate",
                "squash_stretch",
                "taper_top",
                "bend_x",
                "twist_z",
                "bulge_center",
                "damage_dent",
                "blink_l",
                "blink_r",
                "smile",
                "snarl",
                "shock",
                "mouth_open",
                "cheek_puff"
            ],
            "description": "Procedural morph target preset (including 7 facial presets) for action='add_morph_target' (mutually exclusive with 'morph_deltas')."
        },
        "strength": {
            "type": "number",
            "default": DEFAULT_MORPH_STRENGTH,
            "description": "Morph deformation strength for action='add_morph_target' with 'morph_preset' (default 0.25)."
        },
        "morph_deltas": {
            "type": "array",
            "minItems": 1,
            "items": morph_delta_schema(),
            "description": "Explicit sparse vertex deltas [{ vertex, offset }] for action='add_morph_target' (mutually exclusive with 'morph_preset')."
        },
        "morph_weights": {
            "type": "object",
            "additionalProperties": { "type": "number" },
            "description": "Optional map of morph target name -> scalar weight for action='test_pose'."
        },
        "clip_name": {
            "type": "string",
            "description": "Named animation clip for action='test_pose', 'extract_root_motion', 'bake_spring_chain', 'retarget_clip' (optional; defaults to first clip in source GLB when 'retarget_all' is false), output name for 'blend_clips', or optional custom clip name for 'add_procedural_clip'."
        },
        "time": {
            "type": "number",
            "description": "Sample timestamp in seconds for action='test_pose' with 'clip_name'."
        },
        "density_kg_per_m3": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "default": 985.0,
            "description": "Material density in kg/m^3 for action='fit_ragdoll' (default 985.0)."
        },
        "min_weight_threshold": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "default": 0.2,
            "description": "Minimum vertex weight threshold to include in a bone capsule for action='fit_ragdoll' (default 0.2)."
        },
        "radius_padding": {
            "type": "number",
            "minimum": 0.0,
            "default": 0.005,
            "description": "Extra radial padding added to fitted bone capsules for action='fit_ragdoll' (default 0.005)."
        },
        "min_radius": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "default": 0.02,
            "description": "Minimum allowed capsule radius for action='fit_ragdoll' (default 0.02)."
        },
        "clip_a": {
            "type": "string",
            "description": "First source clip name for action='blend_clips'."
        },
        "clip_b": {
            "type": "string",
            "description": "Second source clip name for action='blend_clips'."
        },
        "alpha": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "description": "Blend factor in 0.0..=1.0 (0 = clip_a, 1 = clip_b) for action='blend_clips'."
        },
        "sample_count": {
            "type": "integer",
            "minimum": 2,
            "maximum": character_skin::MAX_KEYS,
            "default": 9,
            "description": "Resampled keyframe count (>= 2, default 9) for action='blend_clips'."
        },
        "root_bone_index": {
            "type": "integer",
            "minimum": 0,
            "default": 0,
            "description": "Zero-based root bone index (default 0) for action='extract_root_motion'."
        },
        "replace_clip": {
            "type": "boolean",
            "default": true,
            "description": "Replace the source clip with the horizontal-locked in-place clip on the session rig for action='extract_root_motion' (default true)."
        },
        "root": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "description": "3D [x, y, z] hip/shoulder root joint position for action='solve_two_bone_ik'."
        },
        "mid": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "description": "3D [x, y, z] knee/elbow middle joint position for action='solve_two_bone_ik'."
        },
        "end": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "description": "3D [x, y, z] ankle/wrist end-effector rest position for action='solve_two_bone_ik'."
        },
        "target": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "description": "3D [x, y, z] desired end-effector target position for action='solve_two_bone_ik'."
        },
        "pole_dir": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "description": "3D [x, y, z] pole vector defining the knee/elbow bend plane for action='solve_two_bone_ik'."
        },
        "path": {
            "type": "string",
            "description": "Output filesystem path for action='export_skinned_glb' or action='export_skinned_moldpack'."
        }
    })
}

fn rig_and_skin_schema_part_c() -> Value {
    json!({
        "source_glb_path": {
            "type": "string",
            "description": "Path to a rigged source body .glb whose skin weights are transferred onto the active mesh for action='transfer_weights' (mutually exclusive with 'target_glb_path'), whose skeleton (and optional clips) is reused for action='attach_rigid' (mutually exclusive with 'preset'), or whose skeletal animation clip(s) are retargeted onto the active rig for action='retarget_clip'."
        },
        "target_glb_path": {
            "type": "string",
            "description": "Path to a target garment .glb onto which the active session's skin weights are transferred for action='transfer_weights' (mutually exclusive with 'source_glb_path')."
        },
        "export_glb_path": {
            "type": "string",
            "description": "Optional output .glb path for action='transfer_weights' (skinned target), action='attach_rigid' (rigidly skinned armor/prop), action='add_hair' (standalone hair asset), action='extract_garment_shell' (standalone garment shell), or action='compose_character' (unified skinned character)."
        },
        "transfer_mode": {
            "type": "string",
            "enum": ["smooth_nearest_surface", "nearest_vertex"],
            "default": "smooth_nearest_surface",
            "description": "Sampling mode for action='transfer_weights' (default 'smooth_nearest_surface')."
        },
        "copy_clips": {
            "type": "boolean",
            "default": true,
            "description": "Copy skeletal animation clips from source skin during action='transfer_weights' or action='attach_rigid' with 'source_glb_path' (default true)."
        },
        "bone_name": {
            "type": "string",
            "description": "Target bone name for action='attach_rigid' (mutually exclusive with 'bone_index') or action='add_socket'."
        },
        "bone_index": {
            "type": "integer",
            "minimum": 0,
            "description": "Zero-based target bone index for action='attach_rigid' (mutually exclusive with 'bone_name')."
        },
        "source_positive_x": {
            "type": "boolean",
            "default": true,
            "description": "Mirror weights from +X to -X when true, or -X to +X when false, for action='mirror_weights' (default true)."
        },
        "center_tolerance": {
            "type": "number",
            "minimum": 0.0,
            "default": 0.001,
            "description": "Symmetry plane tolerance |x| <= center_tolerance for action='mirror_weights' or action='mirror_morph' (default 1e-3)."
        },
        "source_morph_name": {
            "type": "string",
            "description": "Existing morph target name to mirror across X=0 for action='mirror_morph'."
        }
    })
}

fn rig_and_skin_schema_part_d() -> Value {
    json!({
        "hair_style": {
            "type": "string",
            "enum": [
                "short_crop",
                "swept_back",
                "ponytail",
                "braid",
                "mohawk",
                "beard",
                "eyebrows",
                "fur_collar",
                "shoulder_pelt"
            ],
            "default": "swept_back",
            "description": "Hair, beard, eyebrow, or fur style preset for action='add_hair'."
        },
        "geometry_mode": {
            "type": "string",
            "enum": ["alpha_cards", "stylized_clumps"],
            "default": "alpha_cards",
            "description": "Hair geometry representation for action='add_hair': 'alpha_cards' (double-sided RGBA alpha-cutout ribbons) or 'stylized_clumps' (watertight solid locks)."
        },
        "snap_to_active": {
            "type": "boolean",
            "default": true,
            "description": "Snap hair roots onto the active session mesh surface when non-empty for action='add_hair' (default true)."
        },
        "replace": {
            "type": "boolean",
            "description": "Replace the active mesh (true) or keep/append (false). Defaults to false for action='add_hair' and true for action='extract_garment_shell'."
        },
        "head_center": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "description": "Optional [x, y, z] head center for action='add_hair' (auto-inferred from 'head' bone or upper mesh bounds if omitted)."
        },
        "head_radius": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Optional positive head radius for action='add_hair'."
        },
        "strand_count": {
            "type": "integer",
            "minimum": 1,
            "maximum": 128,
            "description": "Optional strand/lock count (1..=128) for action='add_hair'."
        },
        "strand_length": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Optional strand length for action='add_hair'."
        },
        "strand_width": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "description": "Optional strand width for action='add_hair'."
        },
        "curl": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 2.0,
            "description": "Optional curl wave intensity (0.0..=2.0) for action='add_hair'."
        },
        "gravity": {
            "description": "For action='add_hair': optional gravity droop strength (0.0..=2.0). For action='bake_spring_chain': optional world-space gravity acceleration [gx, gy, gz] in m/s^2 (default [0.0, 0.0, -9.81]).",
            "oneOf": [
                { "type": "number", "minimum": 0.0, "maximum": 2.0 },
                {
                    "type": "array",
                    "items": { "type": "number" },
                    "minItems": 3,
                    "maxItems": 3
                }
            ]
        },
        "seed": {
            "type": "integer",
            "minimum": 0,
            "description": "Optional deterministic RNG seed for action='add_hair'."
        },
        "base_color": {
            "type": "array",
            "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
            "minItems": 3,
            "maxItems": 3,
            "description": "Optional linear [r, g, b] root color in 0..=1 for action='add_hair'."
        },
        "tip_color": {
            "type": "array",
            "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
            "minItems": 3,
            "maxItems": 3,
            "description": "Optional linear [r, g, b] tip color in 0..=1 for action='add_hair'."
        },
        "texture_resolution": {
            "type": "integer",
            "minimum": 32,
            "maximum": 512,
            "description": "Optional RGBA hair card texture resolution in pixels (32..=512) for action='add_hair'."
        }
    })
}

fn sdf_node_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {
                "type": "string",
                "enum": ["sphere", "capsule", "ellipsoid", "rounded_box", "torus"],
                "description": "Implicit SDF primitive kind."
            },
            "op": {
                "type": "string",
                "enum": ["smooth_union", "smooth_subtract", "smooth_intersect"],
                "default": "smooth_union"
            },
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

fn rig_and_skin_schema_part_e() -> Value {
    json!({
        "archetype": {
            "type": "string",
            "enum": ["heroic", "stylized", "athletic", "stout", "quadruped"],
            "default": "heroic",
            "description": "Body archetype for action='build_character_base'."
        },
        "pose": {
            "type": "string",
            "enum": ["a_pose", "t_pose"],
            "default": "a_pose",
            "description": "Rest pose for action='build_character_base'."
        },
        "height": { "type": "number", "minimum": 0.2, "maximum": 10.0, "description": "Target standing height in meters for action='build_character_base'." },
        "head_ratio": { "type": "number", "minimum": 0.08, "maximum": 0.25, "description": "Head-to-height proportion for action='build_character_base'." },
        "shoulder_width": { "type": "number", "minimum": 0.6, "maximum": 1.6, "description": "Shoulder breadth multiplier for action='build_character_base'." },
        "hip_width": { "type": "number", "minimum": 0.6, "maximum": 1.6, "description": "Hip breadth multiplier for action='build_character_base'." },
        "torso_taper": { "type": "number", "minimum": 0.6, "maximum": 1.5, "description": "Chest-to-waist taper multiplier for action='build_character_base'." },
        "limb_thickness": { "type": "number", "minimum": 0.6, "maximum": 1.6, "description": "Arm/leg thickness multiplier for action='build_character_base'." },
        "resolution": { "type": "integer", "minimum": 12, "maximum": 64, "description": "SDF grid resolution for action='build_character_base' (16..=48, default 26) or action='sdf_sculpt' (12..=64, default 28)." },
        "auto_rig": { "type": "boolean", "default": false, "description": "Automatically rig & skin after action='build_character_base' (default false)." },
        "auto_rig_preset": {
            "type": "string",
            "enum": ["biped", "hero_biped"],
            "default": "biped",
            "description": "Skeleton preset used when auto_rig=true on bipedal archetypes in action='build_character_base' ('biped' = 13 bones, 'hero_biped' = 22 bones; quadruped always uses 6-bone spine_chain)."
        },
        "auto_smooth_deg": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 180.0,
            "default": 60.0,
            "description": "Dihedral auto-smooth angle threshold in degrees (0..=180, default 60.0; set 0.0 to keep flat shading) applied after action='build_character_base' or action='sdf_sculpt'."
        },
        "roles": {
            "type": "array",
            "items": { "type": "string" },
            "minItems": 1,
            "description": "Named anatomical face selection roles (e.g. ['$torso', '$pelvis']) for action='extract_garment_shell'."
        },
        "faces": {
            "type": "array",
            "items": { "type": "integer", "minimum": 1 },
            "minItems": 1,
            "description": "Explicit face IDs for action='extract_garment_shell'."
        },
        "ease": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.015, "description": "Outward clearance from body surface to inner garment wall for action='extract_garment_shell' (default 0.015)." },
        "thickness": { "type": "number", "exclusiveMinimum": 0.0, "default": 0.008, "description": "Garment wall thickness for action='extract_garment_shell' (default 0.008)." },
        "hem_flare": { "type": "number", "minimum": 0.0, "default": 0.0, "description": "Optional bottom-hem radial flare for action='extract_garment_shell' (default 0.0)." },
        "auto_transfer_weights": { "type": "boolean", "default": true, "description": "Automatically transfer body skin weights onto extracted garment shell when a body rig is active (default true)." },
        "nodes": {
            "type": "array",
            "minItems": 1,
            "items": sdf_node_schema(),
            "description": "Ordered SDF primitive nodes for action='sdf_sculpt'."
        },
        "padding": { "type": "number", "minimum": 0.0, "default": 0.08, "description": "Extra SDF world padding for action='sdf_sculpt' (default 0.08)." },
        "project_to_surface": { "type": "boolean", "default": true, "description": "Enable damped Newton isosurface projection for action='sdf_sculpt' (default true)." },
        "ground_z": { "type": "boolean", "default": false, "description": "Shift sculpted mesh so min_z == 0.0 for action='sdf_sculpt' (default false)." },
        "socket_name": { "type": "string", "description": "Unique attachment socket name for action='add_socket'." },
        "local_translation": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Bone-local translation [x, y, z] for action='add_socket' (mutually exclusive with 'world_position')." },
        "world_position": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "World-space position [x, y, z] auto-converted into bone-local space for action='add_socket' (mutually exclusive with 'local_translation')." },
        "local_rotation_quat": { "type": "array", "items": { "type": "number" }, "minItems": 4, "maxItems": 4, "default": [0.0, 0.0, 0.0, 1.0], "description": "Optional bone-local unit quaternion [x, y, z, w] for action='add_socket'." },
        "asset_name": { "type": "string", "default": "character", "description": "Asset name inside MOLDPAK1 pack for action='export_skinned_moldpack' (default 'character') or action='compose_character' (default 'composed_character')." },
        "include_ragdoll": { "type": "boolean", "default": true, "description": "Include fitted ragdoll capsules in MOLDPAK1 extended skin (auto-fitting if not yet fitted) for action='export_skinned_moldpack' or action='compose_character'." },
        "include_sockets": { "type": "boolean", "default": true, "description": "Include authored attachment sockets in MOLDPAK1 extended skin for action='export_skinned_moldpack' or action='compose_character' (when composing from active session)." },
        "indexed": { "type": "boolean", "default": true, "description": "Emit streaming indexed MOLDPAK1 directory (default true) for action='export_skinned_moldpack'." }
    })
}

fn compose_attachment_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "description": "Attachment part name (e.g. 'tunic', 'helmet', 'hair')."
            },
            "glb_path": {
                "type": "string",
                "description": "Filesystem path to the attachment .glb file."
            },
            "rigid_bone_name": {
                "type": "string",
                "description": "Optional base skeleton bone name for 100% rigid attachment (required when the attachment GLB has no embedded skin)."
            },
            "allow_self_intersections": {
                "type": "boolean",
                "description": "Optional override to allow open/self-intersecting cards such as alpha-cutout hair (auto-enabled for AlphaMode::Mask double-sided GLBs when omitted)."
            }
        },
        "required": ["name", "glb_path"],
        "additionalProperties": false
    })
}

fn rig_and_skin_schema_part_f() -> Value {
    json!({
        "max_dihedral_deg": {
            "type": "number",
            "minimum": 1.0,
            "maximum": 85.0,
            "default": 38.0,
            "description": "Maximum dihedral angle in degrees between paired triangles for action='quad_retopo' (default 38.0)."
        },
        "planarity_flatten": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "default": 0.65,
            "description": "Iterative local quad coplanarity projection strength (0.0..=1.0, default 0.65) for action='quad_retopo'."
        },
        "preserve_symmetry_x": {
            "type": "boolean",
            "default": true,
            "description": "Couple symmetric (+X, -X) triangle pairs during action='quad_retopo' (default true)."
        },
        "auto_retransfer": {
            "type": "boolean",
            "default": true,
            "description": "Automatically retransfer active skin weights (preserving bones and clips) onto the retopologized mesh for action='quad_retopo' (default true)."
        },
        "body_glb_path": {
            "type": "string",
            "description": "Optional rigged base body .glb path for action='compose_character' (uses active session mesh, rig, materials, and embedded textures when omitted)."
        },
        "attachments": {
            "type": "array",
            "minItems": 1,
            "items": compose_attachment_schema(),
            "description": "Non-empty list of skinned or rigidly-attached garment/armor/hair .glb parts for action='compose_character'."
        },
        "atlas_opaque_materials": {
            "type": "boolean",
            "default": true,
            "description": "Pack opaque part materials into a single 4-map PBR atlas draw call while keeping AlphaMode::Mask slots separate for action='compose_character' (default true)."
        },
        "atlas_resolution": {
            "type": "integer",
            "minimum": 128,
            "maximum": 2048,
            "default": 512,
            "description": "Square resolution in pixels (128..=2048, default 512) of the packed opaque PBR atlas for action='compose_character'."
        },
        "export_moldpack_path": {
            "type": "string",
            "description": "Optional output indexed MOLDPAK1 (.moldpack) filesystem path for action='compose_character'."
        },
        "bone_names": {
            "type": "array",
            "minItems": 1,
            "items": { "type": "string" },
            "description": "Ordered root-to-tip bone names in the secondary-motion spring chain for action='bake_spring_chain'."
        },
        "spring_name": {
            "type": "string",
            "default": "spring_chain",
            "description": "Identifier for the spring chain config in action='bake_spring_chain' (default 'spring_chain')."
        },
        "output_clip_name": {
            "type": "string",
            "description": "Optional output clip name for action='bake_spring_chain' (replaces 'clip_name' in-place when omitted) or action='retarget_clip' (renames a single retargeted clip; disallowed with 'retarget_all=true')."
        },
        "stiffness": {
            "type": "number",
            "exclusiveMinimum": 0.0,
            "default": 18.0,
            "description": "Restoring spring stiffness (> 0, default 18.0) for action='bake_spring_chain'."
        },
        "damping": {
            "type": "number",
            "minimum": 0.0,
            "maximum": 1.0,
            "default": 0.18,
            "description": "Per-step velocity damping factor (0.0..=1.0, default 0.18) for action='bake_spring_chain'."
        },
        "wind": {
            "type": "array",
            "items": { "type": "number" },
            "minItems": 3,
            "maxItems": 3,
            "default": [0.0, 0.0, 0.0],
            "description": "World-space wind acceleration [wx, wy, wz] in m/s^2 (default [0.0, 0.0, 0.0]) for action='bake_spring_chain'."
        },
        "max_angle_rad": {
            "type": "number",
            "minimum": 0.0,
            "maximum": std::f64::consts::PI,
            "default": 0.65,
            "description": "Maximum swing cone half-angle in radians (0.0..=PI, default 0.65) for action='bake_spring_chain'."
        },
        "warmup_cycles": {
            "type": "integer",
            "minimum": 1,
            "maximum": 8,
            "default": 2,
            "description": "Full warmup loops before recording steady-state spring motion (1..=8, default 2) for action='bake_spring_chain'."
        }
    })
}

fn rig_and_skin_schema_part_g() -> Value {
    json!({
        "retarget_all": {
            "type": "boolean",
            "default": false,
            "description": "When true, retarget every animation clip in 'source_glb_path' in one call for action='retarget_clip' (default false; disallowed with 'clip_name' or 'output_clip_name')."
        },
        "scale_root_translation": {
            "type": "boolean",
            "default": true,
            "description": "Scale root-bone translation deltas proportionally to target/source root height for action='retarget_clip' (default true)."
        },
        "preserve_morph_weights": {
            "type": "boolean",
            "default": true,
            "description": "Copy morph target weight tracks whose names exist in the active rig for action='retarget_clip' (default true)."
        },
        "bone_map": {
            "type": "object",
            "additionalProperties": { "type": "string" },
            "description": "Optional explicit source_bone_name -> target_bone_name mapping overrides for action='retarget_clip'."
        }
    })
}

fn rig_and_skin_schema() -> Value {
    let mut props = Map::new();
    for part in [
        rig_and_skin_schema_part_a(),
        rig_and_skin_schema_part_b(),
        rig_and_skin_schema_part_c(),
        rig_and_skin_schema_part_d(),
        rig_and_skin_schema_part_e(),
        rig_and_skin_schema_part_f(),
        rig_and_skin_schema_part_g(),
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

pub(super) fn definitions() -> Vec<Value> {
    vec![tool_def(
        "rig_and_skin",
        "Build parametric organic character base meshes ('build_character_base': heroic/stylized/athletic/stout/quadruped in A-pose or T-pose with semantic anatomical face roles, sockets, and smooth organic shading), sculpt watertight smooth-blended SDF meshes ('sdf_sculpt'), convert triangle meshes to quad-dominant organic topology with optional automatic skin weight retransfer ('quad_retopo'), extract zero-poke-through double-walled garment shells with automatic body weight transfer ('extract_garment_shell'), auto-rig and linear-blend skin the active mesh with a skeleton preset ('biped', 'hero_biped', 'spine_chain', 'hinge') or custom world-space bones, smooth skin weights, transfer body-to-garment weights ('transfer_weights'), rigidly attach armor/helmets to a bone ('attach_rigid'), mirror L/R skin weights ('mirror_weights') and morph targets ('mirror_morph'), generate surface-snapped alpha-cutout or stylized clump hair/beard/eyebrows/fur ('add_hair'), author attachment sockets ('add_socket'), author geometry-validated STEP or procedural animation clips (including locomotion, combat, and reaction presets), retarget skeletal animation clips across proportions and skeleton tiers from a source GLB ('retarget_clip'), bake secondary spring-bone chain physics into clips ('bake_spring_chain'), author procedural (including 7 facial presets) or explicit sparse morph targets, evaluate pose/clip/morph deformation diagnostics, fit per-bone ragdoll/hitbox capsules ('fit_ragdoll'), SLERP-blend animation clips ('blend_clips'), extract root motion into in-place clips ('extract_root_motion'), solve analytic 2-bone IK ('solve_two_bone_ik'), compose a rigged body plus skinned/rigid garment, armor, and alpha-card hair parts into a single multi-material skinned character GLB and indexed MOLDPAK1 with optional opaque PBR atlasing ('compose_character'), export verified skinned glTF 2.0 (.glb) or extended streaming MOLDPAK1 (.moldpack with ragdoll & sockets via 'export_skinned_moldpack'), inspect rig state, or clear the active rig.",
        rig_and_skin_schema(),
        false,
    )]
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
        other => Err(format!(
            "invalid rig_and_skin anim_preset {other:?}; expected \"idle_breathe\", \"walk_cycle\", \"wind_sway\", \"hinge_swing\", \"attack_swing\", \"run_cycle\", \"jump_land\", \"crouch_idle\", \"dodge_roll\", \"sword_slash\", \"bow_draw\", \"hit_react\", or \"death_collapse\""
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

    let rev = session.document.revision();
    let report = with_validated_session_mesh(session, || {
        Ok(character_skin::auto_bind(mesh, rev, bones, &options)?)
    })?;
    let bone_count = report.definition.bones.len();
    let vertex_count = report.definition.binding.vertex_count;
    let average_influences_per_vertex = report.average_influences_per_vertex;
    let bone_summaries = report.bone_summaries;
    let had_prev_skin = session.character_skin.is_some();
    reconcile_sockets_for_skin(
        &mut session.character_sockets,
        &report.definition.bones,
        !had_prev_skin,
    )?;
    session.character_ragdoll = None;
    session.character_skin = Some(report.definition);

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "auto_rig",
        "revision": rev,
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
    let rev = session.document.revision();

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

    let updated = with_validated_session_mesh(session, || {
        character_skin::validate(mesh, rev, def)?;
        Ok(smooth_weights(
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
        )?)
    })?;

    let bone_count = updated.bones.len();
    let vertex_count = updated.binding.vertex_count;
    session.character_skin = Some(updated);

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
    let rev = session.document.revision();
    let ctx = with_validated_session_mesh(session, || {
        Ok(character_skin::DeformContext::new(mesh, rev, def)?)
    })?;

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
    };

    let mut updated = def.clone();
    if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == clip_name) {
        *existing = clip;
    } else {
        updated.clips.push(clip);
    }
    ctx.validate_definition(&updated)?;
    let clip_count = updated.clips.len();
    session.character_skin = Some(updated);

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
    let rev = session.document.revision();
    let ctx = with_validated_session_mesh(session, || {
        Ok(character_skin::DeformContext::new(mesh, rev, def)?)
    })?;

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
    session.character_skin = Some(updated);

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
    let rev = session.document.revision();
    let ctx = with_validated_session_mesh(session, || {
        Ok(character_skin::DeformContext::new(mesh, rev, def)?)
    })?;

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
    session.character_skin = Some(updated);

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
    let rev = session.document.revision();
    let ctx = with_validated_session_mesh(session, || {
        Ok(character_skin::DeformContext::new(mesh, rev, def)?)
    })?;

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
    let rev = session.document.revision();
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
    let bytes = with_validated_session_mesh(session, || {
        Ok(character_skin::glb_with_textures(
            mesh,
            rev,
            def,
            &export_options,
            &embedded_textures,
        )?)
    })?;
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
    let rev = session.document.revision();
    let valid_for_current_revision = with_validated_session_mesh(session, || {
        Ok(character_skin::validate(mesh, rev, def).is_ok())
    })?;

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
    let rev = session.document.revision();
    with_validated_session_mesh(session, || Ok(character_skin::validate(mesh, rev, def)?))?;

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

    let spec = with_validated_session_mesh(session, || {
        Ok(character_skin::fit_ragdoll_capsules(mesh, def, &opts)?)
    })?;
    session.character_ragdoll = Some(spec.clone());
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
    let rev = session.document.revision();
    let (out_name, clip_a_name, clip_b_name, alpha, key_count, duration_sec, updated) =
        with_validated_session_mesh(session, || {
            character_skin::validate(mesh, rev, def)?;

            let clip_a_name = require_str(args, "clip_a")?.trim().to_owned();
            let clip_b_name = require_str(args, "clip_b")?.trim().to_owned();
            let out_name = require_str(args, "clip_name")?.trim().to_owned();
            if out_name.is_empty() {
                return Err(
                    "rig_and_skin(action='blend_clips') 'clip_name' must be non-empty".into(),
                );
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
            let duration_sec = blended.keys.last().map_or(0.0, |k| k.time)
                - blended.keys.first().map_or(0.0, |k| k.time);

            let mut updated = def.clone();
            if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == out_name) {
                *existing = blended;
            } else {
                updated.clips.push(blended);
            }
            character_skin::validate(mesh, rev, &updated)?;
            Ok((
                out_name,
                clip_a_name,
                clip_b_name,
                alpha,
                key_count,
                duration_sec,
                updated,
            ))
        })?;
    let total_clips = updated.clips.len();
    session.character_skin = Some(updated);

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
    let rev = session.document.revision();
    let clip_name = require_str(args, "clip_name")?.trim().to_owned();
    let root_bone_index = optional_u32(args, "root_bone_index")?.unwrap_or(0) as usize;
    let replace_clip = optional_bool(args, "replace_clip", true)?;

    let (motion, updated_opt) = with_validated_session_mesh(session, || {
        character_skin::validate(mesh, rev, def)?;
        let clip = def
            .clips
            .iter()
            .find(|c| c.name == clip_name)
            .ok_or_else(|| {
                format!("rig_and_skin(action='extract_root_motion') unknown clip {clip_name:?}")
            })?;

        let extracted = character_skin::extract_root_motion(clip, root_bone_index)?;
        let updated_opt = if replace_clip {
            let mut updated = def.clone();
            if let Some(existing) = updated.clips.iter_mut().find(|c| c.name == clip_name) {
                *existing = extracted.in_place_clip;
            }
            character_skin::validate(mesh, rev, &updated)?;
            Some(updated)
        } else {
            None
        };
        Ok((extracted.motion, updated_opt))
    })?;
    if let Some(updated) = updated_opt {
        session.character_skin = Some(updated);
    }

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "extract_root_motion",
        "clip_name": clip_name,
        "root_bone_index": root_bone_index,
        "replaced_clip": replace_clip,
        "motion": {
            "total_translation": motion.total_translation,
            "horizontal_distance": motion.horizontal_distance,
            "vertical_delta": motion.vertical_delta,
            "duration_sec": motion.duration_sec,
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
            let src_import = import_glb(
        &src_bytes,
        &ImportOptions {
            allow_self_intersections: true,
            ..ImportOptions::default()
        },
    )?;
            let src_skin = src_import.skin.ok_or_else(|| {
                format!("source GLB {src_path:?} does not contain a skeletal skin definition")
            })?;
            let active_rev = session.document.revision();
            let (transferred_def, report, embedded_texture_count) =
                with_validated_session_mesh(session, || {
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
                        let _summary = character_skin::verify_skinned_glb(&bytes).map_err(|err| {
                            format!("transferred skinned GLB verification failed: {err}")
                        })?;
                        super::super::tools::write_bytes_atomic(Path::new(out_path), &bytes)?;
                    }
                    Ok((transferred_def, report, embedded_texture_count))
                })?;

            let bone_count = transferred_def.bones.len();
            let clip_count = transferred_def.clips.len();
            session.character_skin = Some(transferred_def);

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
            let active_rev = session.document.revision();
            let (transferred_def, report, embedded_texture_count) =
                with_validated_session_mesh(session, || {
                    character_skin::validate(active_mesh, active_rev, active_def)?;

                    let tgt_bytes = std::fs::read(tgt_path).map_err(|e| {
                        format!(
                            "rig_and_skin(action='transfer_weights') failed to read {tgt_path:?}: {e}"
                        )
                    })?;
                    let tgt_import = import_glb(&tgt_bytes, &ImportOptions::default())?;
                    mesh_model::spatial::remember_validated_mesh(&tgt_import.mesh);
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
                        let _summary = character_skin::verify_skinned_glb(&bytes).map_err(|err| {
                            format!("transferred skinned GLB verification failed: {err}")
                        })?;
                        super::super::tools::write_bytes_atomic(Path::new(out_path), &bytes)?;
                    }
                    Ok((transferred_def, report, embedded_texture_count))
                })?;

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
        let src_import = import_glb(
            &src_bytes,
            &ImportOptions {
                allow_self_intersections: true,
                ..ImportOptions::default()
            },
        )?;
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
    let rev = session.document.revision();
    let (def, resolved_index, resolved_name, embedded_texture_count) = with_validated_session_mesh(
        session,
        || {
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
                            "rig_and_skin(action='attach_rigid') 'bone_name' must be non-empty"
                                .into(),
                        );
                    }
                    let def =
                        character_skin::attach_rigid_to_bone_by_name(mesh, &bones, name, rev)?;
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
                let _summary = character_skin::verify_skinned_glb(&bytes).map_err(|err| {
                    format!("rigidly attached skinned GLB verification failed: {err}")
                })?;
                super::super::tools::write_bytes_atomic(Path::new(out_path), &bytes)?;
            }
            Ok((def, resolved_index, resolved_name, embedded_texture_count))
        },
    )?;

    let bound_vertices = def.binding.vertex_count;
    let bone_count = def.bones.len();
    let clip_count = def.clips.len();
    session.character_skin = Some(def);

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
    let rev = session.document.revision();
    with_validated_session_mesh(session, || Ok(character_skin::validate(mesh, rev, def)?))?;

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
    let (mirrored_def, report) = with_validated_session_mesh(session, || {
        Ok(character_skin::mirror_skin_weights(mesh, def, &opts)?)
    })?;
    session.character_skin = Some(mirrored_def);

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
    let rev = session.document.revision();
    let ctx = with_validated_session_mesh(session, || {
        Ok(character_skin::DeformContext::new(mesh, rev, def)?)
    })?;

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
    session.character_skin = Some(updated);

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
        let glb_bytes = mesh_model::spatial::with_intersection_audit_reuse(|| {
            // `build_character_hair` already strictly validated solid clumps, and alpha-cutout
            // cards intentionally allow open overlapping ribbons.
            mesh_model::spatial::remember_validated_mesh(&asset.mesh);
            export::glb_with_textures_named(
                &asset.mesh,
                &export_opts,
                &asset.embedded_textures,
                &asset_name,
            )
        })?;
        super::super::tools::write_bytes_atomic(Path::new(out_path), &glb_bytes)?;
        if !replace {
            return Ok(ToolSuccess::Json(json!({
                "status": "ok",
                "action": "add_hair",
                "hair_style": hair_style_str,
                "geometry_mode": geometry_mode_str,
                "strand_count": asset.strand_count,
                "triangle_count": asset.triangle_count,
                "is_alpha_masked": asset.is_alpha_masked,
                "snapped_to_surface": asset.snapped_to_surface,
                "embedded_textures": asset.embedded_textures.len(),
                "material_slot": 0,
                "export_glb_path": out_path,
                "rig_preserved": session.character_skin.is_some(),
            })));
        }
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

    mesh_model::spatial::with_intersection_audit_reuse(|| {
        if !session_has_alpha_mask_material(session) {
            mesh_model::spatial::remember_validated_mesh(session.document.mesh());
        }
        if !asset.is_alpha_masked && replace {
            mesh_model::spatial::remember_validated_mesh(&hair_mesh);
        }
        session
            .execute(Request::Apply {
                detail: ResponseDetail::Compact,
                request_id,
                expected_revision,
                commands: vec![DocumentCommand::Operation {
                    operation: Operation::Game(GameOperation::LoadMesh {
                        mesh: Box::new(hair_mesh),
                        replace,
                        allow_self_intersections: asset.is_alpha_masked,
                    }),
                    output_prefix: None,
                }],
            })
            .map_err(crate::mcp::tools::sanitize_mcp_error)
    })?;

    if replace {
        session.reset_game_asset_state();
    } else {
        session.lods.clear();
        session.colliders.clear();
        session.character_skin = None;
    }

    let mat_name = mat
        .name
        .clone()
        .unwrap_or_else(|| format!("hair_{hair_style_str}"));
    session.materials.insert(target_slot, mat);
    session.material_names.insert(mat_name, target_slot);
    for (uri, bytes) in embedded_textures {
        session.embedded_textures.insert(uri, bytes);
    }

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
            out.push(PackSocket {
                name: s.name.clone(),
                bone_index: bi as u32,
                bone_name: bones[bi].name.clone(),
                local_translation,
                local_rotation_quat: s.rotation_quat,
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

    let mut roles_map = Map::new();
    let mut selection_commands = Vec::with_capacity(res.role_faces.len());
    for (role, faces) in &res.role_faces {
        if !faces.is_empty() {
            selection_commands.push(DocumentCommand::SetSelection {
                name: role.clone(),
                selection: mesh_document::Selection::faces(faces.clone()),
            });
            roles_map.insert(format!("${role}"), json!(faces.len()));
        }
    }

    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("character_base");
    let effective_rig_preset_str = if archetype == CharacterArchetype::Quadruped {
        "spine_chain"
    } else {
        auto_rig_preset_str
    };
    let bone_count = mesh_model::spatial::with_intersection_audit_reuse(|| -> Result<usize> {
        if !session_has_alpha_mask_material(session) {
            mesh_model::spatial::remember_validated_mesh(session.document.mesh());
        }
        // `build_character_base` strictly validated `res.mesh`, and `apply_auto_smooth_in_place`
        // only sets face shading & edge crease metadata (0.0/1.0) without altering geometry.
        mesh_model::spatial::remember_validated_mesh(&res.mesh);

        let mut commands = Vec::with_capacity(1 + selection_commands.len());
        commands.push(DocumentCommand::Operation {
            operation: Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(res.mesh),
                replace: true,
                allow_self_intersections: false,
            }),
            output_prefix: None,
        });
        commands.extend(selection_commands);

        session
            .execute(Request::Apply {
                detail: ResponseDetail::Compact,
                request_id,
                expected_revision,
                commands,
            })
            .map_err(crate::mcp::tools::sanitize_mcp_error)?;

        session.reset_game_asset_state();

        let mut bone_count = 0usize;
        if auto_rig {
            let mesh = session.document.mesh();
            let rev = session.document.revision();
            let (rig_preset, chain_len) = if archetype == CharacterArchetype::Quadruped {
                (character_skin::RigPreset::SpineChain, Some(6))
            } else {
                (biped_preset, None)
            };
            let bones = character_skin::preset_bones(mesh, rig_preset, chain_len)?;
            let report = character_skin::auto_bind(
                mesh,
                rev,
                bones,
                &character_skin::AutoSkinOptions::default(),
            )?;
            bone_count = report.definition.bones.len();
            session.character_skin = Some(report.definition);
        }
        Ok(bone_count)
    })?;

    let pack_sockets = character_sockets_to_pack_sockets(
        &res.sockets,
        session.character_skin.as_ref().map(|d| d.bones.as_slice()),
    )?;
    session.character_sockets = pack_sockets.clone();

    let mut out = json!({
        "status": "ok",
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
    let body_rev = session.document.revision();
    let body_strict_valid = !session_has_alpha_mask_material(session);
    mesh_model::spatial::with_intersection_audit_reuse(|| {
        if body_strict_valid {
            mesh_model::spatial::remember_validated_mesh(&body_mesh);
        }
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
        // `extract_garment_shell` strictly validated `shell.mesh` before returning.
        mesh_model::spatial::remember_validated_mesh(&shell.mesh);
        let shell_mesh_for_export = shell.mesh.clone();

        if replace {
            let expected_revision = session.document.revision();
            let request_id = session.next_mcp_request_id("garment_shell");
            session
                .execute(Request::Apply {
                    detail: ResponseDetail::Compact,
                    request_id,
                    expected_revision,
                    commands: vec![DocumentCommand::Operation {
                        operation: Operation::Game(GameOperation::LoadMesh {
                            mesh: Box::new(shell.mesh),
                            replace: true,
                            allow_self_intersections: false,
                        }),
                        output_prefix: None,
                    }],
                })
                .map_err(crate::mcp::tools::sanitize_mcp_error)?;
            session.lods.clear();
            session.colliders.clear();
            session.character_ragdoll = None;
        }

        let target_rev = if replace {
            session.document.revision()
        } else {
            0
        };
        let transferred_skin = if let Some(ref bskin) = body_skin {
            let target_mesh = if replace {
                session.document.mesh()
            } else {
                &shell_mesh_for_export
            };
            let (skin_def, _report) = character_skin::transfer_skin_weights(
                &body_mesh,
                bskin,
                target_mesh,
                target_rev,
                &character_skin::WeightTransferOptions::default(),
            )?;
            Some(skin_def)
        } else {
            None
        };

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
                        let _summary = character_skin::verify_skinned_glb(&b).map_err(|err| {
                            format!("garment skinned GLB verification failed: {err}")
                        })?;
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

        if replace {
            session.character_skin = transferred_skin;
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
    })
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

    let mut opts = SdfBlendOptions::default();
    if let Some(r) = optional_u32(args, "resolution")? {
        if !(12..=64).contains(&r) {
            return Err(format!(
                "rig_and_skin(action='sdf_sculpt') 'resolution' must be in 12..=64 (got {r})"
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

    let mut res = build_sdf_blend_mesh(&nodes, &opts)?;
    apply_auto_smooth_in_place(&mut res.mesh, auto_smooth_deg)?;

    let mut labels_map = Map::new();
    let mut selection_commands = Vec::with_capacity(res.node_labels.len());
    for (lbl, faces) in &res.node_labels {
        if !faces.is_empty() {
            selection_commands.push(DocumentCommand::SetSelection {
                name: lbl.clone(),
                selection: mesh_document::Selection::faces(faces.clone()),
            });
            labels_map.insert(format!("${lbl}"), json!(faces.len()));
        }
    }

    let expected_revision = session.document.revision();
    let request_id = session.next_mcp_request_id("sdf_sculpt");
    mesh_model::spatial::with_intersection_audit_reuse(|| {
        if !session_has_alpha_mask_material(session) {
            mesh_model::spatial::remember_validated_mesh(session.document.mesh());
        }
        // `build_sdf_blend_mesh` strictly validated `res.mesh`, and `apply_auto_smooth_in_place`
        // only updates shading & crease metadata (0.0/1.0).
        mesh_model::spatial::remember_validated_mesh(&res.mesh);

        let mut commands = Vec::with_capacity(1 + selection_commands.len());
        commands.push(DocumentCommand::Operation {
            operation: Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(res.mesh),
                replace: true,
                allow_self_intersections: false,
            }),
            output_prefix: None,
        });
        commands.extend(selection_commands);

        session
            .execute(Request::Apply {
                detail: ResponseDetail::Compact,
                request_id,
                expected_revision,
                commands,
            })
            .map_err(crate::mcp::tools::sanitize_mcp_error)
    })?;

    session.reset_game_asset_state();

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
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

fn call_add_socket(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.document.revision();
    with_validated_session_mesh(session, || Ok(character_skin::validate(mesh, rev, def)?))?;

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

    if let Some(existing) = session
        .character_sockets
        .iter_mut()
        .find(|s| s.name == socket_name)
    {
        *existing = socket;
    } else {
        session.character_sockets.push(socket);
    }
    session
        .character_sockets
        .sort_by(|a, b| a.name.cmp(&b.name));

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
    let mesh_strict_valid = !session_has_alpha_mask_material(session);
    let (mut asset, ragdoll_capsules) =
        mesh_model::spatial::with_intersection_audit_reuse(|| -> Result<_> {
            let mesh = session.document.mesh();
            let rev = session.document.revision();
            if mesh_strict_valid {
                mesh_model::spatial::remember_validated_mesh(mesh);
            }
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
                    session.character_ragdoll = Some(fitted.clone());
                    fitted
                };
                spec.capsules
                    .iter()
                    .map(PackRagdollCapsule::from_bone_capsule)
                    .collect()
            } else {
                Vec::new()
            };

            let cur_rev = session.document.revision();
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

            let asset = pack_asset_from_mesh(
                asset_name,
                session.document.mesh(),
                &lod_entries,
                &collider_entries,
                &session.materials,
                &session.embedded_textures,
                Some(&def),
            )?;
            Ok((asset, ragdoll_capsules))
        })?;

    let mut sockets: Vec<PackSocket> = if include_sockets {
        session.character_sockets.clone()
    } else {
        Vec::new()
    };
    sockets.sort_by(|a, b| a.name.cmp(&b.name));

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

    let hdr = MoldPack::verify_checksum(&bytes)?;
    if indexed {
        let idx = MoldPack::inspect_index(&bytes)?;
        if idx.assets.len() != 1 {
            return Err(
                "exported skinned MOLDPAK1 verification failed: unexpected asset count".into(),
            );
        }
    } else if hdr.asset_count != 1 {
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
        if let Some(hit) = hit_opt {
            mapped_old_fids.push((new_fid, hit.face));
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
    let old_rev = session.document.revision();
    let old_strict_valid = !session_has_alpha_mask_material(session);
    let old_selections = session.document.content().selections.clone();
    mesh_model::spatial::with_intersection_audit_reuse(|| {
        if old_strict_valid {
            mesh_model::spatial::remember_validated_mesh(&old_mesh);
        }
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
        // `quad_retopo_mesh` strictly validated `res.mesh` before returning.
        mesh_model::spatial::remember_validated_mesh(&res.mesh);
        let remapped_sels =
            remap_face_selections_after_retopo(&old_mesh, &res.mesh, &old_selections)?;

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
        session
            .execute(Request::Apply {
                detail: ResponseDetail::Compact,
                request_id,
                expected_revision,
                commands,
            })
            .map_err(crate::mcp::tools::sanitize_mcp_error)?;

        session.lods.clear();
        session.colliders.clear();
        session.character_ragdoll = None;

        let (weights_retransferred, bones) = if let Some(ref src_skin) = old_skin {
            let new_rev = session.document.revision();
            let (transferred_def, _report) = character_skin::transfer_skin_weights(
                &old_mesh,
                src_skin,
                session.document.mesh(),
                new_rev,
                &character_skin::WeightTransferOptions::default(),
            )?;
            let bone_count = transferred_def.bones.len();
            session.character_skin = Some(transferred_def);
            (true, bone_count)
        } else {
            session.character_skin = None;
            (false, 0)
        };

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
    })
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
        let active_rev = session.document.revision();
        with_validated_session_mesh(session, || {
            Ok(character_skin::validate(
                active_mesh,
                active_rev,
                active_def,
            )?)
        })?;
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
    let body_strict_valid = !body_part.allow_self_intersections
        && (body_glb_path.is_some() || !session_has_alpha_mask_material(session));
    let res = mesh_model::spatial::with_intersection_audit_reuse(|| {
        if body_strict_valid {
            mesh_model::spatial::remember_validated_mesh(&body_part.mesh);
        }
        for att in &att_parts {
            if !att.allow_self_intersections {
                mesh_model::spatial::remember_validated_mesh(&att.mesh);
            }
        }
        compose_skinned_character(&body_part, &att_parts, &opts)
    })?;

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
    let rev = session.document.revision();
    with_validated_session_mesh(session, || Ok(character_skin::validate(mesh, rev, def)?))?;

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
    with_validated_session_mesh(session, || {
        Ok(character_skin::validate(mesh, rev, &updated)?)
    })?;
    let total_clips = updated.clips.len();
    session.character_skin = Some(updated);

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
    require_ordinary_mode(session, "rig_and_skin")?;
    let target_def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.document.revision();
    with_validated_session_mesh(session, || {
        Ok(character_skin::validate(mesh, rev, target_def)?)
    })?;

    let source_glb_path = require_str(args, "source_glb_path")?.trim().to_owned();
    if source_glb_path.is_empty() {
        return Err(
            "rig_and_skin(action='retarget_clip') 'source_glb_path' must be non-empty".into(),
        );
    }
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

    let src_bytes = std::fs::read(&source_glb_path).map_err(|e| {
        format!("rig_and_skin(action='retarget_clip') failed to read {source_glb_path:?}: {e}")
    })?;
    let src_import = import_glb(
        &src_bytes,
        &ImportOptions {
            allow_self_intersections: true,
            ..ImportOptions::default()
        },
    )?;
    let src_def = src_import.skin.ok_or_else(|| {
        format!("source GLB {source_glb_path:?} does not contain a skeletal skin definition")
    })?;
    if src_def.clips.is_empty() {
        return Err(format!(
            "source GLB {source_glb_path:?} does not contain any animation clips to retarget"
        )
        .into());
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
                    "rig_and_skin(action='retarget_clip') unknown source clip {name:?} in {source_glb_path:?} (available: {available:?})"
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
            character_skin::retarget_clip(&src_def.bones, target_def, src_clip, &opts)?;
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
    session.character_skin = Some(updated);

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

fn call_clear(session: &mut Session) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    session.character_skin = None;
    session.character_ragdoll = None;
    session.character_sockets.clear();
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "clear",
        "cleared": true,
    })))
}

pub(super) fn call_rig_tool(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    if name != "rig_and_skin" {
        return Err(format!("unknown rig modeling tool {name:?}").into());
    }
    match require_str(args, "action")? {
        "auto_rig" => call_auto_rig(session, args),
        "smooth_weights" => call_smooth_weights(session, args),
        "add_clip" => call_add_clip(session, args),
        "add_procedural_clip" => call_add_procedural_clip(session, args),
        "add_morph_target" => call_add_morph_target(session, args),
        "test_pose" => call_test_pose(session, args),
        "fit_ragdoll" => call_fit_ragdoll(session, args),
        "blend_clips" => call_blend_clips(session, args),
        "extract_root_motion" => call_extract_root_motion(session, args),
        "solve_two_bone_ik" => call_solve_two_bone_ik(args),
        "transfer_weights" => call_transfer_weights(session, args),
        "attach_rigid" => call_attach_rigid(session, args),
        "mirror_weights" => call_mirror_weights(session, args),
        "mirror_morph" => call_mirror_morph(session, args),
        "add_hair" => call_add_hair(session, args),
        "build_character_base" => call_build_character_base(session, args),
        "extract_garment_shell" => call_extract_garment_shell(session, args),
        "sdf_sculpt" => call_sdf_sculpt(session, args),
        "add_socket" => call_add_socket(session, args),
        "quad_retopo" => call_quad_retopo(session, args),
        "compose_character" => call_compose_character(session, args),
        "bake_spring_chain" => call_bake_spring_chain(session, args),
        "retarget_clip" => call_retarget_clip(session, args),
        "export_skinned_glb" => call_export_skinned_glb(session, args),
        "export_skinned_moldpack" => call_export_skinned_moldpack(session, args),
        "inspect" => call_inspect(session),
        "clear" => call_clear(session),
        other => Err(format!(
            "invalid rig_and_skin action {other:?}; expected \"auto_rig\", \"smooth_weights\", \"add_clip\", \"add_procedural_clip\", \"add_morph_target\", \"test_pose\", \"fit_ragdoll\", \"blend_clips\", \"extract_root_motion\", \"solve_two_bone_ik\", \"transfer_weights\", \"attach_rigid\", \"mirror_weights\", \"mirror_morph\", \"add_hair\", \"build_character_base\", \"extract_garment_shell\", \"sdf_sculpt\", \"add_socket\", \"quad_retopo\", \"compose_character\", \"bake_spring_chain\", \"retarget_clip\", \"export_skinned_glb\", \"export_skinned_moldpack\", \"inspect\", or \"clear\""
        )
        .into()),
    }
}
