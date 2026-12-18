//! Phase 18 flat procedural PBR material synthesis MCP verb (`synthesize_material`).
use super::*;
use mesh_model::game::{
    Edit as GameEdit, GameOperation,
    synth::{
        DecalSpec, MaterialPreset, MaterialSynthOptions, TopCoatKind,
        apply_synthesized_maps_to_material, synthesize_pbr_material,
    },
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

pub(super) fn definitions() -> Vec<Value> {
    vec![tool_def(
        "synthesize_material",
        "Synthesize a complete procedural PBR texture set (albedo, metallic-roughness, tangent-space normal, and ambient occlusion PNGs) onto UV0 from built-in material presets (painted_metal, brushed_metal, weathered_stone, wood_grain, concrete, scifi_panel), auto-unwrapping missing UVs, binding and embedding textures on the target material slot for clean GLB export, and optionally writing PNG files to output_dir.",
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
                    "description": "Procedural PBR material preset to synthesize."
                },
                "material_name": {
                    "type": "string",
                    "description": "Material slot name to create or update and bind synthesized textures to (defaults to preset name)."
                },
                "target": {
                    "type": "string",
                    "default": "all",
                    "description": "Face target to assign the synthesized material slot to: 'all' (default) or a '$role' / named face selection."
                },
                "resolution": {
                    "type": "integer",
                    "minimum": 64,
                    "maximum": 1024,
                    "default": 256,
                    "description": "Square output texture resolution in pixels (64..=1024, default 256)."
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
                    "description": "Tangent-space micro-bump normal strength in 0..=2 (default 0.35)."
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
                "expected_revision": { "type": "integer", "minimum": 0 },
                "request_id": { "type": "string" }
            },
            "required": ["preset"],
            "additionalProperties": false
        }),
        false,
    )]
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

fn prune_unused_embedded_textures(session: &mut Session) {
    let used_slots: BTreeSet<u32> = session
        .document
        .mesh()
        .faces
        .values()
        .map(|face| face.material)
        .collect();
    let referenced_uris: BTreeSet<String> = session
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
    session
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

    let preset_str = require_str(args, "preset")?;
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
    if !(64..=1024).contains(&resolution) {
        return Err(format!(
            "synthesize_material 'resolution' must be in 64..=1024 (got {resolution})"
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
                        texture_size: resolution,
                    },
                }),
                output_prefix: None,
            }],
        })?;
        auto_unwrapped = true;
    }

    let maps = synthesize_pbr_material(session.document.mesh(), &options)?;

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
        if needs_set_material {
            let mat_req_id = request_id_opt
                .unwrap_or_else(|| session.next_mcp_request_id("synthesize_material"));
            let rev = session.document.revision();
            session.execute(Request::Apply {
                detail: ResponseDetail::Compact,
                request_id: mat_req_id,
                expected_revision: rev,
                commands: vec![DocumentCommand::Operation {
                    operation: Operation::SetMaterial {
                        faces: resolved_faces,
                        material: slot,
                    },
                    output_prefix: None,
                }],
            })?;
        }

        let mut material = session.materials.get(&slot).cloned().unwrap_or_default();
        material.name = Some(material_name.clone());
        apply_synthesized_maps_to_material(
            &mut material,
            &prefix,
            &maps,
            &mut session.embedded_textures,
        );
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

        session
            .material_names
            .retain(|k, v| *v != slot || k == &material_name);
        session.materials.insert(slot, material);
        session.material_names.insert(material_name.clone(), slot);
        prune_unused_embedded_textures(session);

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

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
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
