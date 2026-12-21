//! One-call parallel variant explorer (`explore_variants` MCP tool).
use crate::{
    Backend, MAX_PENDING, PendingEntry, Result, Session,
    mcp::{
        modeling,
        render::{CameraView, ShadingMode, VariantTile, mesh_bounds, render_variant_grid_png},
        tools::ToolSuccess,
    },
};
use base64::{Engine, engine::general_purpose::STANDARD};
use mesh_document::{Command as DocumentCommand, Document};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MIN_VARIANTS: usize = 2;
const MAX_VARIANTS: usize = 8;
pub(crate) const DEFAULT_TILE_SIZE: u32 = 224;
pub(crate) const MIN_TILE_SIZE: u32 = 160;
pub(crate) const MAX_TILE_SIZE: u32 = 320;

struct ParsedStep {
    op: String,
    args: Map<String, Value>,
}

struct ParsedVariant {
    name: String,
    request_id: String,
    commands: Vec<DocumentCommand>,
    steps: Vec<ParsedStep>,
    goals: Option<DocumentCommand>,
}

fn compile_variant_commands(
    doc: &Document,
    snapshot_json: Option<&str>,
    mut commands: Vec<DocumentCommand>,
    steps: Vec<ParsedStep>,
    goals: Option<DocumentCommand>,
) -> std::result::Result<Vec<DocumentCommand>, String> {
    if steps.is_empty() {
        if let Some(g) = goals {
            commands.push(g);
        }
        return Ok(commands);
    }

    if commands.is_empty() && steps.len() == 1 {
        let step = &steps[0];
        let compiled = modeling::compile_verb(doc.content(), &step.op, &step.args)
            .map_err(|e| e.to_string())?;
        commands.extend(compiled.commands);
        if let Some(g) = goals {
            commands.push(g);
        }
        return Ok(commands);
    }

    let owned_snapshot;
    let snap = match snapshot_json {
        Some(s) => s,
        None => {
            owned_snapshot = doc.to_compact_json().map_err(|e| e.to_string())?;
            owned_snapshot.as_str()
        }
    };
    let mut scratch = Document::from_json(snap).map_err(|e| e.to_string())?;
    let mut ref_backend = Backend::Reference;
    if !commands.is_empty() {
        scratch
            .apply_commands("__variant_base", commands.clone(), &mut ref_backend)
            .map_err(|e| e.to_string())?;
    }
    let total = steps.len();
    for (idx, step) in steps.into_iter().enumerate() {
        let compiled = modeling::compile_verb(scratch.content(), &step.op, &step.args)
            .map_err(|e| e.to_string())?;
        if idx + 1 < total {
            scratch
                .apply_commands(
                    format!("__variant_step_{idx}"),
                    compiled.commands.clone(),
                    &mut ref_backend,
                )
                .map_err(|e| e.to_string())?;
        }
        commands.extend(compiled.commands);
    }
    if let Some(g) = goals {
        commands.push(g);
    }
    Ok(commands)
}

fn parse_variants(session: &mut Session, args: &Map<String, Value>) -> Result<Vec<ParsedVariant>> {
    let raw_list = args
        .get("variants")
        .and_then(Value::as_array)
        .ok_or("explore_variants requires a 'variants' array of 2..=8 objects")?;
    if !(MIN_VARIANTS..=MAX_VARIANTS).contains(&raw_list.len()) {
        return Err(format!(
            "explore_variants requires between {MIN_VARIANTS} and {MAX_VARIANTS} variants (got {})",
            raw_list.len()
        )
        .into());
    }

    let mut seen_names = BTreeSet::new();
    let mut parsed = Vec::with_capacity(raw_list.len());
    for (idx, item) in raw_list.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("variants[{idx}] must be an object"))?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| format!("variants[{idx}] requires a non-empty string 'name'"))?
            .to_owned();
        if !seen_names.insert(name.clone()) {
            return Err(format!("duplicate variant name {name:?}").into());
        }

        let mut commands = Vec::new();
        if let Some(params_val) = obj.get("set_parameters")
            && !params_val.is_null()
        {
            let values: BTreeMap<String, f64> = serde_json::from_value(params_val.clone())
                .map_err(|e| format!("variants[{idx}].set_parameters invalid: {e}"))?;
            if values.is_empty() {
                return Err(format!("variants[{idx}].set_parameters must be non-empty").into());
            }
            commands.push(DocumentCommand::SetParameters { values });
        }
        if let Some(cmds_val) = obj.get("commands")
            && !cmds_val.is_null()
        {
            let extra: Vec<DocumentCommand> = serde_json::from_value(cmds_val.clone())
                .map_err(|e| format!("variants[{idx}].commands invalid: {e}"))?;
            commands.extend(extra);
        }
        let mut steps = Vec::new();
        if let Some(steps_val) = obj.get("steps")
            && !steps_val.is_null()
        {
            let raw_steps = steps_val
                .as_array()
                .ok_or_else(|| format!("variants[{idx}].steps must be an array"))?;
            for (sidx, step_val) in raw_steps.iter().enumerate() {
                let mut step_obj = step_val
                    .as_object()
                    .ok_or_else(|| format!("variants[{idx}].steps[{sidx}] must be an object"))?
                    .clone();
                let op = step_obj
                    .remove("op")
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .ok_or_else(|| {
                        format!("variants[{idx}].steps[{sidx}] requires string field 'op'")
                    })?;
                if !modeling::is_modeling_tool(&op)
                    && !matches!(op.as_str(), "build_primitive" | "mirror_weld")
                {
                    return Err(
                        format!("variants[{idx}].steps[{sidx}] has unsupported op {op:?}").into(),
                    );
                }
                steps.push(ParsedStep { op, args: step_obj });
            }
        }
        let mut goals_cmd = None;
        if let Some(goals_val) = obj.get("goals")
            && !goals_val.is_null()
        {
            let goals: Vec<mesh_document::guards::Goal> = serde_json::from_value(goals_val.clone())
                .map_err(|e| format!("variants[{idx}].goals invalid: {e}"))?;
            if !goals.is_empty() {
                goals_cmd = Some(DocumentCommand::CheckGoals { goals });
            }
        }
        if commands.is_empty() && steps.is_empty() {
            return Err(format!(
                "variants[{idx}] ({name:?}) must provide 'commands', 'steps', and/or 'set_parameters'"
            )
            .into());
        }

        let request_id = session.next_mcp_request_id(&format!("variant-{idx}"));
        parsed.push(ParsedVariant {
            name,
            request_id,
            commands,
            steps,
            goals: goals_cmd,
        });
    }
    Ok(parsed)
}

#[inline(never)]
pub(crate) fn tool_explore_variants(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    if session.session_mode() != "ordinary" {
        return Err(format!(
            "explore_variants requires ordinary session mode (currently {})",
            session.session_mode()
        )
        .into());
    }

    let expected_revision = match args.get("expected_revision") {
        None | Some(Value::Null) => session.document.revision(),
        Some(v) => v
            .as_u64()
            .ok_or("field \"expected_revision\" must be a nonnegative integer")?,
    };
    session.guard(expected_revision)?;

    let view_str = match args.get("view") {
        None | Some(Value::Null) => "three_quarter",
        Some(v) => v.as_str().ok_or("field \"view\" must be a string")?,
    };
    let view = CameraView::parse(view_str)?;
    if view == CameraView::QuadSheet {
        return Err(
            "explore_variants view must be a single camera view (three_quarter, front, back, left, right, top, bottom)"
                .into(),
        );
    }

    let tile_size = match args.get("tile_size") {
        None | Some(Value::Null) => DEFAULT_TILE_SIZE,
        Some(v) => {
            let n = v
                .as_u64()
                .ok_or("field \"tile_size\" must be a nonnegative integer")?;
            u32::try_from(n).map_err(|_| "field \"tile_size\" exceeds u32 range")?
        }
    };
    if !(MIN_TILE_SIZE..=MAX_TILE_SIZE).contains(&tile_size) {
        return Err(format!(
            "explore_variants tile_size must be in {MIN_TILE_SIZE}..={MAX_TILE_SIZE}"
        )
        .into());
    }

    let wireframe = match args.get("wireframe") {
        None | Some(Value::Null) => true,
        Some(v) => v.as_bool().ok_or("field \"wireframe\" must be a boolean")?,
    };

    let shading_str = match args.get("shading") {
        None | Some(Value::Null) => "clay",
        Some(v) => v.as_str().ok_or("field \"shading\" must be a string")?,
    };
    let shading = ShadingMode::parse(shading_str)?;

    let parsed_variants = parse_variants(session, args)?;
    let base_revision = session.document.revision();
    let parallel = matches!(session.backend, Backend::Reference);

    let evaluated: Vec<(String, std::result::Result<PendingEntry, String>)> = if parallel {
        let snapshot_json = session.document.to_compact_json()?;
        std::thread::scope(|scope| {
            let handles: Vec<_> = parsed_variants
                .into_iter()
                .map(|variant| {
                    let snapshot_ref = snapshot_json.as_str();
                    scope.spawn(move || {
                        let mut doc = match Document::from_json(snapshot_ref) {
                            Ok(d) => d,
                            Err(err) => return (variant.name, Err(err.to_string())),
                        };
                        let commands = match compile_variant_commands(
                            &doc,
                            Some(snapshot_ref),
                            variant.commands,
                            variant.steps,
                            variant.goals,
                        ) {
                            Ok(c) => c,
                            Err(err) => return (variant.name, Err(err)),
                        };
                        let mut backend = Backend::Reference;
                        match doc.prepare_commands(variant.request_id, commands, &mut backend) {
                            Ok(prepared) => (
                                variant.name,
                                Ok(PendingEntry::Variant {
                                    document: Box::new(doc),
                                    prepared,
                                }),
                            ),
                            Err(err) => (variant.name, Err(err.to_string())),
                        }
                    })
                })
                .collect();

            handles
                .into_iter()
                .map(|h| match h.join() {
                    Ok(res) => res,
                    Err(_) => (
                        "variant".to_owned(),
                        Err("variant evaluation worker panicked".to_owned()),
                    ),
                })
                .collect()
        })
    } else {
        parsed_variants
            .into_iter()
            .map(|variant| {
                let commands = match compile_variant_commands(
                    &session.document,
                    None,
                    variant.commands,
                    variant.steps,
                    variant.goals,
                ) {
                    Ok(c) => c,
                    Err(err) => return (variant.name, Err(err)),
                };
                match session.document.prepare_commands(
                    variant.request_id,
                    commands,
                    &mut session.backend,
                ) {
                    Ok(prepared) => (variant.name, Ok(PendingEntry::Owned(prepared))),
                    Err(err) => (variant.name, Err(err.to_string())),
                }
            })
            .collect()
    };

    let valid_count = evaluated.iter().filter(|(_, r)| r.is_ok()).count();
    let invalid_count = evaluated.len() - valid_count;
    if session.pending.len() + valid_count > MAX_PENDING {
        return Err(format!(
            "pending preview capacity ({MAX_PENDING}) would be exceeded ({} active + {valid_count} valid variants); commit or discard existing previews first",
            session.pending.len()
        )
        .into());
    }

    struct VariantRecord {
        name: String,
        token: Option<String>,
        stats_line: String,
        error: Option<String>,
        json_entry: Value,
    }

    let mut records = Vec::with_capacity(evaluated.len());
    for (name, outcome) in evaluated {
        match outcome {
            Ok(entry) => {
                let preview = entry.preview();
                let mesh = &preview.mesh;
                let vertices = mesh.vertices.len();
                let faces = mesh.faces.len();
                let edges = mesh.edges.len();
                let bounds = mesh_bounds(mesh);
                let size = bounds.map(|(lo, hi)| [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]]);
                let material_count = preview.game_assets.materials.len();
                let lod_count = preview.game_assets.lods.len();
                let collider_count = preview.game_assets.colliders.len();
                let token = session.allocate_pending_token(base_revision)?;
                session.pending.insert(token.clone(), entry);
                let stats_line = format!("V:{vertices} F:{faces}");
                let json_entry = json!({
                    "name": name,
                    "valid": true,
                    "token": token,
                    "vertices": vertices,
                    "faces": faces,
                    "edges": edges,
                    "bounds": bounds.map(|(lo, hi)| json!({"min": lo, "max": hi})),
                    "size": size,
                    "material_count": material_count,
                    "lod_count": lod_count,
                    "collider_count": collider_count,
                    "error": Value::Null,
                });
                records.push(VariantRecord {
                    name,
                    token: Some(token),
                    stats_line,
                    error: None,
                    json_entry,
                });
            }
            Err(err_msg) => {
                let json_entry = json!({
                    "name": name,
                    "valid": false,
                    "token": Value::Null,
                    "vertices": Value::Null,
                    "faces": Value::Null,
                    "edges": Value::Null,
                    "bounds": Value::Null,
                    "size": Value::Null,
                    "error": err_msg,
                });
                records.push(VariantRecord {
                    name,
                    token: None,
                    stats_line: "REJECTED".to_owned(),
                    error: Some(err_msg),
                    json_entry,
                });
            }
        }
    }

    let tiles: Vec<VariantTile<'_>> = records
        .iter()
        .map(|rec| {
            let mesh = rec
                .token
                .as_deref()
                .and_then(|tok| session.pending.get(tok))
                .map(|entry| &entry.preview().mesh);
            VariantTile {
                name: rec.name.clone(),
                valid: rec.token.is_some(),
                mesh,
                view,
                wireframe,
                shading,
                stats_line: rec.stats_line.clone(),
                error_detail: rec.error.clone(),
            }
        })
        .collect();

    let rendered = render_variant_grid_png(&tiles, tile_size)?;
    let png_base64 = STANDARD.encode(&rendered.png_bytes);
    let variant_rows: Vec<Value> = records.into_iter().map(|r| r.json_entry).collect();

    let metadata = json!({
        "view": view.as_str(),
        "tile_size": tile_size,
        "width": rendered.width,
        "height": rendered.height,
        "wireframe": wireframe,
        "shading": shading.as_str(),
        "parallel": parallel,
        "document_id": session.document.id(),
        "base_revision": base_revision,
        "valid_count": valid_count,
        "invalid_count": invalid_count,
        "variants": variant_rows,
        "bytes": rendered.png_bytes.len(),
    });

    Ok(ToolSuccess::ImageAndText {
        png_base64,
        metadata,
    })
}
