//! Phase 18 flat procedural PBR material synthesis MCP verb (`synthesize_material`).
use super::*;
use mesh_model::game::{
    BeltPaintSpec, CharacterPaintPreset, CharacterPaintSpec, CharacterZoneMaterial,
    CharacterZoneRule, CharacterZoneTarget, Edit as GameEdit, FacialPaintSpec, GameOperation,
    MAX_BAKE_SIZE, MaterialGraph, MaterialGraphOptions, evaluate_material_graph,
    export::TextureReference,
    synth::{
        DecalSpec, MaterialPreset, MaterialSynthOptions, TopCoatKind,
        apply_synthesized_maps_to_material, synthesize_pbr_material,
    },
    synthesize_character_pbr,
};
use std::path::PathBuf;

pub(super) fn is_synth_tool(name: &str) -> bool {
    name == "synthesize_material"
}

fn decal_item_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "kind": {
                "type": "string",
                "enum": [
                    "bolt_ring",
                    "vent_grille",
                    "warning_stripe",
                    "crack_impact",
                    "scorch_mark",
                    "carved_rune",
                    "panel_seam"
                ],
                "description": "Procedural 3D-projected PBR decal stamp style."
            },
            "position": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "Object-space [x, y, z] projection center of the decal."
            },
            "normal": {
                "type": "array",
                "items": { "type": "number" },
                "minItems": 3,
                "maxItems": 3,
                "description": "Object-space [nx, ny, nz] outward projection direction (non-zero)."
            },
            "radius": {
                "type": "number",
                "exclusiveMinimum": 0.0,
                "maximum": 10000.0,
                "default": 0.25,
                "description": "Projected decal radius in object units (0.0 < radius <= 10000.0, default 0.25)."
            },
            "rotation_deg": {
                "type": "number",
                "default": 0.0,
                "description": "In-plane rotation around the decal normal in degrees (default 0.0)."
            },
            "depth": {
                "type": "number",
                "minimum": -1.0,
                "maximum": 1.0,
                "default": 0.5,
                "description": "Relief depth multiplier in -1.0..=1.0 (default 0.5)."
            },
            "opacity": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "default": 1.0,
                "description": "Decal blend opacity in 0.0..=1.0 (default 1.0)."
            },
            "color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3,
                "description": "Optional linear [r, g, b] color override in 0..=1."
            },
            "metallic": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "description": "Optional metallic override in 0..=1."
            },
            "roughness": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "description": "Optional roughness override in 0..=1."
            }
        },
        "required": ["kind", "position", "normal"],
        "additionalProperties": false
    })
}

fn character_zone_item_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "name": {
                "type": "string",
                "description": "Optional human-readable zone rule label."
            },
            "role": {
                "type": "string",
                "description": "Optional single named face selection role (e.g. 'head', '$torso'). Mutually exclusive with 'roles' and height bands."
            },
            "roles": {
                "type": "array",
                "items": { "type": "string" },
                "minItems": 1,
                "description": "Optional list of named face selection roles (e.g. ['$torso', '$pelvis']). Mutually exclusive with 'role' and height bands."
            },
            "z_min_frac": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "description": "Optional normalized lower height fraction in 0..=1 for a vertical height-band zone."
            },
            "z_max_frac": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "description": "Optional normalized upper height fraction in 0..=1 for a vertical height-band zone."
            },
            "blend_width": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 0.5,
                "default": 0.02,
                "description": "Optional vertical transition blend width in normalized height units (default 0.02)."
            },
            "material_kind": {
                "type": "string",
                "enum": [
                    "skin",
                    "woven_cloth",
                    "stitched_leather",
                    "forged_metal",
                    "fur_coat",
                    "custom_pbr"
                ],
                "description": "Procedural 3D-space material shader for this zone."
            },
            "color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3,
                "description": "Linear [r, g, b] primary color in 0..=1."
            },
            "tone": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3,
                "description": "Linear [r, g, b] skin base tone in 0..=1 (for material_kind='skin')."
            },
            "albedo": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3,
                "description": "Linear [r, g, b] albedo color in 0..=1 (for material_kind='custom_pbr')."
            },
            "warmth": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "description": "Subsurface skin warmth in 0..=1 (for material_kind='skin')."
            },
            "roughness": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "description": "Surface roughness in 0..=1."
            },
            "metallic": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "description": "Metallic factor in 0..=1 (for forged_metal or custom_pbr)."
            },
            "weave_scale": {
                "type": "number",
                "exclusiveMinimum": 0.0,
                "maximum": 512.0,
                "description": "Cloth weave frequency scale (for material_kind='woven_cloth')."
            },
            "stitch_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3,
                "description": "Linear [r, g, b] stitch thread color in 0..=1 (for material_kind='stitched_leather')."
            },
            "wear": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "description": "Edge wear amount in 0..=1 (for material_kind='forged_metal')."
            },
            "primary_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3,
                "description": "Linear [r, g, b] primary fur coat color in 0..=1 (for material_kind='fur_coat')."
            },
            "belly_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3,
                "description": "Linear [r, g, b] ventral belly fur color in 0..=1 (for material_kind='fur_coat')."
            },
            "accent_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3,
                "description": "Linear [r, g, b] dorsal saddle/tip accent fur color in 0..=1 (for material_kind='fur_coat')."
            },
            "strand_scale": {
                "type": "number",
                "exclusiveMinimum": 0.0,
                "maximum": 512.0,
                "description": "Fur strand spatial frequency scale (for material_kind='fur_coat')."
            },
            "noise_strength": {
                "type": "number",
                "minimum": 0.0,
                "maximum": 1.0,
                "description": "Procedural variation strength in 0..=1 (for material_kind='custom_pbr')."
            }
        },
        "required": ["material_kind"],
        "additionalProperties": false
    })
}

fn facial_paint_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "enabled": { "type": "boolean" },
            "iris_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3
            },
            "brow_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3
            },
            "lip_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3
            },
            "eye_z_frac": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
            "eye_half_spacing_frac": { "type": "number", "minimum": 0.005, "maximum": 0.25 },
            "war_paint_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3
            }
        },
        "additionalProperties": false
    })
}

fn belt_paint_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "enabled": { "type": "boolean" },
            "z_frac": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
            "half_width_frac": { "type": "number", "minimum": 0.002, "maximum": 0.25 },
            "leather_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3
            },
            "buckle_color": {
                "type": "array",
                "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                "minItems": 3,
                "maxItems": 3
            }
        },
        "additionalProperties": false
    })
}

pub(super) fn definitions() -> Vec<Value> {
    vec![tool_def(
        "synthesize_material",
        "Synthesize a complete procedural PBR texture set (albedo, metallic-roughness, tangent-space normal, ambient occlusion, and optional emissive PNGs) onto UV0 from single-material presets (painted_metal, brushed_metal, weathered_stone, wood_grain, concrete, scifi_panel), multi-zone character_preset painting (frontier_ranger, armored_knight, stylized_hero, timber_wolf, custom), OR a custom composable procedural material_graph DAG ({ nodes, output }), auto-unwrapping missing UVs, preserving active character rigs, binding and embedding textures on the target material slot for clean GLB export, and optionally writing PNG files to output_dir.",
        json!({
            "type": "object",
            "properties": {
                "preset": {
                    "type": "string",
                    "enum": [
                        "painted_metal",
                        "brushed_metal",
                        "weathered_stone",
                        "wood_grain",
                        "concrete",
                        "scifi_panel"
                    ],
                    "description": "Single-material procedural PBR preset to synthesize (mutually exclusive with 'character_preset' and 'material_graph')."
                },
                "character_preset": {
                    "type": "string",
                    "enum": [
                        "frontier_ranger",
                        "armored_knight",
                        "stylized_hero",
                        "timber_wolf",
                        "custom"
                    ],
                    "description": "Multi-zone character PBR painting preset (mutually exclusive with 'preset' and 'material_graph')."
                },
                "material_graph": {
                    "type": "object",
                    "description": "Composable procedural MaterialGraph DAG ({ nodes: { name: MatNode }, output: OutputPbrPins }) evaluated onto UV0 (mutually exclusive with 'preset' and 'character_preset')."
                },
                "use_named_roles": {
                    "type": "boolean",
                    "default": true,
                    "description": "When using 'character_preset', automatically collect active document named face selections (e.g. head, face, neck, chest, torso, pelvis, arm_l/r, hand_l/r, leg_l/r, foot_l/r, tail) as anatomical paint roles (default true)."
                },
                "zones": {
                    "type": "array",
                    "maxItems": 32,
                    "description": "Optional ordered multi-zone override rules layered onto the character_preset.",
                    "items": character_zone_item_schema()
                },
                "facial_paint": {
                    "description": "Optional facial feature overlay overrides (eyes, brows, lips, war paint) for character_preset mode.",
                    "type": "object",
                    "properties": facial_paint_schema()["properties"].clone(),
                    "additionalProperties": false
                },
                "belt": {
                    "description": "Optional leather waist belt and metallic buckle overlay overrides for character_preset mode.",
                    "type": "object",
                    "properties": belt_paint_schema()["properties"].clone(),
                    "additionalProperties": false
                },
                "material_name": {
                    "type": "string",
                    "description": "Material slot name to create or update and bind synthesized textures to (defaults to preset or character_preset name)."
                },
                "target": {
                    "type": "string",
                    "default": "all",
                    "description": "Face target to assign the synthesized material slot to: 'all' (default) or a '$role' / named face selection."
                },
                "resolution": {
                    "type": "integer",
                    "minimum": 64,
                    "maximum": 4096,
                    "default": 256,
                    "description": "Square output texture resolution in pixels (64..=1024 for CPU presets, 64..=4096 for material_graph or use_gpu=true, default 256)."
                },
                "scale": {
                    "type": "number",
                    "minimum": 0.1,
                    "maximum": 64.0,
                    "default": 4.0,
                    "description": "Procedural pattern spatial frequency scale (0.1..=64.0, default 4.0)."
                },
                "seed": {
                    "type": "integer",
                    "minimum": 0,
                    "default": 42,
                    "description": "Deterministic procedural synthesis seed (default 42)."
                },
                "base_color": {
                    "type": "array",
                    "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                    "minItems": 3,
                    "maxItems": 3,
                    "description": "Optional linear [r, g, b] primary color override in 0..=1."
                },
                "secondary_color": {
                    "type": "array",
                    "items": { "type": "number", "minimum": 0.0, "maximum": 1.0 },
                    "minItems": 3,
                    "maxItems": 3,
                    "description": "Optional linear [r, g, b] secondary/wear/grime/grain color override in 0..=1."
                },
                "wear_amount": {
                    "type": "number",
                    "minimum": 0.0,
                    "maximum": 1.0,
                    "default": 0.45,
                    "description": "Edge wear and chipping intensity in 0..=1 (default 0.45)."
                },
                "grime_amount": {
                    "type": "number",
                    "minimum": 0.0,
                    "maximum": 1.0,
                    "default": 0.35,
                    "description": "Crevice dirt and weathering intensity in 0..=1 (default 0.35)."
                },
                "bump_strength": {
                    "type": "number",
                    "minimum": 0.0,
                    "maximum": 2.0,
                    "default": 0.35,
                    "description": "Tangent-space micro-bump normal strength in 0..=2 (default 0.35 for single-material preset, 0.18 for character_preset)."
                },
                "roughness_bias": {
                    "type": "number",
                    "minimum": -0.5,
                    "maximum": 0.5,
                    "default": 0.0,
                    "description": "Additive roughness bias in -0.5..=0.5 (default 0.0)."
                },
                "ao_samples": {
                    "type": "integer",
                    "minimum": 4,
                    "maximum": 64,
                    "default": 12,
                    "description": "Hemisphere ambient occlusion ray samples per texel (4..=64, default 12)."
                },
                "dilation_px": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": 16,
                    "default": 4,
                    "description": "UV island gutter dilation radius in pixels (0..=16, default 4)."
                },
                "top_coat": {
                    "type": "string",
                    "enum": ["snow", "moss", "dust", "rust_streaks"],
                    "description": "Optional directional top-coat weathering layer (snow, moss, dust, or rust_streaks)."
                },
                "top_coat_amount": {
                    "type": "number",
                    "minimum": 0.0,
                    "maximum": 1.0,
                    "default": 0.5,
                    "description": "Top-coat blend intensity in 0..=1 (default 0.5)."
                },
                "top_coat_threshold": {
                    "type": "number",
                    "minimum": -1.0,
                    "maximum": 1.0,
                    "default": 0.45,
                    "description": "Directional normal threshold for top-coat accumulation in -1..=1 (default 0.45)."
                },
                "decals": {
                    "type": "array",
                    "maxItems": 32,
                    "description": "Optional list of up to 32 3D-projected PBR decals stamped onto the synthesized material in object space.",
                    "items": decal_item_schema()
                },
                "auto_unwrap": {
                    "type": "boolean",
                    "default": true,
                    "description": "Automatically run SmartUnwrapPack when the mesh has no non-zero UV0 coordinates yet (default true)."
                },
                "embed_in_session": {
                    "type": "boolean",
                    "default": true,
                    "description": "Bind all 4 PNG maps onto the target material slot in session.materials and cache them in session.embedded_textures, pruning orphaned unused URIs (default true)."
                },
                "output_dir": {
                    "type": "string",
                    "description": "Optional directory path to atomically write {prefix}_albedo.png, {prefix}_mr.png, {prefix}_normal.png, and {prefix}_ao.png."
                },
                "use_gpu": {
                    "type": "boolean",
                    "default": false,
                    "description": "When true, dispatch WGSL compute shaders (mesh_gpu::GpuPbrSynthesizer / GpuMaterialGraphEvaluator + GpuAoBaker) on the hardware GPU (supports up to 4096x4096 for single-material presets and material_graph DAGs). Returns an explicit error if no GPU adapter is available (never silently falls back to CPU)."
                },
                "expected_revision": { "type": "integer", "minimum": 0 },
                "request_id": { "type": "string" }
            },
            "additionalProperties": false
        }),
        false,
    )]
}

fn parse_character_preset(raw: &str) -> Result<CharacterPaintPreset> {
    match raw {
        "frontier_ranger" => Ok(CharacterPaintPreset::FrontierRanger),
        "armored_knight" => Ok(CharacterPaintPreset::ArmoredKnight),
        "stylized_hero" => Ok(CharacterPaintPreset::StylizedHero),
        "timber_wolf" => Ok(CharacterPaintPreset::TimberWolf),
        "custom" => Ok(CharacterPaintPreset::Custom),
        other => Err(format!(
            "invalid synthesize_material character_preset {other:?}; expected frontier_ranger, armored_knight, stylized_hero, timber_wolf, or custom"
        )
        .into()),
    }
}

fn collect_named_role_faces(content: &Content) -> BTreeMap<String, Vec<FaceId>> {
    let mut role_faces = BTreeMap::new();
    for (name, selection) in &content.selections {
        let mut faces: Vec<FaceId> = selection
            .entities
            .iter()
            .filter_map(|e| match e {
                EntityRef::Face(fid) if content.mesh.faces.contains_key(fid) => Some(*fid),
                _ => None,
            })
            .collect();
        faces.sort();
        faces.dedup();
        if !faces.is_empty() {
            role_faces.insert(name.clone(), faces);
        }
    }
    role_faces
}

fn resolve_role_faces_list(content: &Content, role_names: &[String]) -> Result<Vec<FaceId>> {
    let mut merged = BTreeSet::new();
    for role in role_names {
        let trimmed = role.trim();
        if trimmed.is_empty() {
            return Err("synthesize_material zone role name must be non-empty".into());
        }
        let key = trimmed.strip_prefix('$').unwrap_or(trimmed);
        let faces: Vec<FaceId> = if let Some(sel) = content.selections.get(key) {
            sel.entities
                .iter()
                .filter_map(|e| match e {
                    EntityRef::Face(fid) if content.mesh.faces.contains_key(fid) => Some(*fid),
                    _ => None,
                })
                .collect()
        } else {
            resolve_target_faces_for_synth(content, Some(trimmed))?.0
        };
        if faces.is_empty() {
            return Err(
                format!("synthesize_material zone role {role:?} resolved zero faces").into(),
            );
        }
        merged.extend(faces);
    }
    Ok(merged.into_iter().collect())
}

fn parse_zone_unit_f32(
    obj: &Map<String, Value>,
    key: &str,
    default: f64,
    context: &str,
) -> Result<f32> {
    let v = optional_f64(obj, key)?.unwrap_or(default);
    if !v.is_finite() || !(0.0..=1.0).contains(&v) {
        return Err(format!("{context}.{key} must be finite in 0.0..=1.0 (got {v})").into());
    }
    Ok(v as f32)
}

fn parse_zone_scale_f32(
    obj: &Map<String, Value>,
    key: &str,
    default: f64,
    context: &str,
) -> Result<f32> {
    let v = optional_f64(obj, key)?.unwrap_or(default);
    if !v.is_finite() || v <= 0.0 || v > 512.0 {
        return Err(format!("{context}.{key} must be finite in (0.0, 512.0] (got {v})").into());
    }
    Ok(v as f32)
}

fn parse_character_zones(
    content: &Content,
    args: &Map<String, Value>,
) -> Result<Vec<CharacterZoneRule>> {
    let Some(raw) = args.get("zones").filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let items = raw
        .as_array()
        .ok_or("synthesize_material 'zones' must be an array of zone rule objects")?;
    if items.len() > 32 {
        return Err(format!(
            "synthesize_material 'zones' supports at most 32 entries (got {})",
            items.len()
        )
        .into());
    }
    let mut rules = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let ctx = format!("synthesize_material zones[{idx}]");
        let obj = item
            .as_object()
            .ok_or_else(|| format!("{ctx} must be an object"))?;
        let material_kind = require_str(obj, "material_kind")?;
        let name = optional_str(obj, "name")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{material_kind}_{idx}"));

        let role_opt = optional_str(obj, "role")?.map(str::to_owned);
        let roles_opt: Option<Vec<String>> = match obj.get("roles").filter(|v| !v.is_null()) {
            None => None,
            Some(v) => {
                let list: Vec<String> = serde_json::from_value(v.clone())
                    .map_err(|e| format!("{ctx}.roles must be an array of strings: {e}"))?;
                if list.is_empty() {
                    return Err(format!("{ctx}.roles must be non-empty").into());
                }
                Some(list)
            }
        };
        if role_opt.is_some() && roles_opt.is_some() {
            return Err(format!("{ctx} accepts either 'role' or 'roles', not both").into());
        }

        let z_min_opt = optional_f64(obj, "z_min_frac")?;
        let z_max_opt = optional_f64(obj, "z_max_frac")?;
        let blend_opt = optional_f64(obj, "blend_width")?;
        let has_roles = role_opt.is_some() || roles_opt.is_some();
        let has_band = z_min_opt.is_some() || z_max_opt.is_some();
        if has_roles && has_band {
            return Err(format!(
                "{ctx} accepts either role/roles or z_min_frac/z_max_frac, not both"
            )
            .into());
        }

        let target = if let Some(role) = role_opt {
            CharacterZoneTarget::Faces(resolve_role_faces_list(content, &[role])?)
        } else if let Some(roles) = roles_opt {
            CharacterZoneTarget::Faces(resolve_role_faces_list(content, &roles)?)
        } else if has_band {
            let z_min = z_min_opt.unwrap_or(0.0);
            let z_max = z_max_opt.unwrap_or(1.0);
            let blend = blend_opt.unwrap_or(0.02);
            if !(0.0..=1.0).contains(&z_min)
                || !(0.0..=1.0).contains(&z_max)
                || z_min > z_max
                || !(0.0..=0.5).contains(&blend)
            {
                return Err(format!(
                    "{ctx} height band requires 0 <= z_min_frac <= z_max_frac <= 1 and blend_width in 0..=0.5"
                )
                .into());
            }
            CharacterZoneTarget::HeightBand {
                z_min_frac: z_min as f32,
                z_max_frac: z_max as f32,
                blend_width: blend as f32,
            }
        } else {
            CharacterZoneTarget::All
        };

        let color_opt = optional_rgb_f32(obj, "color")?;
        let material = match material_kind {
            "skin" => CharacterZoneMaterial::Skin {
                tone: optional_rgb_f32(obj, "tone")?
                    .or(color_opt)
                    .unwrap_or([0.76, 0.56, 0.44]),
                warmth: parse_zone_unit_f32(obj, "warmth", 0.35, &ctx)?,
                roughness: parse_zone_unit_f32(obj, "roughness", 0.58, &ctx)?,
            },
            "woven_cloth" => CharacterZoneMaterial::WovenCloth {
                color: color_opt.unwrap_or([0.24, 0.34, 0.22]),
                weave_scale: parse_zone_scale_f32(obj, "weave_scale", 38.0, &ctx)?,
                roughness: parse_zone_unit_f32(obj, "roughness", 0.85, &ctx)?,
            },
            "stitched_leather" => CharacterZoneMaterial::StitchedLeather {
                color: color_opt.unwrap_or([0.26, 0.16, 0.10]),
                stitch_color: optional_rgb_f32(obj, "stitch_color")?.unwrap_or([0.65, 0.54, 0.38]),
                roughness: parse_zone_unit_f32(obj, "roughness", 0.62, &ctx)?,
            },
            "forged_metal" => CharacterZoneMaterial::ForgedMetal {
                color: color_opt.unwrap_or([0.68, 0.70, 0.73]),
                metallic: parse_zone_unit_f32(obj, "metallic", 0.90, &ctx)?,
                roughness: parse_zone_unit_f32(obj, "roughness", 0.32, &ctx)?,
                wear: parse_zone_unit_f32(obj, "wear", 0.35, &ctx)?,
            },
            "fur_coat" => CharacterZoneMaterial::FurCoat {
                primary_color: optional_rgb_f32(obj, "primary_color")?
                    .or(color_opt)
                    .unwrap_or([0.38, 0.34, 0.30]),
                belly_color: optional_rgb_f32(obj, "belly_color")?.unwrap_or([0.78, 0.74, 0.68]),
                accent_color: optional_rgb_f32(obj, "accent_color")?.unwrap_or([0.16, 0.14, 0.13]),
                strand_scale: parse_zone_scale_f32(obj, "strand_scale", 52.0, &ctx)?,
            },
            "custom_pbr" => CharacterZoneMaterial::CustomPbr {
                albedo: optional_rgb_f32(obj, "albedo")?
                    .or(color_opt)
                    .unwrap_or([0.55, 0.55, 0.55]),
                metallic: parse_zone_unit_f32(obj, "metallic", 0.0, &ctx)?,
                roughness: parse_zone_unit_f32(obj, "roughness", 0.50, &ctx)?,
                noise_strength: parse_zone_unit_f32(obj, "noise_strength", 0.15, &ctx)?,
            },
            other => {
                return Err(format!(
                    "{ctx} invalid material_kind {other:?}; expected skin, woven_cloth, stitched_leather, forged_metal, fur_coat, or custom_pbr"
                )
                .into());
            }
        };

        rules.push(CharacterZoneRule {
            name,
            target,
            material,
        });
    }
    Ok(rules)
}

fn parse_facial_paint(args: &Map<String, Value>) -> Result<Option<FacialPaintSpec>> {
    let Some(raw) = args.get("facial_paint").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let obj = raw
        .as_object()
        .ok_or("synthesize_material 'facial_paint' must be an object")?;
    let mut spec = FacialPaintSpec::default();
    spec.enabled = optional_bool(obj, "enabled", spec.enabled)?;
    if let Some(c) = optional_rgb_f32(obj, "iris_color")? {
        spec.iris_color = c;
    }
    if let Some(c) = optional_rgb_f32(obj, "brow_color")? {
        spec.brow_color = c;
    }
    if let Some(c) = optional_rgb_f32(obj, "lip_color")? {
        spec.lip_color = c;
    }
    if let Some(z) = optional_f64(obj, "eye_z_frac")? {
        if !(0.0..=1.0).contains(&z) {
            return Err(format!("facial_paint.eye_z_frac must be in 0..=1 (got {z})").into());
        }
        spec.eye_z_frac = z as f32;
    }
    if let Some(s) = optional_f64(obj, "eye_half_spacing_frac")? {
        if !(0.005..=0.25).contains(&s) {
            return Err(format!(
                "facial_paint.eye_half_spacing_frac must be in 0.005..=0.25 (got {s})"
            )
            .into());
        }
        spec.eye_half_spacing_frac = s as f32;
    }
    if let Some(wp) = optional_rgb_f32(obj, "war_paint_color")? {
        spec.war_paint_color = Some(wp);
    }
    Ok(Some(spec))
}

fn parse_belt_paint(args: &Map<String, Value>) -> Result<Option<BeltPaintSpec>> {
    let Some(raw) = args.get("belt").filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let obj = raw
        .as_object()
        .ok_or("synthesize_material 'belt' must be an object")?;
    let mut spec = BeltPaintSpec::default();
    spec.enabled = optional_bool(obj, "enabled", spec.enabled)?;
    if let Some(z) = optional_f64(obj, "z_frac")? {
        if !(0.0..=1.0).contains(&z) {
            return Err(format!("belt.z_frac must be in 0..=1 (got {z})").into());
        }
        spec.z_frac = z as f32;
    }
    if let Some(w) = optional_f64(obj, "half_width_frac")? {
        if !(0.002..=0.25).contains(&w) {
            return Err(format!("belt.half_width_frac must be in 0.002..=0.25 (got {w})").into());
        }
        spec.half_width_frac = w as f32;
    }
    if let Some(c) = optional_rgb_f32(obj, "leather_color")? {
        spec.leather_color = c;
    }
    if let Some(c) = optional_rgb_f32(obj, "buckle_color")? {
        spec.buckle_color = c;
    }
    Ok(Some(spec))
}

fn parse_preset(raw: &str) -> Result<MaterialPreset> {
    match raw {
        "painted_metal" => Ok(MaterialPreset::PaintedMetal),
        "brushed_metal" => Ok(MaterialPreset::BrushedMetal),
        "weathered_stone" => Ok(MaterialPreset::WeatheredStone),
        "wood_grain" => Ok(MaterialPreset::WoodGrain),
        "concrete" => Ok(MaterialPreset::Concrete),
        "scifi_panel" => Ok(MaterialPreset::ScifiPanel),
        other => Err(format!(
            "invalid synthesize_material preset {other:?}; expected painted_metal, brushed_metal, weathered_stone, wood_grain, concrete, or scifi_panel"
        )
        .into()),
    }
}

fn parse_top_coat(raw: &str) -> Result<TopCoatKind> {
    match raw {
        "snow" => Ok(TopCoatKind::Snow),
        "moss" => Ok(TopCoatKind::Moss),
        "dust" => Ok(TopCoatKind::Dust),
        "rust_streaks" => Ok(TopCoatKind::RustStreaks),
        other => Err(format!(
            "invalid synthesize_material top_coat {other:?}; expected snow, moss, dust, or rust_streaks"
        )
        .into()),
    }
}

fn optional_rgb_f32(args: &Map<String, Value>, key: &str) -> Result<Option<[f32; 3]>> {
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

fn parse_range_f32(
    args: &Map<String, Value>,
    key: &str,
    min: f64,
    max: f64,
    default: f64,
) -> Result<f32> {
    let val = optional_f64(args, key)?.unwrap_or(default);
    if !(min..=max).contains(&val) {
        return Err(
            format!("synthesize_material {key:?} must be in {min}..={max} (got {val})").into(),
        );
    }
    Ok(val as f32)
}

fn parse_decals(args: &Map<String, Value>) -> Result<Vec<DecalSpec>> {
    let Some(raw) = args.get("decals") else {
        return Ok(Vec::new());
    };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    let items = raw
        .as_array()
        .ok_or("synthesize_material 'decals' must be an array of decal objects")?;
    if items.len() > 32 {
        return Err(format!(
            "synthesize_material 'decals' supports at most 32 entries (got {})",
            items.len()
        )
        .into());
    }
    let mut decals = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("synthesize_material decals[{idx}] must be an object"))?;
        for req in ["kind", "position", "normal"] {
            if !obj.contains_key(req) {
                return Err(format!(
                    "synthesize_material decals[{idx}] missing required field {req:?}"
                )
                .into());
            }
        }
        let decal: DecalSpec = serde_json::from_value(item.clone())
            .map_err(|e| format!("invalid synthesize_material decals[{idx}]: {e}"))?;
        if decal.position.iter().any(|v| !v.is_finite()) {
            return Err(
                format!("synthesize_material decals[{idx}].position must be finite").into(),
            );
        }
        if decal.normal.iter().any(|v| !v.is_finite()) {
            return Err(format!("synthesize_material decals[{idx}].normal must be finite").into());
        }
        let n_len = (f64::from(decal.normal[0]).powi(2)
            + f64::from(decal.normal[1]).powi(2)
            + f64::from(decal.normal[2]).powi(2))
        .sqrt();
        if !n_len.is_finite() || n_len <= 1e-6 {
            return Err(format!(
                "synthesize_material decals[{idx}].normal must have length > 1e-6"
            )
            .into());
        }
        if !decal.radius.is_finite() || decal.radius <= 0.0 || decal.radius > 1e4 {
            return Err(format!(
                "synthesize_material decals[{idx}].radius must be finite in (0.0, 10000.0]"
            )
            .into());
        }
        if !decal.rotation_deg.is_finite() {
            return Err(
                format!("synthesize_material decals[{idx}].rotation_deg must be finite").into(),
            );
        }
        if !decal.depth.is_finite() || !(-1.0..=1.0).contains(&decal.depth) {
            return Err(format!(
                "synthesize_material decals[{idx}].depth must be finite in -1.0..=1.0"
            )
            .into());
        }
        if !decal.opacity.is_finite() || !(0.0..=1.0).contains(&decal.opacity) {
            return Err(format!(
                "synthesize_material decals[{idx}].opacity must be finite in 0.0..=1.0"
            )
            .into());
        }
        if let Some(color) = decal.color
            && color
                .iter()
                .any(|c| !c.is_finite() || !(0.0..=1.0).contains(c))
        {
            return Err(format!(
                "synthesize_material decals[{idx}].color components must be finite in 0.0..=1.0"
            )
            .into());
        }
        if let Some(m) = decal.metallic
            && (!m.is_finite() || !(0.0..=1.0).contains(&m))
        {
            return Err(format!(
                "synthesize_material decals[{idx}].metallic must be finite in 0.0..=1.0"
            )
            .into());
        }
        if let Some(r) = decal.roughness
            && (!r.is_finite() || !(0.0..=1.0).contains(&r))
        {
            return Err(format!(
                "synthesize_material decals[{idx}].roughness must be finite in 0.0..=1.0"
            )
            .into());
        }
        decals.push(decal);
    }
    Ok(decals)
}

fn has_non_zero_uvs(mesh: &PolyMesh) -> bool {
    if mesh.faces.is_empty() {
        return false;
    }
    mesh.faces.values().all(|face| {
        if face.corner_uvs.len() < 3
            || face
                .corner_uvs
                .iter()
                .any(|&[u, v]| !u.is_finite() || !v.is_finite())
        {
            return false;
        }
        let u0 = face.corner_uvs[0];
        let mut area2 = 0.0_f64;
        for w in face.corner_uvs[1..].windows(2) {
            let a = w[0];
            let b = w[1];
            let du1 = f64::from(a[0]) - f64::from(u0[0]);
            let dv1 = f64::from(a[1]) - f64::from(u0[1]);
            let du2 = f64::from(b[0]) - f64::from(u0[0]);
            let dv2 = f64::from(b[1]) - f64::from(u0[1]);
            area2 += (du1 * dv2 - dv1 * du2).abs();
        }
        area2 > 1e-10
    })
}

fn sanitize_prefix(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut prev_underscore = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() {
        "material".to_owned()
    } else {
        out
    }
}

fn resolve_target_faces_for_synth(
    content: &Content,
    target: Option<&str>,
) -> Result<(Vec<FaceId>, bool)> {
    match target {
        None | Some("all") | Some("$all") => {
            if content.mesh.faces.is_empty() {
                return Err(
                    "synthesize_material requires a non-empty mesh; build or import geometry first"
                        .into(),
                );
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
                    "synthesize_material target {name:?} resolved zero faces; create a face selection with select_geometry or use 'all'"
                )
                .into());
            }
            let unique: BTreeSet<FaceId> = faces.iter().copied().collect();
            let targeting_all = unique.len() == content.mesh.faces.len();
            Ok((faces, targeting_all))
        }
    }
}

fn allocate_material_slot(
    session: &Session,
    material_name: &str,
    targeting_all: bool,
) -> Result<u32> {
    if let Some(&existing) = session.material_names.get(material_name) {
        Ok(existing)
    } else if targeting_all {
        if session.materials.is_empty() {
            Ok(0)
        } else {
            session
                .materials
                .keys()
                .copied()
                .max()
                .and_then(|m| m.checked_add(1))
                .ok_or_else(|| "material slot counter exhausted".into())
        }
    } else if session.materials.is_empty() {
        let slot_zero_in_use = session
            .document
            .mesh()
            .faces
            .values()
            .any(|f| f.material == 0);
        Ok(u32::from(slot_zero_in_use))
    } else {
        session
            .materials
            .keys()
            .copied()
            .max()
            .and_then(|m| m.checked_add(1))
            .ok_or_else(|| "material slot counter exhausted".into())
    }
}

fn prune_unused_embedded_textures(mesh: &PolyMesh, assets: &mut mesh_document::GameAssetState) {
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

fn texture_entry(uri: String, byte_length: usize, path: Option<String>) -> Value {
    let mut obj = Map::new();
    obj.insert("uri".into(), json!(uri));
    obj.insert("byte_length".into(), json!(byte_length));
    if let Some(p) = path {
        obj.insert("path".into(), json!(p));
    }
    Value::Object(obj)
}

fn preserve_rig_after_synth(session: &mut Session, prev_mesh: Option<&PolyMesh>) -> bool {
    if let Some(prev) = prev_mesh {
        return session.preserve_character_skin_if_geometry_unchanged(prev);
    }
    let Some(skin) = session.character_skin.as_ref() else {
        return false;
    };
    let rev = session.document.revision();
    if skin.binding.source_revision == rev {
        return super::with_validated_session_mesh(session, || {
            Ok(mesh_model::character_skin::validate(session.document.mesh(), rev, skin).is_ok())
        })
        .unwrap_or(false);
    }
    let prev = session.document.mesh().clone();
    session.preserve_character_skin_if_geometry_unchanged(&prev)
}

pub(super) fn call_synth_tool(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    if name != "synthesize_material" {
        return Err(format!("unknown material synthesis tool {name:?}").into());
    }
    call_synthesize_material(session, args)
}

fn call_synthesize_character_material(
    session: &mut Session,
    args: &Map<String, Value>,
    character_preset_str: &str,
) -> Result<ToolSuccess> {
    let preset = parse_character_preset(character_preset_str)?;
    let raw_material_name = optional_str(args, "material_name")?
        .unwrap_or(character_preset_str)
        .trim();
    if raw_material_name.is_empty()
        || raw_material_name.len() > 128
        || raw_material_name.chars().any(char::is_control)
    {
        return Err(
            "synthesize_material 'material_name' must be 1..=128 non-control characters".into(),
        );
    }
    let material_name = raw_material_name.to_owned();
    let prefix = sanitize_prefix(&material_name);

    let target = optional_str(args, "target")?;
    let (resolved_faces, targeting_all) =
        resolve_target_faces_for_synth(session.document.content(), target)?;

    let resolution = optional_u32(args, "resolution")?.unwrap_or(256);
    if !(64..=1024).contains(&resolution) {
        return Err(format!(
            "synthesize_material 'resolution' must be in 64..=1024 (got {resolution})"
        )
        .into());
    }
    let seed = optional_u64(args, "seed")?.unwrap_or(42);
    let bump_strength = parse_range_f32(args, "bump_strength", 0.0, 2.0, 0.18)?;
    let use_named_roles = optional_bool(args, "use_named_roles", true)?;
    let role_faces = if use_named_roles {
        collect_named_role_faces(session.document.content())
    } else {
        BTreeMap::new()
    };
    let zones = parse_character_zones(session.document.content(), args)?;
    let facial_paint = parse_facial_paint(args)?;
    let belt = parse_belt_paint(args)?;

    let auto_unwrap = optional_bool(args, "auto_unwrap", true)?;
    let embed_in_session = optional_bool(args, "embed_in_session", true)?;
    let request_id_opt = optional_str(args, "request_id")?.map(str::to_owned);

    let output_dir = match optional_str(args, "output_dir")? {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(
                    "synthesize_material 'output_dir' must be non-empty when provided".into(),
                );
            }
            Some(PathBuf::from(trimmed))
        }
        None => None,
    };

    let mut prev_mesh: Option<PolyMesh> = None;

    let mut auto_unwrapped = false;
    if auto_unwrap && !has_non_zero_uvs(session.document.mesh()) {
        if session.character_skin.is_some() {
            prev_mesh = Some(session.document.mesh().clone());
        }
        let all_faces: Vec<FaceId> = session.document.mesh().faces.keys().copied().collect();
        let unwrap_req_id = request_id_opt.as_ref().map_or_else(
            || session.next_mcp_request_id("synthesize_material_unwrap"),
            |r| format!("{r}:unwrap"),
        );
        let rev = session.document.revision();
        session.execute(Request::Apply {
            detail: ResponseDetail::Compact,
            request_id: unwrap_req_id,
            expected_revision: rev,
            commands: vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::Edit {
                    faces: all_faces,
                    edit: GameEdit::SmartUnwrapPack {
                        angle_limit_deg: 45.0,
                        margin: 0.02,
                        texel_density: None,
                        texture_size: resolution,
                    },
                }),
                output_prefix: None,
            }],
        })?;
        auto_unwrapped = true;
    }

    let spec = CharacterPaintSpec {
        preset,
        material_name: prefix.clone(),
        resolution,
        seed,
        bump_strength,
        zones,
        facial_paint,
        belt,
        role_faces,
    };

    let painted = super::with_validated_session_mesh(session, || {
        Ok(synthesize_character_pbr(session.document.mesh(), &spec)?)
    })?;

    let albedo_uri = format!("{prefix}_albedo.png");
    let mr_uri = format!("{prefix}_mr.png");
    let normal_uri = format!("{prefix}_normal.png");
    let ao_uri = format!("{prefix}_ao.png");

    let albedo_bytes = painted
        .embedded_textures
        .get(&albedo_uri)
        .map_or(0, Vec::len);
    let mr_bytes = painted.embedded_textures.get(&mr_uri).map_or(0, Vec::len);
    let normal_bytes = painted
        .embedded_textures
        .get(&normal_uri)
        .map_or(0, Vec::len);
    let ao_bytes = painted.embedded_textures.get(&ao_uri).map_or(0, Vec::len);

    let (albedo_path, mr_path, normal_path, ao_path) = if let Some(dir) = &output_dir {
        let p_albedo = dir.join(&albedo_uri);
        let p_mr = dir.join(&mr_uri);
        let p_normal = dir.join(&normal_uri);
        let p_ao = dir.join(&ao_uri);
        if let Some(bytes) = painted.embedded_textures.get(&albedo_uri) {
            super::super::tools::write_bytes_atomic(&p_albedo, bytes)?;
        }
        if let Some(bytes) = painted.embedded_textures.get(&mr_uri) {
            super::super::tools::write_bytes_atomic(&p_mr, bytes)?;
        }
        if let Some(bytes) = painted.embedded_textures.get(&normal_uri) {
            super::super::tools::write_bytes_atomic(&p_normal, bytes)?;
        }
        if let Some(bytes) = painted.embedded_textures.get(&ao_uri) {
            super::super::tools::write_bytes_atomic(&p_ao, bytes)?;
        }
        (
            Some(p_albedo.to_string_lossy().into_owned()),
            Some(p_mr.to_string_lossy().into_owned()),
            Some(p_normal.to_string_lossy().into_owned()),
            Some(p_ao.to_string_lossy().into_owned()),
        )
    } else {
        (None, None, None, None)
    };

    let mut assigned_faces = 0usize;
    let mut embedded_count = 0usize;
    let material_id = if embed_in_session {
        let slot = allocate_material_slot(session, &material_name, targeting_all)?;
        let needs_set_material = resolved_faces.iter().any(|fid| {
            session
                .document
                .mesh()
                .faces
                .get(fid)
                .is_some_and(|face| face.material != slot)
        });
        assigned_faces = resolved_faces.len();
        let mut material = painted.material;
        material.name = Some(material_name.clone());
        embedded_count = painted.embedded_textures.len();
        let painted_textures = painted.embedded_textures;
        if needs_set_material {
            if prev_mesh.is_none() && session.character_skin.is_some() {
                prev_mesh = Some(session.document.mesh().clone());
            }
            let mat_req_id = request_id_opt
                .unwrap_or_else(|| session.next_mcp_request_id("synthesize_material"));
            let rev = session.document.revision();
            session.apply_or_prepare_commands_with_assets(
                mat_req_id,
                rev,
                vec![DocumentCommand::Operation {
                    operation: Operation::SetMaterial {
                        faces: resolved_faces,
                        material: slot,
                    },
                    output_prefix: None,
                }],
                false,
                ResponseDetail::Compact,
                |new_mesh, new_rev, assets| {
                    if let Some(prev) = prev_mesh.as_ref() {
                        Session::preserve_character_skin_in_assets(prev, new_mesh, new_rev, assets);
                    }
                    for (uri, png) in painted_textures {
                        assets.embedded_textures.insert(uri, png);
                    }
                    assets
                        .material_names
                        .retain(|k, v| *v != slot || k == &material_name);
                    assets.materials.insert(slot, material);
                    assets.material_names.insert(material_name.clone(), slot);
                    prune_unused_embedded_textures(new_mesh, assets);
                    Ok(())
                },
            )?;
        } else {
            let cur_mesh = session.document.mesh().clone();
            session.commit_game_assets_update(|assets, new_rev| {
                if let Some(prev) = prev_mesh.as_ref() {
                    Session::preserve_character_skin_in_assets(prev, &cur_mesh, new_rev, assets);
                }
                for (uri, png) in painted_textures {
                    assets.embedded_textures.insert(uri, png);
                }
                assets
                    .material_names
                    .retain(|k, v| *v != slot || k == &material_name);
                assets.materials.insert(slot, material);
                assets.material_names.insert(material_name.clone(), slot);
                prune_unused_embedded_textures(&cur_mesh, assets);
                Ok(())
            })?;
        }

        Some(slot)
    } else {
        session.material_names.get(&material_name).copied()
    };

    let rig_preserved = preserve_rig_after_synth(session, prev_mesh.as_ref());

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "executor": "cpu",
        "character_preset": character_preset_str,
        "material_name": material_name,
        "material_id": material_id,
        "resolution": painted.resolution,
        "coverage_ratio": painted.coverage_ratio,
        "zones_painted": painted.zones_painted,
        "facial_features_painted": painted.facial_features_painted,
        "mean_roughness": painted.mean_roughness,
        "mean_metallic": painted.mean_metallic,
        "mean_ao": painted.mean_ao,
        "embedded_textures": embedded_count,
        "embedded_in_session": embed_in_session,
        "auto_unwrapped": auto_unwrapped,
        "assigned_faces": assigned_faces,
        "rig_preserved": rig_preserved,
        "revision": session.document.revision(),
        "document_id": session.document.id(),
        "textures": {
            "albedo": texture_entry(albedo_uri, albedo_bytes, albedo_path),
            "metallic_roughness": texture_entry(mr_uri, mr_bytes, mr_path),
            "normal": texture_entry(normal_uri, normal_bytes, normal_path),
            "ao": texture_entry(ao_uri, ao_bytes, ao_path),
        },
    })))
}

fn call_synthesize_material_graph(
    session: &mut Session,
    args: &Map<String, Value>,
    graph_val: &Value,
    use_gpu: bool,
) -> Result<ToolSuccess> {
    let graph: MaterialGraph = serde_json::from_value(graph_val.clone())
        .map_err(|e| format!("synthesize_material invalid 'material_graph': {e}"))?;
    graph.validate()?;
    let node_count = graph.nodes.len();

    let raw_material_name = optional_str(args, "material_name")?
        .unwrap_or("material_graph")
        .trim();
    if raw_material_name.is_empty()
        || raw_material_name.len() > 128
        || raw_material_name.chars().any(char::is_control)
    {
        return Err(
            "synthesize_material 'material_name' must be 1..=128 non-control characters".into(),
        );
    }
    let material_name = raw_material_name.to_owned();
    let prefix = sanitize_prefix(&material_name);

    let target = optional_str(args, "target")?;
    let (resolved_faces, targeting_all) =
        resolve_target_faces_for_synth(session.document.content(), target)?;

    let resolution = optional_u32(args, "resolution")?.unwrap_or(256);
    if !(64..=MAX_BAKE_SIZE).contains(&resolution) {
        return Err(format!(
            "synthesize_material(material_graph) 'resolution' must be in 64..={MAX_BAKE_SIZE} (got {resolution})"
        )
        .into());
    }
    let ao_samples = optional_u32(args, "ao_samples")?.unwrap_or(12);
    if !(4..=64).contains(&ao_samples) {
        return Err(format!(
            "synthesize_material 'ao_samples' must be in 4..=64 (got {ao_samples})"
        )
        .into());
    }
    let dilation_px = optional_u32(args, "dilation_px")?.unwrap_or(4);
    if dilation_px > 16 {
        return Err(format!(
            "synthesize_material 'dilation_px' must be in 0..=16 (got {dilation_px})"
        )
        .into());
    }
    let height_normal_strength = parse_range_f32(args, "bump_strength", 0.0, 8.0, 2.0)?;
    let auto_unwrap = optional_bool(args, "auto_unwrap", true)?;
    let embed_in_session = optional_bool(args, "embed_in_session", true)?;
    let request_id_opt = optional_str(args, "request_id")?.map(str::to_owned);
    let output_dir = match optional_str(args, "output_dir")? {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(
                    "synthesize_material 'output_dir' must be non-empty when provided".into(),
                );
            }
            Some(PathBuf::from(trimmed))
        }
        None => None,
    };

    let prev_mesh = session
        .character_skin
        .as_ref()
        .map(|_| session.document.mesh().clone());

    let mut auto_unwrapped = false;
    if auto_unwrap && !has_non_zero_uvs(session.document.mesh()) {
        let all_faces: Vec<FaceId> = session.document.mesh().faces.keys().copied().collect();
        let unwrap_req_id = request_id_opt.as_ref().map_or_else(
            || session.next_mcp_request_id("synthesize_material_unwrap"),
            |r| format!("{r}:unwrap"),
        );
        let rev = session.document.revision();
        session.execute(Request::Apply {
            detail: ResponseDetail::Compact,
            request_id: unwrap_req_id,
            expected_revision: rev,
            commands: vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::Edit {
                    faces: all_faces,
                    edit: GameEdit::SmartUnwrapPack {
                        angle_limit_deg: 45.0,
                        margin: 0.02,
                        texel_density: None,
                        texture_size: resolution.min(4096),
                    },
                }),
                output_prefix: None,
            }],
        })?;
        auto_unwrapped = true;
    }

    let mg_opts = MaterialGraphOptions {
        resolution,
        ao_samples,
        dilation_px,
        height_normal_strength,
        ..MaterialGraphOptions::default()
    };
    let maps = if use_gpu {
        super::with_validated_session_mesh(session, || {
            evaluate_material_graph_gpu(session.document.mesh(), &graph, &mg_opts)
        })?
    } else {
        super::with_validated_session_mesh(session, || {
            Ok(evaluate_material_graph(
                session.document.mesh(),
                &graph,
                &mg_opts,
            )?)
        })?
    };
    let executor = if use_gpu { "wgpu_compute" } else { "cpu" };

    let albedo_uri = format!("{prefix}_albedo.png");
    let mr_uri = format!("{prefix}_mr.png");
    let normal_uri = format!("{prefix}_normal.png");
    let ao_uri = format!("{prefix}_ao.png");
    let emissive_uri = maps
        .emissive_png
        .as_ref()
        .map(|_| format!("{prefix}_emissive.png"));

    let albedo_bytes = maps.albedo_png.len();
    let mr_bytes = maps.metallic_roughness_png.len();
    let normal_bytes = maps.normal_png.len();
    let ao_bytes = maps.ao_png.len();
    let emissive_bytes = maps.emissive_png.as_ref().map(Vec::len);

    let (albedo_path, mr_path, normal_path, ao_path, emissive_path) = if let Some(dir) = &output_dir
    {
        let p_albedo = dir.join(&albedo_uri);
        let p_mr = dir.join(&mr_uri);
        let p_normal = dir.join(&normal_uri);
        let p_ao = dir.join(&ao_uri);
        super::super::tools::write_bytes_atomic(&p_albedo, &maps.albedo_png)?;
        super::super::tools::write_bytes_atomic(&p_mr, &maps.metallic_roughness_png)?;
        super::super::tools::write_bytes_atomic(&p_normal, &maps.normal_png)?;
        super::super::tools::write_bytes_atomic(&p_ao, &maps.ao_png)?;
        let p_em = if let (Some(uri), Some(bytes)) = (&emissive_uri, &maps.emissive_png) {
            let p = dir.join(uri);
            super::super::tools::write_bytes_atomic(&p, bytes)?;
            Some(p.to_string_lossy().into_owned())
        } else {
            None
        };
        (
            Some(p_albedo.to_string_lossy().into_owned()),
            Some(p_mr.to_string_lossy().into_owned()),
            Some(p_normal.to_string_lossy().into_owned()),
            Some(p_ao.to_string_lossy().into_owned()),
            p_em,
        )
    } else {
        (None, None, None, None, None)
    };

    let mut assigned_faces = 0usize;
    let material_id = if embed_in_session {
        let slot = allocate_material_slot(session, &material_name, targeting_all)?;
        let needs_set_material = resolved_faces.iter().any(|fid| {
            session
                .document
                .mesh()
                .faces
                .get(fid)
                .is_some_and(|face| face.material != slot)
        });
        assigned_faces = resolved_faces.len();
        let mut material = session.materials.get(&slot).cloned().unwrap_or_default();
        material.name = Some(material_name.clone());
        material.base_color = [1.0, 1.0, 1.0, 1.0];
        material.metallic = 1.0;
        material.roughness = 1.0;
        material.base_color_texture = Some(TextureReference {
            uri: albedo_uri.clone(),
            tex_coord: 0,
        });
        material.metallic_roughness_texture = Some(TextureReference {
            uri: mr_uri.clone(),
            tex_coord: 0,
        });
        material.normal_texture = Some(TextureReference {
            uri: normal_uri.clone(),
            tex_coord: 0,
        });
        material.normal_scale = Some(1.0);
        material.occlusion_texture = Some(TextureReference {
            uri: ao_uri.clone(),
            tex_coord: 0,
        });
        material.occlusion_strength = Some(1.0);
        if let Some(ref em_u) = emissive_uri {
            material.emissive_factor = [1.0, 1.0, 1.0];
            material.emissive_texture = Some(TextureReference {
                uri: em_u.clone(),
                tex_coord: 0,
            });
        }

        let mut new_embedded = session.embedded_textures.clone();
        new_embedded.insert(albedo_uri.clone(), maps.albedo_png);
        new_embedded.insert(mr_uri.clone(), maps.metallic_roughness_png);
        new_embedded.insert(normal_uri.clone(), maps.normal_png);
        new_embedded.insert(ao_uri.clone(), maps.ao_png);
        if let (Some(em_u), Some(em_png)) = (emissive_uri.clone(), maps.emissive_png) {
            new_embedded.insert(em_u, em_png);
        }

        if needs_set_material {
            let mat_req_id = request_id_opt
                .unwrap_or_else(|| session.next_mcp_request_id("synthesize_material"));
            let rev = session.document.revision();
            session.apply_or_prepare_commands_with_assets(
                mat_req_id,
                rev,
                vec![DocumentCommand::Operation {
                    operation: Operation::SetMaterial {
                        faces: resolved_faces,
                        material: slot,
                    },
                    output_prefix: None,
                }],
                false,
                ResponseDetail::Compact,
                |new_mesh, new_rev, assets| {
                    if let Some(prev) = prev_mesh.as_ref() {
                        Session::preserve_character_skin_in_assets(prev, new_mesh, new_rev, assets);
                    }
                    assets.embedded_textures = new_embedded;
                    assets
                        .material_names
                        .retain(|k, v| *v != slot || k == &material_name);
                    assets.materials.insert(slot, material);
                    assets.material_names.insert(material_name.clone(), slot);
                    prune_unused_embedded_textures(new_mesh, assets);
                    Ok(())
                },
            )?;
        } else {
            let cur_mesh = session.document.mesh().clone();
            session.commit_game_assets_update(|assets, new_rev| {
                if let Some(prev) = prev_mesh.as_ref() {
                    Session::preserve_character_skin_in_assets(prev, &cur_mesh, new_rev, assets);
                }
                assets.embedded_textures = new_embedded;
                assets
                    .material_names
                    .retain(|k, v| *v != slot || k == &material_name);
                assets.materials.insert(slot, material);
                assets.material_names.insert(material_name.clone(), slot);
                prune_unused_embedded_textures(&cur_mesh, assets);
                Ok(())
            })?;
        }
        Some(slot)
    } else {
        session.material_names.get(&material_name).copied()
    };

    let rig_preserved = prev_mesh
        .as_ref()
        .is_some_and(|prev| session.preserve_character_skin_if_geometry_unchanged(prev));

    let mut textures = json!({
        "albedo": texture_entry(albedo_uri, albedo_bytes, albedo_path),
        "metallic_roughness": texture_entry(mr_uri, mr_bytes, mr_path),
        "normal": texture_entry(normal_uri, normal_bytes, normal_path),
        "ao": texture_entry(ao_uri, ao_bytes, ao_path),
    });
    if let (Some(em_u), Some(em_b), Some(obj)) =
        (emissive_uri, emissive_bytes, textures.as_object_mut())
    {
        obj.insert("emissive".into(), texture_entry(em_u, em_b, emissive_path));
    }

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "executor": executor,
        "mode": "material_graph",
        "node_count": node_count,
        "material_name": material_name,
        "material_id": material_id,
        "resolution": maps.resolution,
        "coverage": maps.coverage,
        "rasterized_texels": maps.rasterized_texels,
        "embedded_in_session": embed_in_session,
        "auto_unwrapped": auto_unwrapped,
        "assigned_faces": assigned_faces,
        "rig_preserved": rig_preserved,
        "revision": session.document.revision(),
        "document_id": session.document.id(),
        "textures": textures,
    })))
}

fn call_synthesize_material(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "synthesize_material")?;
    if let Some(expected_revision) = optional_u64(args, "expected_revision")? {
        session.guard(expected_revision)?;
    }

    if session.document.mesh().faces.is_empty() || session.document.mesh().vertices.is_empty() {
        return Err(
            "synthesize_material requires a non-empty mesh; build or import geometry first".into(),
        );
    }

    let use_gpu = optional_bool(args, "use_gpu", false)?;

    let preset_opt = optional_str(args, "preset")?;
    let character_preset_opt = optional_str(args, "character_preset")?;
    let graph_opt = args.get("material_graph").filter(|v| !v.is_null());
    let mode_count = usize::from(preset_opt.is_some())
        + usize::from(character_preset_opt.is_some())
        + usize::from(graph_opt.is_some());
    if mode_count > 1 {
        return Err(
            "synthesize_material accepts exactly one of 'preset', 'character_preset', or 'material_graph'"
                .into(),
        );
    }
    if mode_count == 0 {
        return Err(
            "synthesize_material requires one of 'preset', 'character_preset', or 'material_graph'"
                .into(),
        );
    }
    if use_gpu && character_preset_opt.is_some() {
        return Err(
            "synthesize_material(use_gpu=true) supports 'preset' and 'material_graph' synthesis; set use_gpu=false for 'character_preset'"
                .into(),
        );
    }
    if let Some(char_preset_str) = character_preset_opt {
        return call_synthesize_character_material(session, args, char_preset_str);
    }
    if let Some(graph_val) = graph_opt {
        return call_synthesize_material_graph(session, args, graph_val, use_gpu);
    }

    let preset_str = preset_opt.expect("validated above");
    let preset = parse_preset(preset_str)?;

    let raw_material_name = optional_str(args, "material_name")?
        .unwrap_or(preset_str)
        .trim();
    if raw_material_name.is_empty()
        || raw_material_name.len() > 128
        || raw_material_name.chars().any(char::is_control)
    {
        return Err(
            "synthesize_material 'material_name' must be 1..=128 non-control characters".into(),
        );
    }
    let material_name = raw_material_name.to_owned();
    let prefix = sanitize_prefix(&material_name);

    let target = optional_str(args, "target")?;
    let (resolved_faces, targeting_all) =
        resolve_target_faces_for_synth(session.document.content(), target)?;

    let resolution = optional_u32(args, "resolution")?.unwrap_or(256);
    let max_resolution = if use_gpu {
        mesh_gpu::pbr_compute::MAX_PBR_RESOLUTION
    } else {
        1024
    };
    if !(64..=max_resolution).contains(&resolution) {
        return Err(format!(
            "synthesize_material 'resolution' must be in 64..={max_resolution} (got {resolution})"
        )
        .into());
    }

    let scale = parse_range_f32(args, "scale", 0.1, 64.0, 4.0)?;
    let seed = optional_u32(args, "seed")?.unwrap_or(42);
    let base_color = optional_rgb_f32(args, "base_color")?;
    let secondary_color = optional_rgb_f32(args, "secondary_color")?;
    let wear_amount = parse_range_f32(args, "wear_amount", 0.0, 1.0, 0.45)?;
    let grime_amount = parse_range_f32(args, "grime_amount", 0.0, 1.0, 0.35)?;
    let bump_strength = parse_range_f32(args, "bump_strength", 0.0, 2.0, 0.35)?;
    let roughness_bias = parse_range_f32(args, "roughness_bias", -0.5, 0.5, 0.0)?;

    let ao_samples = optional_u32(args, "ao_samples")?.unwrap_or(12);
    if !(4..=64).contains(&ao_samples) {
        return Err(format!(
            "synthesize_material 'ao_samples' must be in 4..=64 (got {ao_samples})"
        )
        .into());
    }

    let dilation_px = optional_u32(args, "dilation_px")?.unwrap_or(4);
    if dilation_px > 16 {
        return Err(format!(
            "synthesize_material 'dilation_px' must be in 0..=16 (got {dilation_px})"
        )
        .into());
    }

    let top_coat_str = optional_str(args, "top_coat")?;
    let top_coat = top_coat_str.map(parse_top_coat).transpose()?;
    let top_coat_amount = parse_range_f32(args, "top_coat_amount", 0.0, 1.0, 0.5)?;
    let top_coat_threshold = parse_range_f32(args, "top_coat_threshold", -1.0, 1.0, 0.45)?;
    let decals = parse_decals(args)?;

    let auto_unwrap = optional_bool(args, "auto_unwrap", true)?;
    let embed_in_session = optional_bool(args, "embed_in_session", true)?;
    let request_id_opt = optional_str(args, "request_id")?.map(str::to_owned);

    let output_dir = match optional_str(args, "output_dir")? {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(
                    "synthesize_material 'output_dir' must be non-empty when provided".into(),
                );
            }
            Some(PathBuf::from(trimmed))
        }
        None => None,
    };

    let options = MaterialSynthOptions {
        preset,
        resolution,
        scale,
        seed,
        base_color,
        secondary_color,
        wear_amount,
        grime_amount,
        bump_strength,
        roughness_bias,
        ao_samples,
        dilation_px,
        top_coat,
        top_coat_amount,
        top_coat_threshold,
        decals,
    };

    let mut prev_mesh: Option<PolyMesh> = None;

    let mut auto_unwrapped = false;
    if auto_unwrap && !has_non_zero_uvs(session.document.mesh()) {
        if session.character_skin.is_some() {
            prev_mesh = Some(session.document.mesh().clone());
        }
        let all_faces: Vec<FaceId> = session.document.mesh().faces.keys().copied().collect();
        let unwrap_req_id = request_id_opt.as_ref().map_or_else(
            || session.next_mcp_request_id("synthesize_material_unwrap"),
            |r| format!("{r}:unwrap"),
        );
        let rev = session.document.revision();
        session.execute(Request::Apply {
            detail: ResponseDetail::Compact,
            request_id: unwrap_req_id,
            expected_revision: rev,
            commands: vec![DocumentCommand::Operation {
                operation: Operation::Game(GameOperation::Edit {
                    faces: all_faces,
                    edit: GameEdit::SmartUnwrapPack {
                        angle_limit_deg: 45.0,
                        margin: 0.02,
                        texel_density: None,
                        texture_size: resolution,
                    },
                }),
                output_prefix: None,
            }],
        })?;
        auto_unwrapped = true;
    }

    let maps = if use_gpu {
        super::with_validated_session_mesh(session, || {
            synthesize_pbr_material_gpu(session.document.mesh(), &options)
        })?
    } else {
        super::with_validated_session_mesh(session, || {
            Ok(synthesize_pbr_material(session.document.mesh(), &options)?)
        })?
    };
    let executor = if use_gpu { "wgpu_compute" } else { "cpu" };

    let albedo_bytes = maps.albedo_png.len();
    let mr_bytes = maps.metallic_roughness_png.len();
    let normal_bytes = maps.normal_png.len();
    let ao_bytes = maps.ao_png.len();

    let (albedo_path, mr_path, normal_path, ao_path) = if let Some(dir) = &output_dir {
        let p_albedo = dir.join(format!("{prefix}_albedo.png"));
        let p_mr = dir.join(format!("{prefix}_mr.png"));
        let p_normal = dir.join(format!("{prefix}_normal.png"));
        let p_ao = dir.join(format!("{prefix}_ao.png"));
        super::super::tools::write_bytes_atomic(&p_albedo, &maps.albedo_png)?;
        super::super::tools::write_bytes_atomic(&p_mr, &maps.metallic_roughness_png)?;
        super::super::tools::write_bytes_atomic(&p_normal, &maps.normal_png)?;
        super::super::tools::write_bytes_atomic(&p_ao, &maps.ao_png)?;
        (
            Some(p_albedo.to_string_lossy().into_owned()),
            Some(p_mr.to_string_lossy().into_owned()),
            Some(p_normal.to_string_lossy().into_owned()),
            Some(p_ao.to_string_lossy().into_owned()),
        )
    } else {
        (None, None, None, None)
    };

    let mut assigned_faces = 0usize;
    let (material_id, albedo_uri, mr_uri, normal_uri, ao_uri) = if embed_in_session {
        let slot = allocate_material_slot(session, &material_name, targeting_all)?;
        let needs_set_material = resolved_faces.iter().any(|fid| {
            session
                .document
                .mesh()
                .faces
                .get(fid)
                .is_some_and(|face| face.material != slot)
        });
        assigned_faces = resolved_faces.len();
        let mut material = session.materials.get(&slot).cloned().unwrap_or_default();
        material.name = Some(material_name.clone());
        let mut new_embedded = session.embedded_textures.clone();
        apply_synthesized_maps_to_material(&mut material, &prefix, &maps, &mut new_embedded);
        let albedo_uri = material
            .base_color_texture
            .as_ref()
            .map_or_else(|| format!("{prefix}_albedo.png"), |t| t.uri.clone());
        let mr_uri = material
            .metallic_roughness_texture
            .as_ref()
            .map_or_else(|| format!("{prefix}_mr.png"), |t| t.uri.clone());
        let normal_uri = material
            .normal_texture
            .as_ref()
            .map_or_else(|| format!("{prefix}_normal.png"), |t| t.uri.clone());
        let ao_uri = material
            .occlusion_texture
            .as_ref()
            .map_or_else(|| format!("{prefix}_ao.png"), |t| t.uri.clone());

        if needs_set_material {
            if prev_mesh.is_none() && session.character_skin.is_some() {
                prev_mesh = Some(session.document.mesh().clone());
            }
            let mat_req_id = request_id_opt
                .unwrap_or_else(|| session.next_mcp_request_id("synthesize_material"));
            let rev = session.document.revision();
            session.apply_or_prepare_commands_with_assets(
                mat_req_id,
                rev,
                vec![DocumentCommand::Operation {
                    operation: Operation::SetMaterial {
                        faces: resolved_faces,
                        material: slot,
                    },
                    output_prefix: None,
                }],
                false,
                ResponseDetail::Compact,
                |new_mesh, new_rev, assets| {
                    if let Some(prev) = prev_mesh.as_ref() {
                        Session::preserve_character_skin_in_assets(prev, new_mesh, new_rev, assets);
                    }
                    assets.embedded_textures = new_embedded;
                    assets
                        .material_names
                        .retain(|k, v| *v != slot || k == &material_name);
                    assets.materials.insert(slot, material);
                    assets.material_names.insert(material_name.clone(), slot);
                    prune_unused_embedded_textures(new_mesh, assets);
                    Ok(())
                },
            )?;
        } else {
            let cur_mesh = session.document.mesh().clone();
            session.commit_game_assets_update(|assets, new_rev| {
                if let Some(prev) = prev_mesh.as_ref() {
                    Session::preserve_character_skin_in_assets(prev, &cur_mesh, new_rev, assets);
                }
                assets.embedded_textures = new_embedded;
                assets
                    .material_names
                    .retain(|k, v| *v != slot || k == &material_name);
                assets.materials.insert(slot, material);
                assets.material_names.insert(material_name.clone(), slot);
                prune_unused_embedded_textures(&cur_mesh, assets);
                Ok(())
            })?;
        }

        (Some(slot), albedo_uri, mr_uri, normal_uri, ao_uri)
    } else {
        let existing = session.material_names.get(&material_name).copied();
        (
            existing,
            format!("{prefix}_albedo.png"),
            format!("{prefix}_mr.png"),
            format!("{prefix}_normal.png"),
            format!("{prefix}_ao.png"),
        )
    };

    let rig_preserved = preserve_rig_after_synth(session, prev_mesh.as_ref());

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "executor": executor,
        "preset": preset_str,
        "top_coat": top_coat_str,
        "decal_count": options.decals.len(),
        "material_name": material_name,
        "material_id": material_id,
        "resolution": maps.resolution,
        "coverage": maps.coverage,
        "mean_ao": maps.mean_ao,
        "mean_roughness": maps.mean_roughness,
        "mean_metallic": maps.mean_metallic,
        "rasterized_texels": maps.rasterized_texels,
        "embedded_in_session": embed_in_session,
        "auto_unwrapped": auto_unwrapped,
        "assigned_faces": assigned_faces,
        "rig_preserved": rig_preserved,
        "revision": session.document.revision(),
        "document_id": session.document.id(),
        "textures": {
            "albedo": texture_entry(albedo_uri, albedo_bytes, albedo_path),
            "metallic_roughness": texture_entry(mr_uri, mr_bytes, mr_path),
            "normal": texture_entry(normal_uri, normal_bytes, normal_path),
            "ao": texture_entry(ao_uri, ao_bytes, ao_path),
        },
    })))
}

fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("failed to write RGBA PNG header: {e}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| format!("failed to write RGBA PNG data: {e}"))?;
    }
    Ok(out)
}

fn encode_gray_png(width: u32, height: u32, gray: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| format!("failed to write Grayscale PNG header: {e}"))?;
        writer
            .write_image_data(gray)
            .map_err(|e| format!("failed to write Grayscale PNG data: {e}"))?;
    }
    Ok(out)
}

fn dilate_pbr_output(
    valid: &[bool],
    out: &mut mesh_gpu::pbr_compute::PbrComputeOutput,
    iterations: u32,
) {
    let width = out.width as usize;
    let height = out.height as usize;
    if iterations == 0 || width == 0 || height == 0 {
        return;
    }
    let mut mask = valid.to_vec();
    let mut next_mask = mask.clone();
    let mut next_albedo = out.albedo_rgba.clone();
    let mut next_mr = out.mr_rgba.clone();
    let mut next_normal = out.normal_rgba.clone();
    let mut next_ao = out.ao_gray.clone();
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
                let mut sum_a = [0u32; 4];
                let mut sum_m = [0u32; 4];
                let mut sum_n = [0u32; 4];
                let mut sum_o = 0u32;
                for (dx, dy) in OFFSETS {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx < 0 || ny < 0 || nx >= width as isize || ny >= height as isize {
                        continue;
                    }
                    let nidx = (ny as usize) * width + (nx as usize);
                    if mask[nidx] {
                        cnt += 1;
                        let o = nidx * 4;
                        for c in 0..4 {
                            sum_a[c] += u32::from(out.albedo_rgba[o + c]);
                            sum_m[c] += u32::from(out.mr_rgba[o + c]);
                            sum_n[c] += u32::from(out.normal_rgba[o + c]);
                        }
                        sum_o += u32::from(out.ao_gray[nidx]);
                    }
                }
                if let Some(nz) = std::num::NonZeroU32::new(cnt) {
                    changed = true;
                    next_mask[idx] = true;
                    let o = idx * 4;
                    let d = nz.get();
                    for c in 0..4 {
                        next_albedo[o + c] = (sum_a[c] / d) as u8;
                        next_mr[o + c] = (sum_m[c] / d) as u8;
                        next_normal[o + c] = (sum_n[c] / d) as u8;
                    }
                    next_ao[idx] = (sum_o / d) as u8;
                }
            }
        }
        if !changed {
            break;
        }
        mask.copy_from_slice(&next_mask);
        out.albedo_rgba.copy_from_slice(&next_albedo);
        out.mr_rgba.copy_from_slice(&next_mr);
        out.normal_rgba.copy_from_slice(&next_normal);
        out.ao_gray.copy_from_slice(&next_ao);
    }
}

fn mesh_ao_radius_default(mesh: &PolyMesh) -> f32 {
    let mut bmin = [f64::INFINITY; 3];
    let mut bmax = [f64::NEG_INFINITY; 3];
    for p in mesh.vertices.values() {
        for i in 0..3 {
            bmin[i] = bmin[i].min(f64::from(p[i]));
            bmax[i] = bmax[i].max(f64::from(p[i]));
        }
    }
    let dx = (bmax[0] - bmin[0]).max(0.0);
    let dy = (bmax[1] - bmin[1]).max(0.0);
    let dz = (bmax[2] - bmin[2]).max(0.0);
    let diag = (dx * dx + dy * dy + dz * dz).sqrt();
    ((diag * 0.25) as f32).max(0.05)
}

fn rgba_to_rgb_vec(rgba: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
    for px in rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&px[..3]);
    }
    rgb
}

fn dilate_rgba_buffer(
    valid: &[bool],
    buf: &mut [u8],
    width: usize,
    height: usize,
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
                let mut sum = [0u32; 4];
                for (dx, dy) in OFFSETS {
                    let nx = x as isize + dx;
                    let ny = y as isize + dy;
                    if nx < 0 || ny < 0 || nx >= width as isize || ny >= height as isize {
                        continue;
                    }
                    let nidx = (ny as usize) * width + (nx as usize);
                    if mask[nidx] {
                        cnt += 1;
                        let o = nidx * 4;
                        for c in 0..4 {
                            sum[c] += u32::from(buf[o + c]);
                        }
                    }
                }
                if let Some(nz) = std::num::NonZeroU32::new(cnt) {
                    changed = true;
                    next_mask[idx] = true;
                    let o = idx * 4;
                    let d = nz.get();
                    for c in 0..4 {
                        next_buf[o + c] = (sum[c] / d) as u8;
                    }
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

fn evaluate_material_graph_gpu(
    mesh: &PolyMesh,
    graph: &MaterialGraph,
    options: &MaterialGraphOptions,
) -> Result<mesh_model::game::MaterialGraphMaps> {
    use mesh_gpu::GpuContext;
    use mesh_gpu::ao_compute::{AoBakeOptions, GpuAoBaker, GpuAoTexel};
    use mesh_gpu::material_graph_gpu::{
        GpuMaterialGraphEvaluator, rasterize_mesh_uv_texels_for_graph,
    };

    let ctx = GpuContext::new().map_err(|e| {
        format!("synthesize_material(material_graph, use_gpu=true) GPU unavailable: {e}")
    })?;
    let res = options.resolution;
    let (texels, z_bounds) = rasterize_mesh_uv_texels_for_graph(mesh, res, res).map_err(|e| {
        format!("synthesize_material(material_graph, use_gpu=true) UV rasterization failed: {e}")
    })?;

    let ao_texels: Vec<GpuAoTexel> = texels
        .iter()
        .enumerate()
        .map(|(i, t)| GpuAoTexel {
            position: t.world_pos,
            valid: t.valid,
            normal: t.normal,
            seed: (i as u32).wrapping_mul(0x9E37_79B9) ^ 0x4D47_5055,
        })
        .collect();
    let ao_baker = GpuAoBaker::new(&ctx).map_err(|e| {
        format!("synthesize_material(material_graph, use_gpu=true) GPU AO pipeline error: {e}")
    })?;
    let ao_opts = AoBakeOptions {
        ao_samples: options.ao_samples,
        max_distance: options
            .ao_radius
            .unwrap_or_else(|| mesh_ao_radius_default(mesh)),
        bias: 1.0e-3,
        seed: 42,
    };
    let ao_values = ao_baker
        .bake_ao(&ctx, mesh, &ao_texels, &ao_opts)
        .map_err(|e| {
            format!("synthesize_material(material_graph, use_gpu=true) GPU AO bake failed: {e}")
        })?;

    let evaluator = GpuMaterialGraphEvaluator::new(&ctx).map_err(|e| {
        format!("synthesize_material(material_graph, use_gpu=true) GPU graph pipeline error: {e}")
    })?;
    let mut out = evaluator
        .evaluate_texels(
            &ctx,
            res,
            res,
            &texels,
            Some(&ao_values),
            graph,
            z_bounds,
            options,
        )
        .map_err(|e| {
            format!("synthesize_material(material_graph, use_gpu=true) GPU dispatch failed: {e}")
        })?;

    let valid_mask: Vec<bool> = texels.iter().map(|t| t.valid != 0).collect();
    let mut pbr_like = mesh_gpu::pbr_compute::PbrComputeOutput {
        width: out.width,
        height: out.height,
        albedo_rgba: out.albedo_rgba,
        mr_rgba: out.mr_rgba,
        normal_rgba: out.normal_rgba,
        ao_gray: out.ao_gray,
    };
    dilate_pbr_output(&valid_mask, &mut pbr_like, options.dilation_px);
    if let Some(em) = out.emissive_rgba.as_mut() {
        dilate_rgba_buffer(
            &valid_mask,
            em,
            res as usize,
            res as usize,
            options.dilation_px,
        );
    }

    let total_texels = (res as usize) * (res as usize);
    let coverage = if total_texels > 0 {
        (out.rasterized_texels as f64 / total_texels as f64) as f32
    } else {
        0.0
    };

    let emissive_png = out
        .emissive_rgba
        .as_ref()
        .map(|buf| encode_rgba_png(res, res, buf))
        .transpose()?;
    let emissive_rgb = out.emissive_rgba.as_ref().map(|buf| rgba_to_rgb_vec(buf));

    Ok(mesh_model::game::MaterialGraphMaps {
        resolution: res,
        albedo_png: encode_rgba_png(res, res, &pbr_like.albedo_rgba)?,
        metallic_roughness_png: encode_rgba_png(res, res, &pbr_like.mr_rgba)?,
        normal_png: encode_rgba_png(res, res, &pbr_like.normal_rgba)?,
        ao_png: encode_gray_png(res, res, &pbr_like.ao_gray)?,
        emissive_png,
        albedo_rgb: rgba_to_rgb_vec(&pbr_like.albedo_rgba),
        metallic_roughness_rgb: rgba_to_rgb_vec(&pbr_like.mr_rgba),
        normal_rgb: rgba_to_rgb_vec(&pbr_like.normal_rgba),
        ao_gray: pbr_like.ao_gray,
        emissive_rgb,
        coverage,
        rasterized_texels: out.rasterized_texels,
    })
}

fn synthesize_pbr_material_gpu(
    mesh: &PolyMesh,
    options: &MaterialSynthOptions,
) -> Result<mesh_model::game::SynthesizedMaterialMaps> {
    use mesh_gpu::GpuContext;
    use mesh_gpu::ao_compute::{AoBakeOptions, GpuAoBaker, GpuAoTexel};
    use mesh_gpu::pbr_compute::{GpuPbrSynthesizer, rasterize_mesh_uv_texels};

    let ctx = GpuContext::new()
        .map_err(|e| format!("synthesize_material(use_gpu=true) GPU unavailable: {e}"))?;
    let res = options.resolution;
    let texels = rasterize_mesh_uv_texels(mesh, res, res)
        .map_err(|e| format!("synthesize_material(use_gpu=true) UV rasterization failed: {e}"))?;

    let ao_texels: Vec<GpuAoTexel> = texels
        .iter()
        .enumerate()
        .map(|(i, t)| GpuAoTexel {
            position: t.world_pos,
            valid: t.valid,
            normal: t.normal,
            seed: (i as u32).wrapping_mul(0x9E37_79B9) ^ options.seed,
        })
        .collect();
    let ao_baker = GpuAoBaker::new(&ctx)
        .map_err(|e| format!("synthesize_material(use_gpu=true) GPU AO pipeline error: {e}"))?;
    let ao_opts = AoBakeOptions {
        ao_samples: options.ao_samples,
        max_distance: mesh_ao_radius_default(mesh),
        bias: 1.0e-3,
        seed: options.seed,
    };
    let ao_values = ao_baker
        .bake_ao(&ctx, mesh, &ao_texels, &ao_opts)
        .map_err(|e| format!("synthesize_material(use_gpu=true) GPU AO bake failed: {e}"))?;

    let pbr_synth = GpuPbrSynthesizer::new(&ctx)
        .map_err(|e| format!("synthesize_material(use_gpu=true) GPU PBR pipeline error: {e}"))?;
    let mut out = pbr_synth
        .synthesize(&ctx, res, res, &texels, Some(&ao_values), options)
        .map_err(|e| format!("synthesize_material(use_gpu=true) GPU PBR dispatch failed: {e}"))?;

    let valid_mask: Vec<bool> = texels.iter().map(|t| t.valid != 0).collect();
    let mut rasterized_texels = 0usize;
    let mut sum_ao = 0.0_f64;
    let mut sum_roughness = 0.0_f64;
    let mut sum_metallic = 0.0_f64;
    for (i, &is_valid) in valid_mask.iter().enumerate() {
        if is_valid {
            rasterized_texels += 1;
            sum_ao += f64::from(ao_values[i]);
            sum_roughness += f64::from(out.mr_rgba[i * 4 + 1]) / 255.0;
            sum_metallic += f64::from(out.mr_rgba[i * 4 + 2]) / 255.0;
        }
    }

    dilate_pbr_output(&valid_mask, &mut out, options.dilation_px);

    let total_texels = (res as usize) * (res as usize);
    let coverage = if total_texels > 0 {
        (rasterized_texels as f64 / total_texels as f64) as f32
    } else {
        0.0
    };
    let (mean_ao, mean_roughness, mean_metallic) = if rasterized_texels > 0 {
        let denom = rasterized_texels as f64;
        (
            (sum_ao / denom) as f32,
            (sum_roughness / denom) as f32,
            (sum_metallic / denom) as f32,
        )
    } else {
        (1.0, 0.5, 0.0)
    };

    Ok(mesh_model::game::SynthesizedMaterialMaps {
        preset: options.preset,
        resolution: res,
        albedo_png: encode_rgba_png(res, res, &out.albedo_rgba)?,
        metallic_roughness_png: encode_rgba_png(res, res, &out.mr_rgba)?,
        normal_png: encode_rgba_png(res, res, &out.normal_rgba)?,
        ao_png: encode_gray_png(res, res, &out.ao_gray)?,
        coverage,
        mean_ao,
        mean_roughness,
        mean_metallic,
        rasterized_texels,
    })
}

#[cfg(test)]
mod gpu_mcp_tests {
    use super::*;

    fn session_with_box() -> Session {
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
        session
    }

    #[test]
    fn synthesize_material_gpu_dispatch_reports_wgpu_compute_and_never_falls_back_silently() {
        let mut session = session_with_box();
        let mut args = Map::new();
        args.insert("preset".into(), json!("painted_metal"));
        args.insert("resolution".into(), json!(128));
        args.insert("ao_samples".into(), json!(8));
        args.insert("use_gpu".into(), json!(true));

        let has_adapter = mesh_gpu::GpuContext::new().is_ok();
        let start = std::time::Instant::now();
        let result = call_synthesize_material(&mut session, &args);
        let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

        if has_adapter {
            let ToolSuccess::Json(val) = result.expect("GPU synthesize_material should succeed")
            else {
                panic!("expected JSON ToolSuccess");
            };
            assert_eq!(val["executor"], json!("wgpu_compute"));
            assert_eq!(val["resolution"], json!(128));
            assert!(val["rasterized_texels"].as_u64().unwrap_or(0) > 0);
            assert!(
                val["textures"]["albedo"]["byte_length"]
                    .as_u64()
                    .unwrap_or(0)
                    > 0
            );
            println!(
                "MCP synthesize_material(use_gpu=true, 128x128): executor={}, elapsed={elapsed_ms:.2}ms",
                val["executor"]
            );
        } else {
            let Err(err) = result else {
                panic!("must return explicit error without GPU adapter");
            };
            assert!(err.to_string().contains("GPU"), "unexpected err: {err}");
        }

        // Unsupported mode with use_gpu=true must return explicit error (never silently fall back).
        let mut bad = Map::new();
        bad.insert("character_preset".into(), json!("frontier_ranger"));
        bad.insert("use_gpu".into(), json!(true));
        assert!(call_synthesize_material(&mut session, &bad).is_err());

        // MaterialGraph with use_gpu=true must dispatch on GPU and report executor="wgpu_compute".
        let graph = mesh_model::game::worn_painted_armor_graph();
        let mut mg_args = Map::new();
        mg_args.insert(
            "material_graph".into(),
            serde_json::to_value(&graph).expect("serialize graph"),
        );
        mg_args.insert("material_name".into(), json!("gpu_armor_graph"));
        mg_args.insert("resolution".into(), json!(128));
        mg_args.insert("ao_samples".into(), json!(8));
        mg_args.insert("use_gpu".into(), json!(true));
        let mg_start = std::time::Instant::now();
        let mg_res = call_synthesize_material(&mut session, &mg_args);
        let mg_ms = mg_start.elapsed().as_secs_f64() * 1000.0;
        if has_adapter {
            let ToolSuccess::Json(val) = mg_res.expect("GPU material_graph should succeed") else {
                panic!("expected JSON ToolSuccess");
            };
            assert_eq!(val["executor"], json!("wgpu_compute"));
            assert_eq!(val["mode"], json!("material_graph"));
            assert_eq!(val["resolution"], json!(128));
            assert!(val["rasterized_texels"].as_u64().unwrap_or(0) > 0);
            println!(
                "MCP synthesize_material(material_graph, use_gpu=true, 128x128): executor={}, elapsed={mg_ms:.2}ms",
                val["executor"]
            );
        } else {
            assert!(mg_res.is_err());
        }
    }
}
