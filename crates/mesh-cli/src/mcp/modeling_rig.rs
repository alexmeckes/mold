//! Phase 16 flat rigging, auto-skinning, animation, pose verification & skinned GLB export MCP verb (`rig_and_skin`).
use super::*;
use mesh_model::{
    assembly::Frame,
    character_skin,
    character_weights::{WeightNormalization, WeightSmooth, smooth_weights},
    game::{GameOperation, HairGeometryMode, HairOptions, HairStyle, build_character_hair, export},
    import::{ImportOptions, import_glb},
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
                "export_skinned_glb",
                "inspect",
                "clear"
            ],
            "description": "Rigging and skinning action to execute."
        },
        "preset": {
            "type": "string",
            "enum": ["biped", "spine_chain", "hinge"],
            "description": "Skeleton preset for action='auto_rig' (mutually exclusive with custom 'bones' array) or optional skeleton preset for action='attach_rigid' when no rig is active."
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
            "description": "Automatic weight smoothing iterations for action='auto_rig' (default 4) or action='transfer_weights' (default 2, max 16)."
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
                "attack_swing"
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
            "description": "Named animation clip for action='test_pose', 'extract_root_motion', output name for 'blend_clips', or optional custom clip name for 'add_procedural_clip'."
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
            "description": "Output filesystem path for action='export_skinned_glb'."
        }
    })
}

fn rig_and_skin_schema_part_c() -> Value {
    json!({
        "source_glb_path": {
            "type": "string",
            "description": "Path to a rigged source body .glb whose skin weights are transferred onto the active mesh for action='transfer_weights' (mutually exclusive with 'target_glb_path')."
        },
        "target_glb_path": {
            "type": "string",
            "description": "Path to a target garment .glb onto which the active session's skin weights are transferred for action='transfer_weights' (mutually exclusive with 'source_glb_path')."
        },
        "export_glb_path": {
            "type": "string",
            "description": "Optional output .glb path for action='transfer_weights' (skinned target) or action='add_hair' (standalone hair asset)."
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
            "description": "Copy skeletal animation clips from source skin during action='transfer_weights' (default true)."
        },
        "bone_name": {
            "type": "string",
            "description": "Target bone name for action='attach_rigid' (mutually exclusive with 'bone_index')."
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
            "default": false,
            "description": "Replace the active mesh with the generated hair (true) or append hair with a fresh material slot (false, default) for action='add_hair'."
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
            "type": "number",
            "minimum": 0.0,
            "maximum": 2.0,
            "description": "Optional gravity droop strength (0.0..=2.0) for action='add_hair'."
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

fn rig_and_skin_schema() -> Value {
    let mut props = Map::new();
    for part in [
        rig_and_skin_schema_part_a(),
        rig_and_skin_schema_part_b(),
        rig_and_skin_schema_part_c(),
        rig_and_skin_schema_part_d(),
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
        "Auto-rig and linear-blend skin the active mesh with a skeleton preset ('biped', 'spine_chain', 'hinge') or custom world-space bones, smooth skin weights, transfer body-to-garment weights ('transfer_weights'), rigidly attach armor/helmets to a bone ('attach_rigid'), mirror L/R skin weights ('mirror_weights') and morph targets ('mirror_morph'), generate surface-snapped alpha-cutout or stylized clump hair/beard/eyebrows/fur ('add_hair'), author geometry-validated STEP or procedural animation clips, author procedural (including 7 facial presets) or explicit sparse morph targets, evaluate pose/clip/morph deformation diagnostics, fit per-bone ragdoll/hitbox capsules ('fit_ragdoll'), SLERP-blend animation clips ('blend_clips'), extract root motion into in-place clips ('extract_root_motion'), solve analytic 2-bone IK ('solve_two_bone_ik'), export verified skinned glTF 2.0 (.glb) files, inspect rig state, or clear the active rig.",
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

fn parse_preset(name: &str) -> Result<character_skin::RigPreset> {
    match name {
        "biped" => Ok(character_skin::RigPreset::Biped),
        "spine_chain" => Ok(character_skin::RigPreset::SpineChain),
        "hinge" => Ok(character_skin::RigPreset::Hinge),
        other => Err(format!(
            "invalid rig_and_skin preset {other:?}; expected \"biped\", \"spine_chain\", or \"hinge\""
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
        other => Err(format!(
            "invalid rig_and_skin anim_preset {other:?}; expected \"idle_breathe\", \"walk_cycle\", \"wind_sway\", \"hinge_swing\", or \"attack_swing\""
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
    let report = character_skin::auto_bind(mesh, rev, bones, &options)?;
    let bone_count = report.definition.bones.len();
    let vertex_count = report.definition.binding.vertex_count;
    let average_influences_per_vertex = report.average_influences_per_vertex;
    let bone_summaries = report.bone_summaries;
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
    let bytes = character_skin::glb(mesh, rev, def, &export_options)?;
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

fn call_fit_ragdoll(session: &Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.document.revision();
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
        session.character_skin = Some(updated);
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
            let active_rev = session.document.revision();
            let (transferred_def, report) = character_skin::transfer_skin_weights(
                &src_import.mesh,
                &src_skin,
                active_mesh,
                active_rev,
                &opts,
            )?;

            if let Some(out_path) = export_glb_path {
                let export_options = export::Options {
                    materials: session.materials.clone(),
                    pivot: [0.0; 3],
                };
                let bytes = character_skin::glb(
                    active_mesh,
                    active_rev,
                    &transferred_def,
                    &export_options,
                )?;
                let _summary = character_skin::verify_skinned_glb(&bytes)
                    .map_err(|err| format!("transferred skinned GLB verification failed: {err}"))?;
                super::super::tools::write_bytes_atomic(Path::new(out_path), &bytes)?;
            }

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
            }
            Ok(ToolSuccess::Json(out))
        }
        (None, Some(tgt_path)) => {
            let active_def = active_skin(session)?;
            let active_mesh = session.document.mesh();
            let active_rev = session.document.revision();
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

            if let Some(out_path) = export_glb_path {
                let export_options = export::Options {
                    materials: tgt_import.materials,
                    pivot: [0.0; 3],
                };
                let bytes = character_skin::glb(
                    &tgt_import.mesh,
                    0,
                    &transferred_def,
                    &export_options,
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

    let bones = if let Some(preset_name) = optional_str(args, "preset")? {
        let preset = parse_preset(preset_name)?;
        let chain_bones = parse_chain_bones_opt(args)?;
        character_skin::preset_bones(mesh, preset, chain_bones)?
    } else if let Some(def) = session.character_skin.as_ref() {
        def.bones.clone()
    } else {
        return Err(
            "rig_and_skin(action='attach_rigid') requires an active rig or 'preset' (\"biped\", \"spine_chain\", or \"hinge\")"
                .into(),
        );
    };

    let bone_name_arg = optional_str(args, "bone_name")?.map(str::trim);
    let bone_index_arg = optional_u32(args, "bone_index")?;
    let rev = session.document.revision();
    let (def, resolved_index, resolved_name) = match (bone_name_arg, bone_index_arg) {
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

    let bound_vertices = def.binding.vertex_count;
    session.character_skin = Some(def);

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "action": "attach_rigid",
        "bone_index": resolved_index,
        "bone_name": resolved_name,
        "bound_vertices": bound_vertices,
    })))
}

fn call_mirror_weights(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    let def = active_skin(session)?;
    let mesh = session.document.mesh();
    let rev = session.document.revision();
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
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;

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

fn call_clear(session: &mut Session) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "rig_and_skin")?;
    session.character_skin = None;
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
        "export_skinned_glb" => call_export_skinned_glb(session, args),
        "inspect" => call_inspect(session),
        "clear" => call_clear(session),
        other => Err(format!(
            "invalid rig_and_skin action {other:?}; expected \"auto_rig\", \"smooth_weights\", \"add_clip\", \"add_procedural_clip\", \"add_morph_target\", \"test_pose\", \"fit_ragdoll\", \"blend_clips\", \"extract_root_motion\", \"solve_two_bone_ik\", \"transfer_weights\", \"attach_rigid\", \"mirror_weights\", \"mirror_morph\", \"add_hair\", \"export_skinned_glb\", \"inspect\", or \"clear\""
        )
        .into()),
    }
}
