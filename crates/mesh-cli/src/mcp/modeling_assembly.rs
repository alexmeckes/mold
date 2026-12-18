//! Phase 14 flat multi-part assembly MCP verb (`assemble_parts`).
use super::*;
use mesh_model::{
    assembly::{self, Frame, Instance, Placement, ResolvedPart},
    assembly_clearance,
    game::{
        assembly_export::{self, AssemblyAtlasOptions},
        export,
        synth::{MaterialPreset, MaterialSynthOptions, TopCoatKind},
    },
    threemf::to_3mf_assembly,
};
use std::path::Path;

const MAX_ASSEMBLY_PARTS: usize = 32;
const MAX_ASSEMBLY_INSTANCES: usize = 64;

pub(super) fn is_assembly_tool(name: &str) -> bool {
    name == "assemble_parts"
}

pub(super) fn definitions() -> Vec<Value> {
    let mate_schema = json!({
        "type": "object",
        "properties": {
            "target": {
                "type": "string",
                "description": "Name of an earlier instance in 'instances' to mate against."
            },
            "gap": {
                "type": "number",
                "default": 0.0,
                "description": "Optional signed clearance gap along Z (default 0.0)."
            }
        },
        "required": ["target"],
        "additionalProperties": false
    });

    vec![tool_def(
        "assemble_parts",
        "Assemble 1..=32 named parts (from the current active mesh, GEOMBIN1 .gbin checkpoints, or primitives) into 1..=64 placed instances with optional translation, XYZ Euler rotation, or mate_above/mate_below stacking; run exact pairwise assembly clearance verification; and optionally export multi-node GLB, multi-object 3MF, and/or a single-draw-call texture-atlased GLB.",
        json!({
            "type": "object",
            "properties": {
                "parts": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_ASSEMBLY_PARTS,
                    "description": "1..=32 uniquely named reusable part definitions.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {
                                "type": "string",
                                "description": "Unique part name (1..=128 non-control characters)."
                            },
                            "source": {
                                "type": "string",
                                "enum": ["current", "checkpoint", "primitive"],
                                "description": "Where to load the part geometry from."
                            },
                            "checkpoint_path": {
                                "type": "string",
                                "description": "Path to a GEOMBIN1 binary checkpoint (.gbin); required when source='checkpoint'."
                            },
                            "primitive": {
                                "type": "object",
                                "description": "Primitive specification; required when source='primitive'.",
                                "properties": {
                                    "kind": { "type": "string", "enum": ["box", "cylinder", "sphere", "cone"] },
                                    "size": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "[x, y, z] dimensions for box." },
                                    "radius": { "type": "number", "exclusiveMinimum": 0.0, "description": "Radius for cylinder, sphere, or cone." },
                                    "height": { "type": "number", "exclusiveMinimum": 0.0, "description": "Height for cylinder or cone." },
                                    "segments": { "type": "integer", "minimum": 3, "maximum": 64 },
                                    "rings": { "type": "integer", "minimum": 2, "maximum": 63, "description": "Latitude rings for sphere." }
                                },
                                "required": ["kind"],
                                "additionalProperties": false
                            },
                            "material_preset": {
                                "type": "string",
                                "enum": [
                                    "painted_metal",
                                    "brushed_metal",
                                    "weathered_stone",
                                    "wood_grain",
                                    "concrete",
                                    "scifi_panel"
                                ],
                                "description": "Optional procedural PBR material preset for this part when baking a single-draw-call texture atlas."
                            },
                            "top_coat": {
                                "type": "string",
                                "enum": ["snow", "moss", "dust", "rust_streaks"],
                                "description": "Optional directional weathering top-coat layer for this part when baking a single-draw-call texture atlas."
                            },
                            "top_coat_amount": {
                                "type": "number",
                                "minimum": 0.0,
                                "maximum": 1.0,
                                "default": 0.5,
                                "description": "Optional top-coat blend intensity in 0..=1 for this part (default 0.5)."
                            }
                        },
                        "required": ["name", "source"],
                        "additionalProperties": false
                    }
                },
                "instances": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_ASSEMBLY_INSTANCES,
                    "description": "1..=64 uniquely named placed part instances.",
                    "items": {
                        "type": "object",
                        "properties": {
                            "name": {
                                "type": "string",
                                "description": "Unique instance name (1..=128 non-control characters)."
                            },
                            "part": {
                                "type": "string",
                                "description": "Name of a part defined in 'parts'."
                            },
                            "translation": {
                                "type": "array",
                                "items": { "type": "number" },
                                "minItems": 3,
                                "maxItems": 3,
                                "default": [0.0, 0.0, 0.0],
                                "description": "World-space translation [x, y, z] (or additional offset when combined with mate_above/mate_below)."
                            },
                            "rotation_deg": {
                                "type": "array",
                                "items": { "type": "number" },
                                "minItems": 3,
                                "maxItems": 3,
                                "default": [0.0, 0.0, 0.0],
                                "description": "XYZ Euler rotation in degrees [rx, ry, rz]."
                            },
                            "mate_above": mate_schema.clone(),
                            "mate_below": mate_schema
                        },
                        "required": ["name", "part"],
                        "additionalProperties": false
                    }
                },
                "minimum_clearance": {
                    "type": "number",
                    "minimum": 0.0,
                    "default": 0.0,
                    "description": "Non-negative minimum required separation distance for clearance checks."
                },
                "clearance_pairs": {
                    "type": "array",
                    "maxItems": assembly_clearance::MAX_PAIRS,
                    "description": "Optional explicit [instance_a, instance_b] pairs to check. When omitted with >= 2 instances, checks all unique instance pairs up to MAX_PAIRS.",
                    "items": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 2,
                        "maxItems": 2
                    }
                },
                "export_glb_path": {
                    "type": "string",
                    "description": "Optional file path to export a verified multi-node GLB assembly."
                },
                "export_atlas_glb_path": {
                    "type": "string",
                    "description": "Optional file path to bake and export a single-draw-call merged GLB with one shared 4-PNG PBR texture atlas."
                },
                "atlas_resolution": {
                    "type": "integer",
                    "minimum": 64,
                    "maximum": 1024,
                    "default": 256,
                    "description": "Square texture atlas resolution in pixels for export_atlas_glb_path (64..=1024, default 256)."
                },
                "atlas_material_name": {
                    "type": "string",
                    "default": "assembly_atlas",
                    "description": "Single merged glTF material name for export_atlas_glb_path (default 'assembly_atlas')."
                },
                "atlas_default_preset": {
                    "type": "string",
                    "enum": [
                        "painted_metal",
                        "brushed_metal",
                        "weathered_stone",
                        "wood_grain",
                        "concrete",
                        "scifi_panel"
                    ],
                    "default": "painted_metal",
                    "description": "Default procedural PBR material preset for parts without an explicit material_preset (default 'painted_metal')."
                },
                "atlas_default_top_coat": {
                    "type": "string",
                    "enum": ["snow", "moss", "dust", "rust_streaks"],
                    "description": "Optional default directional weathering top-coat layer for parts without explicit per-part overrides."
                },
                "export_3mf_path": {
                    "type": "string",
                    "description": "Optional file path to export a multi-object 3MF assembly."
                },
                "unit": {
                    "type": "string",
                    "enum": ["millimeter", "centimeter", "meter", "inch"],
                    "default": "millimeter",
                    "description": "Physical model unit for export_3mf_path."
                }
            },
            "required": ["parts", "instances"],
            "additionalProperties": false
        }),
        false,
    )]
}

fn parse_assembly_material_preset(raw: &str) -> Result<MaterialPreset> {
    match raw {
        "painted_metal" => Ok(MaterialPreset::PaintedMetal),
        "brushed_metal" => Ok(MaterialPreset::BrushedMetal),
        "weathered_stone" => Ok(MaterialPreset::WeatheredStone),
        "wood_grain" => Ok(MaterialPreset::WoodGrain),
        "concrete" => Ok(MaterialPreset::Concrete),
        "scifi_panel" => Ok(MaterialPreset::ScifiPanel),
        other => Err(format!(
            "invalid assemble_parts material preset {other:?}; expected painted_metal, brushed_metal, weathered_stone, wood_grain, concrete, or scifi_panel"
        )
        .into()),
    }
}

fn parse_assembly_top_coat(raw: &str) -> Result<TopCoatKind> {
    match raw {
        "snow" => Ok(TopCoatKind::Snow),
        "moss" => Ok(TopCoatKind::Moss),
        "dust" => Ok(TopCoatKind::Dust),
        "rust_streaks" => Ok(TopCoatKind::RustStreaks),
        other => Err(format!(
            "invalid assemble_parts top_coat {other:?}; expected snow, moss, dust, or rust_streaks"
        )
        .into()),
    }
}

fn validate_assembly_name(name: &str, label: &str) -> Result<()> {
    if name.is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(format!(
            "assemble_parts {label} {name:?} must be 1..=128 non-control characters"
        )
        .into());
    }
    Ok(())
}

fn build_assembly_primitive(prim: &Map<String, Value>) -> Result<PolyMesh> {
    let kind = require_str(prim, "kind")?;
    let primitive = match kind {
        "box" => {
            let size: [f32; 3] = match prim.get("size") {
                None | Some(Value::Null) => [1.0, 1.0, 1.0],
                Some(v) => serde_json::from_value(v.clone())
                    .map_err(|e| format!("primitive.size invalid: {e}"))?,
            };
            Primitive::Box { size }
        }
        "cylinder" => Primitive::Cylinder {
            radius: require_f32(prim, "radius")?,
            height: require_f32(prim, "height")?,
            segments: optional_u32(prim, "segments")?.unwrap_or(24),
        },
        "sphere" => Primitive::Sphere {
            radius: require_f32(prim, "radius")?,
            segments: optional_u32(prim, "segments")?.unwrap_or(16),
            rings: optional_u32(prim, "rings")?.unwrap_or(10),
        },
        "cone" => Primitive::Cone {
            radius: require_f32(prim, "radius")?,
            height: require_f32(prim, "height")?,
            segments: optional_u32(prim, "segments")?.unwrap_or(24),
        },
        other => {
            return Err(format!(
                "unsupported assemble_parts primitive kind {other:?}; expected box, cylinder, sphere, or cone"
            )
            .into());
        }
    };
    let (_plan, mesh) =
        mesh_model::plan_and_evaluate(&PolyMesh::default(), &Operation::Primitive(primitive))?;
    Ok(mesh)
}

fn rotated_mesh_aabb(mesh: &PolyMesh, rot: &[[f64; 3]; 3]) -> Result<([f64; 3], [f64; 3])> {
    let mut iter = mesh.vertices.values();
    let first = iter
        .next()
        .ok_or("assembly part mesh has no vertices to bound")?;
    let p0 = mat_mul_vec3(
        rot,
        [
            f64::from(first[0]),
            f64::from(first[1]),
            f64::from(first[2]),
        ],
    );
    let mut min = p0;
    let mut max = p0;
    for pos in iter {
        let p = mat_mul_vec3(
            rot,
            [f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])],
        );
        for k in 0..3 {
            min[k] = min[k].min(p[k]);
            max[k] = max[k].max(p[k]);
        }
    }
    Ok((min, max))
}

fn frame_mesh_aabb(mesh: &PolyMesh, frame: &Frame) -> Result<([f64; 3], [f64; 3])> {
    let mut iter = mesh.vertices.values();
    let first = iter
        .next()
        .ok_or("assembly part mesh has no vertices to bound")?;
    let p0 = frame.transform_point(*first);
    let mut min = [f64::from(p0[0]), f64::from(p0[1]), f64::from(p0[2])];
    let mut max = min;
    for pos in iter {
        let p = frame.transform_point(*pos);
        for k in 0..3 {
            let v = f64::from(p[k]);
            min[k] = min[k].min(v);
            max[k] = max[k].max(v);
        }
    }
    Ok((min, max))
}

fn parse_mate(
    obj: &Map<String, Value>,
    field: &str,
    inst_name: &str,
) -> Result<Option<(String, f64)>> {
    match obj.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let m = v.as_object().ok_or_else(|| {
                format!("assemble_parts instance {inst_name:?} {field:?} must be an object")
            })?;
            let target = require_str(m, "target")?.to_owned();
            let gap = optional_f64(m, "gap")?.unwrap_or(0.0);
            Ok(Some((target, gap)))
        }
    }
}

pub(super) fn call_assembly_tool(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    if name != "assemble_parts" {
        return Err(format!("unknown assembly tool {name:?}").into());
    }

    let parts_arr = args
        .get("parts")
        .and_then(Value::as_array)
        .ok_or("assemble_parts requires a 'parts' array of 1..=32 part objects")?;
    if parts_arr.is_empty() || parts_arr.len() > MAX_ASSEMBLY_PARTS {
        return Err(format!(
            "assemble_parts 'parts' requires 1..={MAX_ASSEMBLY_PARTS} entries (got {})",
            parts_arr.len()
        )
        .into());
    }

    let atlas_resolution = optional_u32(args, "atlas_resolution")?.unwrap_or(256);
    if !(64..=1024).contains(&atlas_resolution) {
        return Err(format!(
            "assemble_parts 'atlas_resolution' must be in 64..=1024 (got {atlas_resolution})"
        )
        .into());
    }
    let atlas_material_name = optional_str(args, "atlas_material_name")?
        .unwrap_or("assembly_atlas")
        .to_owned();
    let atlas_default_preset = optional_str(args, "atlas_default_preset")?
        .map(parse_assembly_material_preset)
        .transpose()?
        .unwrap_or(MaterialPreset::PaintedMetal);
    let atlas_default_top_coat = optional_str(args, "atlas_default_top_coat")?
        .map(parse_assembly_top_coat)
        .transpose()?;

    let mut parts_map: BTreeMap<String, ResolvedPart> = BTreeMap::new();
    let mut part_presets: BTreeMap<String, MaterialSynthOptions> = BTreeMap::new();
    for (idx, item) in parts_arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("assemble_parts parts[{idx}] must be an object"))?;
        let part_name = require_str(obj, "name")?;
        validate_assembly_name(part_name, "part name")?;
        if parts_map.contains_key(part_name) {
            return Err(format!("assemble_parts duplicate part name {part_name:?}").into());
        }
        let part_preset = optional_str(obj, "material_preset")?
            .map(parse_assembly_material_preset)
            .transpose()?;
        let part_top_coat = optional_str(obj, "top_coat")?
            .map(parse_assembly_top_coat)
            .transpose()?;
        let part_top_coat_amount = match optional_f64(obj, "top_coat_amount")? {
            Some(v) => {
                if !(0.0..=1.0).contains(&v) {
                    return Err(format!(
                        "assemble_parts part {part_name:?} 'top_coat_amount' must be in 0.0..=1.0 (got {v})"
                    )
                    .into());
                }
                Some(v as f32)
            }
            None => None,
        };
        if part_preset.is_some() || part_top_coat.is_some() || part_top_coat_amount.is_some() {
            part_presets.insert(
                part_name.to_owned(),
                MaterialSynthOptions {
                    preset: part_preset.unwrap_or(atlas_default_preset),
                    resolution: atlas_resolution,
                    top_coat: part_top_coat.or(atlas_default_top_coat),
                    top_coat_amount: part_top_coat_amount.unwrap_or(0.5),
                    ..MaterialSynthOptions::default()
                },
            );
        }
        let source = require_str(obj, "source")?;
        let mesh = match source {
            "current" => {
                require_ordinary_mode(session, "assemble_parts(source='current')")?;
                let active = session.document.mesh();
                if active.faces.is_empty() || active.vertices.is_empty() {
                    return Err(format!(
                        "assemble_parts part {part_name:?} with source='current' requires a non-empty active mesh"
                    )
                    .into());
                }
                active.clone()
            }
            "checkpoint" => {
                let raw_path = require_str(obj, "checkpoint_path")?.trim();
                if raw_path.is_empty() {
                    return Err(format!(
                        "assemble_parts part {part_name:?} requires a non-empty 'checkpoint_path'"
                    )
                    .into());
                }
                let bytes = std::fs::read(raw_path).map_err(|e| {
                    format!(
                        "assemble_parts part {part_name:?} failed to read checkpoint {raw_path:?}: {e}"
                    )
                })?;
                let doc = mesh_document::Document::from_binary(&bytes).map_err(|e| {
                    format!(
                        "assemble_parts part {part_name:?} failed to decode GEOMBIN1 checkpoint {raw_path:?}: {e}"
                    )
                })?;
                let loaded = doc.mesh();
                if loaded.faces.is_empty() || loaded.vertices.is_empty() {
                    return Err(format!(
                        "assemble_parts part {part_name:?} checkpoint {raw_path:?} contains an empty mesh"
                    )
                    .into());
                }
                loaded.clone()
            }
            "primitive" => {
                let prim_obj = obj
                    .get("primitive")
                    .and_then(Value::as_object)
                    .ok_or_else(|| {
                        format!(
                            "assemble_parts part {part_name:?} with source='primitive' requires a 'primitive' object"
                        )
                    })?;
                build_assembly_primitive(prim_obj)?
            }
            other => {
                return Err(format!(
                    "assemble_parts part {part_name:?} has invalid source {other:?}; expected \"current\", \"checkpoint\", or \"primitive\""
                )
                .into());
            }
        };
        mesh_model::validate(&mesh)?;
        parts_map.insert(
            part_name.to_owned(),
            ResolvedPart {
                mesh,
                pivot: [0.0; 3],
                sockets: BTreeMap::new(),
            },
        );
    }

    let instances_arr = args
        .get("instances")
        .and_then(Value::as_array)
        .ok_or("assemble_parts requires an 'instances' array of 1..=64 instance objects")?;
    if instances_arr.is_empty() || instances_arr.len() > MAX_ASSEMBLY_INSTANCES {
        return Err(format!(
            "assemble_parts 'instances' requires 1..={MAX_ASSEMBLY_INSTANCES} entries (got {})",
            instances_arr.len()
        )
        .into());
    }

    let mut assembly_instances: Vec<Instance> = Vec::with_capacity(instances_arr.len());
    let mut placed_bounds: BTreeMap<String, ([f64; 3], [f64; 3])> = BTreeMap::new();
    let mut instance_reports: Vec<Value> = Vec::with_capacity(instances_arr.len());

    for (idx, item) in instances_arr.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("assemble_parts instances[{idx}] must be an object"))?;
        let inst_name = require_str(obj, "name")?;
        validate_assembly_name(inst_name, "instance name")?;
        if placed_bounds.contains_key(inst_name) {
            return Err(format!("assemble_parts duplicate instance name {inst_name:?}").into());
        }
        let part_name = require_str(obj, "part")?;
        let part = parts_map.get(part_name).ok_or_else(|| {
            format!("assemble_parts instance {inst_name:?} references unknown part {part_name:?}")
        })?;

        let translation = optional_vec3_f64(obj, "translation")?.unwrap_or([0.0, 0.0, 0.0]);
        let rotation_deg = optional_vec3_f64(obj, "rotation_deg")?.unwrap_or([0.0, 0.0, 0.0]);
        let mate_above = parse_mate(obj, "mate_above", inst_name)?;
        let mate_below = parse_mate(obj, "mate_below", inst_name)?;
        if mate_above.is_some() && mate_below.is_some() {
            return Err(format!(
                "assemble_parts instance {inst_name:?} cannot specify both 'mate_above' and 'mate_below'"
            )
            .into());
        }

        let rot_f64 = euler_xyz_matrix_f64(rotation_deg);
        let final_trans = if let Some((target_name, gap)) = mate_above {
            let (t_min, t_max) = placed_bounds.get(&target_name).ok_or_else(|| {
                format!(
                    "assemble_parts instance {inst_name:?} mate_above target {target_name:?} must reference an earlier instance"
                )
            })?;
            let (rot_min, rot_max) = rotated_mesh_aabb(&part.mesh, &rot_f64)?;
            let tx = 0.5 * (t_min[0] + t_max[0]);
            let ty = 0.5 * (t_min[1] + t_max[1]);
            let sx = 0.5 * (rot_min[0] + rot_max[0]);
            let sy = 0.5 * (rot_min[1] + rot_max[1]);
            [
                (tx - sx) + translation[0],
                (ty - sy) + translation[1],
                (t_max[2] + gap - rot_min[2]) + translation[2],
            ]
        } else if let Some((target_name, gap)) = mate_below {
            let (t_min, t_max) = placed_bounds.get(&target_name).ok_or_else(|| {
                format!(
                    "assemble_parts instance {inst_name:?} mate_below target {target_name:?} must reference an earlier instance"
                )
            })?;
            let (rot_min, rot_max) = rotated_mesh_aabb(&part.mesh, &rot_f64)?;
            let tx = 0.5 * (t_min[0] + t_max[0]);
            let ty = 0.5 * (t_min[1] + t_max[1]);
            let sx = 0.5 * (rot_min[0] + rot_max[0]);
            let sy = 0.5 * (rot_min[1] + rot_max[1]);
            [
                (tx - sx) + translation[0],
                (ty - sy) + translation[1],
                (t_min[2] - gap - rot_max[2]) + translation[2],
            ]
        } else {
            translation
        };

        let frame = Frame {
            translation: to_f32_vec3(final_trans, "assemble_parts instance translation")?,
            rotation: to_f32_mat3(rot_f64)?,
        };
        frame.validate()?;

        let (inst_min, inst_max) = frame_mesh_aabb(&part.mesh, &frame)?;
        placed_bounds.insert(inst_name.to_owned(), (inst_min, inst_max));
        instance_reports.push(json!({
            "name": inst_name,
            "part": part_name,
            "translation": frame.translation,
            "bounds": {
                "min": inst_min,
                "max": inst_max,
            },
        }));
        assembly_instances.push(Instance {
            name: inst_name.to_owned(),
            part: part_name.to_owned(),
            placement: Placement::Frame { frame },
        });
    }

    let output = assembly::resolve_parts(parts_map, &assembly_instances)?;

    let mut overall_bounds: Option<([f64; 3], [f64; 3])> = None;
    for &b in placed_bounds.values() {
        overall_bounds = Some(match overall_bounds {
            Some(acc) => aabb_union(acc, b),
            None => b,
        });
    }
    let (overall_min, overall_max) = overall_bounds.unwrap_or(([0.0; 3], [0.0; 3]));
    let overall_size = [
        overall_max[0] - overall_min[0],
        overall_max[1] - overall_min[1],
        overall_max[2] - overall_min[2],
    ];

    let minimum_clearance = optional_f64(args, "minimum_clearance")?.unwrap_or(0.0);
    if minimum_clearance < 0.0 {
        return Err("assemble_parts 'minimum_clearance' must be non-negative".into());
    }

    let clearance_pairs: Vec<assembly_clearance::Pair> = match args.get("clearance_pairs") {
        Some(Value::Array(arr)) => {
            let mut out = Vec::with_capacity(arr.len());
            for (idx, item) in arr.iter().enumerate() {
                let [first, second]: [String; 2] =
                    serde_json::from_value(item.clone()).map_err(|e| {
                        format!("assemble_parts clearance_pairs[{idx}] must be [instance_a, instance_b]: {e}")
                    })?;
                out.push(assembly_clearance::Pair {
                    first,
                    second,
                    minimum_clearance,
                });
            }
            out
        }
        None | Some(Value::Null) => {
            let mut out = Vec::new();
            let n = output.instances.len();
            if n >= 2 {
                'outer: for i in 0..n {
                    for j in (i + 1)..n {
                        out.push(assembly_clearance::Pair {
                            first: output.instances[i].name.clone(),
                            second: output.instances[j].name.clone(),
                            minimum_clearance,
                        });
                        if out.len() >= assembly_clearance::MAX_PAIRS {
                            break 'outer;
                        }
                    }
                }
            }
            out
        }
        Some(_) => {
            return Err(
                "assemble_parts 'clearance_pairs' must be an array of [instance_a, instance_b] pairs"
                    .into(),
            );
        }
    };

    let (all_clear, clearances_json) = if clearance_pairs.is_empty() {
        (true, Vec::new())
    } else {
        let report = assembly_clearance::inspect(
            &output,
            &assembly_clearance::Params {
                pairs: clearance_pairs,
            },
        )?;
        let rows: Vec<Value> = report
            .pairs
            .iter()
            .map(|p| {
                json!({
                    "first": p.first,
                    "second": p.second,
                    "classification": p.classification,
                    "minimum_surface_distance": p.minimum_surface_distance,
                    "clearance_pass": p.clearance_pass,
                })
            })
            .collect();
        (report.all_clear, rows)
    };

    let unit = crate::mcp::tools::parse_threemf_unit(optional_str(args, "unit")?)?;
    let mut exports = Map::new();

    if let Some(glb_path) = optional_str(args, "export_glb_path")? {
        let glb_path = glb_path.trim();
        if glb_path.is_empty() {
            return Err("assemble_parts 'export_glb_path' must be non-empty".into());
        }
        let glb_opts = export::Options {
            materials: session.materials.clone(),
            pivot: [0.0; 3],
        };
        let glb_bytes = assembly_export::glb(&output, &glb_opts)?;
        let check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
            .map_err(|err| format!("assembly GLB verification failed: {err}"))?;
        if check.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(format!(
                "assembly GLB verification reported issues: {}",
                check.get("issues").unwrap_or(&Value::Null)
            )
            .into());
        }
        crate::mcp::tools::write_bytes_atomic(Path::new(glb_path), &glb_bytes)?;
        exports.insert("glb_path".into(), json!(glb_path));
        exports.insert("glb_bytes".into(), json!(glb_bytes.len()));
    }

    if let Some(threemf_path) = optional_str(args, "export_3mf_path")? {
        let threemf_path = threemf_path.trim();
        if threemf_path.is_empty() {
            return Err("assemble_parts 'export_3mf_path' must be non-empty".into());
        }
        let threemf_bytes = to_3mf_assembly(&output, unit)?;
        mesh_model::threemf::verify_3mf(&threemf_bytes)
            .map_err(|err| format!("assembly 3MF verification failed: {err}"))?;
        crate::mcp::tools::write_bytes_atomic(Path::new(threemf_path), &threemf_bytes)?;
        exports.insert("threemf_path".into(), json!(threemf_path));
        exports.insert("threemf_bytes".into(), json!(threemf_bytes.len()));
    }

    let mut atlas_json: Option<Value> = None;
    if let Some(atlas_path) = optional_str(args, "export_atlas_glb_path")? {
        let atlas_path = atlas_path.trim();
        if atlas_path.is_empty() {
            return Err("assemble_parts 'export_atlas_glb_path' must be non-empty".into());
        }
        let atlas_opts = AssemblyAtlasOptions {
            resolution: atlas_resolution,
            material_name: atlas_material_name,
            default_preset: atlas_default_preset,
            default_top_coat: atlas_default_top_coat,
            part_presets,
            ..AssemblyAtlasOptions::default()
        };
        let report = assembly_export::bake_assembly_atlas(&output, &atlas_opts)?;
        let check = mesh_model::export_checks::check_glb_bytes(&report.glb_bytes)
            .map_err(|err| format!("assembly atlas GLB verification failed: {err}"))?;
        if check.get("ok").and_then(Value::as_bool) != Some(true) {
            return Err(format!(
                "assembly atlas GLB verification reported issues: {}",
                check.get("issues").unwrap_or(&Value::Null)
            )
            .into());
        }
        crate::mcp::tools::write_bytes_atomic(Path::new(atlas_path), &report.glb_bytes)?;
        exports.insert("atlas_glb_path".into(), json!(atlas_path));
        exports.insert("atlas_glb_bytes".into(), json!(report.glb_bytes.len()));
        atlas_json = Some(json!({
            "path": atlas_path,
            "bytes": report.glb_bytes.len(),
            "resolution": report.resolution,
            "total_triangles": report.total_triangles,
            "uv_coverage": report.uv_coverage,
            "uv_overlaps": report.uv_overlaps,
            "material_count": 1,
            "embedded_textures": report.embedded_textures.len(),
            "draw_calls": 1,
        }));
    }

    let mut response = json!({
        "part_count": output.parts.len(),
        "instance_count": output.instances.len(),
        "all_clear": all_clear,
        "bounds": {
            "min": overall_min,
            "max": overall_max,
            "size": overall_size,
        },
        "instances": instance_reports,
        "clearances": clearances_json,
        "exports": Value::Object(exports),
    });
    if let Some(atlas) = atlas_json {
        response["atlas"] = atlas;
    }

    Ok(ToolSuccess::Json(response))
}
