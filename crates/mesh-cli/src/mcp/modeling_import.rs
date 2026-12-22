//! Flat mesh import, repair, and isotropic remeshing MCP verbs (`import_mesh`, `repair_mesh`, `remesh_mesh`).
use super::*;
use mesh_model::{
    character_skin,
    game::GameOperation,
    import::{ImportOptions, RepairOptions, import_bytes, repair_mesh},
    remesh::{IsotropicRemeshOptions, isotropic_remesh},
};
use std::{borrow::Cow, path::Path};

const MAX_IMPORT_BYTES: usize = 32 * 1024 * 1024;
const DEFAULT_WELD_EPSILON: f64 = 1e-5;
const DEFAULT_MAX_HOLE_EDGES: u32 = 64;
const MIN_HOLE_EDGES: u32 = 3;
const MAX_HOLE_EDGES: u32 = 512;
const ROLE_LIST_LIMIT: usize = 64;
const DEFAULT_REMESH_ITERATIONS: u32 = 5;
const MIN_REMESH_ITERATIONS: u32 = 1;
const MAX_REMESH_ITERATIONS: u32 = 20;
const DEFAULT_REMESH_FEATURE_ANGLE_DEG: f64 = 35.0;
const DEFAULT_REMESH_RELAXATION: f64 = 0.5;
const DEFAULT_REMESH_MAX_TRIANGLES: u64 = 20_000;
const MIN_REMESH_MAX_TRIANGLES: u64 = 4;
const MAX_REMESH_MAX_TRIANGLES: u64 = 50_000;

pub(super) fn is_import_tool(name: &str) -> bool {
    matches!(name, "import_mesh" | "repair_mesh" | "remesh_mesh")
}

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "import_mesh",
            "Import an external .obj, .stl (binary or ASCII), .3mf, or .glb mesh from disk (path) or inline UTF-8 text (for OBJ / ASCII STL), with optional deterministic welding, winding orientation, hole filling, scaling, and origin centering. For .glb files, losslessly roundtrips PBR materials, embedded PNG textures, skeletal skins (bones + weights), morph targets, and animation clips into the session and commits through the document transaction log (full undo/redo + live viewport sync).",
            json!({
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Filesystem path to an .obj, .stl, .3mf, or .glb mesh file (mutually exclusive with 'text'; max 32 MiB)."
                    },
                    "text": {
                        "type": "string",
                        "description": "Inline UTF-8 OBJ or ASCII STL text (mutually exclusive with 'path'; max 32 MiB)."
                    },
                    "format": {
                        "type": "string",
                        "enum": ["auto", "obj", "stl", "3mf", "glb"],
                        "default": "auto",
                        "description": "Input format override; 'auto' infers from file extension or content."
                    },
                    "replace": {
                        "type": "boolean",
                        "default": true,
                        "description": "If true, replace the active mesh (resetting stale LODs/colliders/textures and replacing materials with imported ones if any); if false, append alongside existing geometry."
                    },
                    "auto_repair": {
                        "type": "boolean",
                        "default": true,
                        "description": "Convenience default for remove_degenerates, fix_winding, and fill_holes unless individually overridden."
                    },
                    "weld_epsilon": {
                        "type": "number",
                        "minimum": 0.0,
                        "default": DEFAULT_WELD_EPSILON,
                        "description": "Coincident vertex welding tolerance (>= 0; 0 disables welding)."
                    },
                    "remove_degenerates": {
                        "type": "boolean",
                        "description": "Drop degenerate and duplicate faces during import (defaults to auto_repair)."
                    },
                    "fix_winding": {
                        "type": "boolean",
                        "description": "Unify connected-shell face winding and outward orientation (defaults to auto_repair)."
                    },
                    "fill_holes": {
                        "type": "boolean",
                        "description": "Cap open boundary loops with <= max_hole_edges edges (defaults to auto_repair)."
                    },
                    "max_hole_edges": {
                        "type": "integer",
                        "minimum": MIN_HOLE_EDGES,
                        "maximum": MAX_HOLE_EDGES,
                        "default": DEFAULT_MAX_HOLE_EDGES,
                        "description": "Maximum boundary loop edge count to cap when fill_holes is enabled (3..=512)."
                    },
                    "scale": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "default": 1.0,
                        "description": "Positive uniform scale factor applied to imported coordinates."
                    },
                    "center_origin": {
                        "type": "boolean",
                        "default": false,
                        "description": "If true, translate imported geometry so its bounding-box center sits at [0, 0, 0]."
                    },
                    "include_auxiliary_nodes": {
                        "type": "boolean",
                        "default": false,
                        "description": "For GLB imports, include LOD1+ and UCX_/UBX_/UCP_ collider nodes instead of skipping them."
                    },
                    "allow_self_intersections": {
                        "type": "boolean",
                        "description": "Allow self-intersecting open geometry such as crossed alpha-cutout foliage cards during import (default false; auto-enabled for GLBs with AlphaMode::Mask double-sided materials when omitted)."
                    },
                    "output_prefix": {
                        "type": "string",
                        "default": "imported",
                        "description": "Prefix for the imported output role (default 'imported')."
                    },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "repair_mesh",
            "Deterministically repair the active mesh: weld coincident vertices, drop degenerate/duplicate faces, unify shell winding & outward orientation, and cap open boundary holes (<= max_hole_edges). Commits through the document transaction log with full undo/redo support.",
            json!({
                "type": "object",
                "properties": {
                    "weld_epsilon": {
                        "type": "number",
                        "minimum": 0.0,
                        "default": DEFAULT_WELD_EPSILON,
                        "description": "Coincident vertex welding tolerance (>= 0; 0 disables welding)."
                    },
                    "remove_degenerates": {
                        "type": "boolean",
                        "default": true,
                        "description": "Drop degenerate and duplicate faces."
                    },
                    "fix_winding": {
                        "type": "boolean",
                        "default": true,
                        "description": "Unify connected-shell face winding and outward orientation."
                    },
                    "fill_holes": {
                        "type": "boolean",
                        "default": true,
                        "description": "Cap open boundary loops with <= max_hole_edges edges."
                    },
                    "max_hole_edges": {
                        "type": "integer",
                        "minimum": MIN_HOLE_EDGES,
                        "maximum": MAX_HOLE_EDGES,
                        "default": DEFAULT_MAX_HOLE_EDGES,
                        "description": "Maximum boundary loop edge count to cap when fill_holes is enabled (3..=512)."
                    },
                    "dry_run": {
                        "type": "boolean",
                        "default": false,
                        "description": "If true, run repair diagnostics and return stats without mutating the document."
                    },
                    "output_prefix": {
                        "type": "string",
                        "default": "repaired",
                        "description": "Prefix for the repaired output role (default 'repaired')."
                    },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "remesh_mesh",
            "Re-mesh the active model either via feature-preserving Botsch-Kobbelt isotropic re-triangulation (mode='isotropic', default) or Voxel Mesh-to-SDF Shrinkwrap repair / arbitrary 3D offset / closed-solid shelling (mode='voxel_shrinkwrap'). Commits atomically through the document transaction log with full undo/redo support.",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["isotropic", "voxel_shrinkwrap"],
                        "default": "isotropic",
                        "description": "Remesh algorithm: 'isotropic' (Botsch-Kobbelt edge-length remeshing) or 'voxel_shrinkwrap' (watertight SDF shrinkwrap repair, 3D offset, or hollow shelling)."
                    },
                    "resolution": {
                        "type": "integer",
                        "minimum": 12,
                        "maximum": 128,
                        "default": 48,
                        "description": "Voxel grid resolution along the longest padded bbox axis for mode='voxel_shrinkwrap' (12..=128, default 48)."
                    },
                    "offset": {
                        "type": "number",
                        "default": 0.0,
                        "description": "3D solid offset in world units for mode='voxel_shrinkwrap' (>0 expands outward, <0 shrinks inward, default 0.0)."
                    },
                    "shell_thickness": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Optional hollow shell wall thickness (> 0) for mode='voxel_shrinkwrap'."
                    },
                    "target_edge_length": {
                        "type": "number",
                        "exclusiveMinimum": 0.0,
                        "description": "Optional target edge length (> 0). Defaults to automatic bbox_diag / 24."
                    },
                    "iterations": {
                        "type": "integer",
                        "minimum": MIN_REMESH_ITERATIONS,
                        "maximum": MAX_REMESH_ITERATIONS,
                        "default": DEFAULT_REMESH_ITERATIONS,
                        "description": "Number of split/collapse/flip/relaxation passes (1..=20, default 5)."
                    },
                    "feature_angle_deg": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 180.0,
                        "default": DEFAULT_REMESH_FEATURE_ANGLE_DEG,
                        "description": "Dihedral angle threshold in degrees above which edges are locked as sharp features (0..=180, default 35.0)."
                    },
                    "relaxation": {
                        "type": "number",
                        "minimum": 0.0,
                        "maximum": 1.0,
                        "default": DEFAULT_REMESH_RELAXATION,
                        "description": "Tangential smoothing blend factor per iteration (0..=1, default 0.5)."
                    },
                    "project_to_surface": {
                        "type": "boolean",
                        "default": true,
                        "description": "Re-project relaxed vertices back onto the original input surface (default true)."
                    },
                    "max_triangles": {
                        "type": "integer",
                        "minimum": MIN_REMESH_MAX_TRIANGLES,
                        "maximum": MAX_REMESH_MAX_TRIANGLES,
                        "default": DEFAULT_REMESH_MAX_TRIANGLES,
                        "description": "Hard upper cap on output triangle count (4..=50000, default 20000)."
                    },
                    "output_prefix": {
                        "type": "string",
                        "default": "remeshed",
                        "description": "Prefix for the remeshed output role (default 'remeshed')."
                    },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" }
                },
                "additionalProperties": false
            }),
            false,
        ),
    ]
}

fn mesh_counts_json(mesh: &PolyMesh) -> Value {
    json!({
        "vertices": mesh.vertices.len(),
        "edges": mesh.edges.len(),
        "faces": mesh.faces.len(),
    })
}

fn mesh_bounds_json(mesh: &PolyMesh) -> Value {
    let mut iter = mesh.vertices.values();
    let Some(&first) = iter.next() else {
        return Value::Null;
    };
    let mut min = first;
    let mut max = first;
    for pos in iter {
        for k in 0..3 {
            min[k] = min[k].min(pos[k]);
            max[k] = max[k].max(pos[k]);
        }
    }
    let size = [max[0] - min[0], max[1] - min[1], max[2] - min[2]];
    json!({
        "min": min,
        "max": max,
        "size": size,
    })
}

fn current_output_roles(session: &Session) -> Value {
    let entries: Vec<Value> = session
        .document
        .content()
        .outputs
        .iter()
        .take(ROLE_LIST_LIMIT)
        .map(|(name, sel)| json!({ "name": name, "count": sel.entities.len() }))
        .collect();
    Value::Array(entries)
}

fn parse_weld_epsilon(args: &Map<String, Value>, tool: &str) -> Result<f64> {
    let eps = optional_f64(args, "weld_epsilon")?.unwrap_or(DEFAULT_WELD_EPSILON);
    if eps < 0.0 {
        return Err(format!("{tool} 'weld_epsilon' must be >= 0 (got {eps})").into());
    }
    Ok(eps)
}

fn parse_max_hole_edges(args: &Map<String, Value>, tool: &str) -> Result<usize> {
    let max_edges = optional_u32(args, "max_hole_edges")?.unwrap_or(DEFAULT_MAX_HOLE_EDGES);
    if !(MIN_HOLE_EDGES..=MAX_HOLE_EDGES).contains(&max_edges) {
        return Err(format!(
            "{tool} 'max_hole_edges' must be in {MIN_HOLE_EDGES}..={MAX_HOLE_EDGES} (got {max_edges})"
        )
        .into());
    }
    Ok(max_edges as usize)
}

fn parse_output_prefix(args: &Map<String, Value>, tool: &str, default: &str) -> Result<String> {
    match optional_str(args, "output_prefix")? {
        None => Ok(default.to_owned()),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
                return Err(format!(
                    "{tool} 'output_prefix' must be a non-empty string without control characters"
                )
                .into());
            }
            Ok(trimmed.to_owned())
        }
    }
}

fn infer_format_from_path(path: &str) -> Option<&'static str> {
    let ext = Path::new(path).extension()?.to_str()?;
    match ext.to_ascii_lowercase().as_str() {
        "obj" => Some("obj"),
        "stl" => Some("stl"),
        "3mf" => Some("3mf"),
        "glb" => Some("glb"),
        _ => None,
    }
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

fn call_import_mesh(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "import_mesh")?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;

    let path_arg = optional_str(args, "path")?;
    let text_arg = optional_str(args, "text")?;
    let (bytes, inferred_hint): (Cow<'_, [u8]>, Option<&'static str>) = match (path_arg, text_arg) {
        (Some(_), Some(_)) => {
            return Err("import_mesh accepts either 'path' or 'text', not both".into());
        }
        (None, None) => {
            return Err("import_mesh requires either 'path' or 'text'".into());
        }
        (Some(raw_path), None) => {
            let file_path = raw_path.trim();
            if file_path.is_empty() {
                return Err("import_mesh 'path' must be non-empty".into());
            }
            let meta = std::fs::metadata(file_path)
                .map_err(|e| format!("import_mesh failed to inspect {file_path:?}: {e}"))?;
            if meta.len() > MAX_IMPORT_BYTES as u64 {
                return Err(format!(
                    "import_mesh file {file_path:?} is {} bytes, exceeding maximum 32 MiB ({MAX_IMPORT_BYTES} bytes)",
                    meta.len()
                )
                .into());
            }
            let data = std::fs::read(file_path)
                .map_err(|e| format!("import_mesh failed to read {file_path:?}: {e}"))?;
            if data.len() > MAX_IMPORT_BYTES {
                return Err(format!(
                    "import_mesh file {file_path:?} exceeds maximum 32 MiB ({MAX_IMPORT_BYTES} bytes)"
                )
                .into());
            }
            (Cow::Owned(data), infer_format_from_path(file_path))
        }
        (None, Some(raw_text)) => {
            if raw_text.trim().is_empty() {
                return Err("import_mesh 'text' must be non-empty".into());
            }
            if raw_text.len() > MAX_IMPORT_BYTES {
                return Err(format!(
                    "import_mesh 'text' is {} bytes, exceeding maximum 32 MiB ({MAX_IMPORT_BYTES} bytes)",
                    raw_text.len()
                )
                .into());
            }
            (Cow::Borrowed(raw_text.as_bytes()), None)
        }
    };

    let format_hint = match optional_str(args, "format")?.unwrap_or("auto") {
        "auto" => inferred_hint,
        "obj" => Some("obj"),
        "stl" => Some("stl"),
        "3mf" => Some("3mf"),
        "glb" => Some("glb"),
        other => {
            return Err(format!(
                "invalid import_mesh format {other:?}; expected \"auto\", \"obj\", \"stl\", \"3mf\", or \"glb\""
            )
            .into());
        }
    };

    let replace = optional_bool(args, "replace", true)?;
    let auto_repair = optional_bool(args, "auto_repair", true)?;
    let weld_epsilon = parse_weld_epsilon(args, "import_mesh")?;
    let remove_degenerates = optional_bool(args, "remove_degenerates", auto_repair)?;
    let fix_winding = optional_bool(args, "fix_winding", auto_repair)?;
    let fill_holes = optional_bool(args, "fill_holes", auto_repair)?;
    let max_hole_edges = parse_max_hole_edges(args, "import_mesh")?;
    let scale = optional_f64(args, "scale")?.unwrap_or(1.0);
    if scale <= 0.0 {
        return Err(format!("import_mesh 'scale' must be > 0 (got {scale})").into());
    }
    let center_origin = optional_bool(args, "center_origin", false)?;
    let include_auxiliary_nodes = optional_bool(args, "include_auxiliary_nodes", false)?;
    let explicit_allow_self_intersections = match args.get("allow_self_intersections") {
        None | Some(Value::Null) => None,
        Some(v) => Some(
            v.as_bool()
                .ok_or("field \"allow_self_intersections\" must be a boolean")?,
        ),
    };
    let is_glb = format_hint == Some("glb")
        || (format_hint.is_none() && bytes.len() >= 4 && &bytes[0..4] == b"glTF");
    let allow_self_intersections = explicit_allow_self_intersections
        .unwrap_or_else(|| is_glb && glb_has_double_sided_mask_material(&bytes));
    let output_prefix = parse_output_prefix(args, "import_mesh", "imported")?;

    let options = ImportOptions {
        scale,
        center_origin,
        weld_epsilon,
        remove_degenerates,
        fix_winding,
        fill_holes,
        max_hole_edges,
        include_auxiliary_nodes,
        allow_self_intersections,
    };

    let mut report = import_bytes(&bytes, format_hint, &options)?;
    let imported_materials = report.materials.len();
    let imported_textures = report.embedded_textures;
    let imported_skin = report.skin;

    let mut slot_remap: BTreeMap<u32, u32> = BTreeMap::new();
    if !replace && !report.materials.is_empty() {
        let mut used_slots: BTreeSet<u32> = session.materials.keys().copied().collect();
        for face in session.document.mesh().faces.values() {
            used_slots.insert(face.material);
        }
        let mut next_slot = used_slots
            .last()
            .map_or(0, |&max_slot| max_slot.saturating_add(1));
        for &old_slot in report.materials.keys() {
            let target_slot = if used_slots.insert(old_slot) {
                old_slot
            } else {
                while !used_slots.insert(next_slot) {
                    next_slot = next_slot
                        .checked_add(1)
                        .ok_or("material slot counter exhausted")?;
                }
                let allocated = next_slot;
                next_slot = next_slot.saturating_add(1);
                allocated
            };
            slot_remap.insert(old_slot, target_slot);
        }
        if slot_remap.iter().any(|(old, new)| old != new) {
            for face in report.mesh.faces.values_mut() {
                if let Some(&mapped) = slot_remap.get(&face.material) {
                    face.material = mapped;
                }
            }
        }
    }

    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("import_mesh"));
    let commands = vec![DocumentCommand::Operation {
        operation: Operation::Game(GameOperation::LoadMesh {
            mesh: Box::new(report.mesh),
            replace,
            allow_self_intersections,
        }),
        output_prefix: Some(output_prefix),
    }];

    let mut embedded_textures_imported = 0usize;
    let mut skin_imported = false;
    let mut skin_bones = 0usize;
    let mut skin_morph_targets = 0usize;
    let mut skin_clips = 0usize;
    let report_materials = report.materials;
    let report_material_names = report.material_names;
    let apply_res = session.apply_or_prepare_commands_with_assets(
        request_id,
        expected_revision,
        commands,
        false,
        ResponseDetail::Compact,
        |new_mesh, new_rev, assets| {
            if replace {
                assets.clear();
                assets.materials = report_materials;
                assets.material_names = report_material_names;
                if !imported_textures.is_empty() {
                    embedded_textures_imported = imported_textures.len();
                    assets.embedded_textures = imported_textures;
                }
                if let Some(skin) = imported_skin {
                    let rebound = character_skin::rebind(new_mesh, new_rev, &skin)?;
                    skin_bones = rebound.bones.len();
                    skin_morph_targets = rebound.morph_targets.len();
                    skin_clips = rebound.clips.len();
                    skin_imported = true;
                    assets.character_skin = Some(rebound);
                }
            } else {
                assets.lods.clear();
                assets.colliders.clear();
                for (old_slot, mat) in report_materials {
                    let target_slot = slot_remap.get(&old_slot).copied().unwrap_or(old_slot);
                    assets.materials.entry(target_slot).or_insert(mat);
                }
                if !imported_textures.is_empty() {
                    embedded_textures_imported = imported_textures.len();
                    for (tex_name, bytes) in imported_textures {
                        assets.embedded_textures.entry(tex_name).or_insert(bytes);
                    }
                }
                for (mat_name, old_slot) in report_material_names {
                    let target_slot = slot_remap.get(&old_slot).copied().unwrap_or(old_slot);
                    let final_name = if assets.material_names.contains_key(&mat_name) {
                        let mut suffix = 2u32;
                        let unique = loop {
                            let candidate = format!("{mat_name}_{suffix}");
                            if !assets.material_names.contains_key(&candidate) {
                                break candidate;
                            }
                            suffix += 1;
                        };
                        if let Some(m) = assets.materials.get_mut(&target_slot) {
                            m.name = Some(unique.clone());
                        }
                        unique
                    } else {
                        mat_name
                    };
                    assets.material_names.insert(final_name, target_slot);
                }
            }
            Ok(())
        },
    )?;

    let after_rev = session.document.revision();

    let mesh = session.document.mesh();
    let roles = apply_res
        .pointer("/receipt/outputs/roles")
        .cloned()
        .unwrap_or_else(|| json!([]));

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "format": report.format,
        "document_id": session.document.id(),
        "revision": after_rev,
        "counts": mesh_counts_json(mesh),
        "bounds": mesh_bounds_json(mesh),
        "source_vertices": report.source_vertices,
        "source_faces": report.source_faces,
        "imported_materials": imported_materials,
        "embedded_textures_imported": embedded_textures_imported,
        "skin_imported": skin_imported,
        "skin_bones": skin_bones,
        "skin_morph_targets": skin_morph_targets,
        "skin_clips": skin_clips,
        "allow_self_intersections": allow_self_intersections,
        "repair": report.stats,
        "roles": roles,
    })))
}

fn call_repair_mesh(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "repair_mesh")?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;

    let active = session.document.mesh();
    if active.faces.is_empty() || active.vertices.is_empty() {
        return Err(
            "repair_mesh requires a non-empty active mesh; build or import geometry first".into(),
        );
    }

    let weld_epsilon = parse_weld_epsilon(args, "repair_mesh")?;
    let remove_degenerates = optional_bool(args, "remove_degenerates", true)?;
    let fix_winding = optional_bool(args, "fix_winding", true)?;
    let fill_holes = optional_bool(args, "fill_holes", true)?;
    let max_hole_edges = parse_max_hole_edges(args, "repair_mesh")?;
    let dry_run = optional_bool(args, "dry_run", false)?;
    let output_prefix = parse_output_prefix(args, "repair_mesh", "repaired")?;

    let options = RepairOptions {
        weld_epsilon,
        remove_degenerates,
        fix_winding,
        fill_holes,
        max_hole_edges,
    };

    let preview = repair_mesh(session.document.mesh(), &options)?;
    if dry_run {
        let roles = current_output_roles(session);
        return Ok(ToolSuccess::Json(json!({
            "status": "ok",
            "dry_run": true,
            "document_id": session.document.id(),
            "revision": session.document.revision(),
            "counts": mesh_counts_json(&preview.mesh),
            "bounds": mesh_bounds_json(&preview.mesh),
            "repair": preview.stats,
            "roles": roles,
        })));
    }

    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("repair_mesh"));
    let commands = vec![DocumentCommand::Operation {
        operation: Operation::Game(GameOperation::RepairMesh { options }),
        output_prefix: Some(output_prefix),
    }];
    let apply_res = session.apply_or_prepare_commands_with_assets(
        request_id,
        expected_revision,
        commands,
        false,
        ResponseDetail::Compact,
        |_mesh, _rev, assets| {
            assets.lods.clear();
            assets.colliders.clear();
            Ok(())
        },
    )?;

    let after_rev = session.document.revision();

    let mesh = session.document.mesh();
    let roles = apply_res
        .pointer("/receipt/outputs/roles")
        .cloned()
        .unwrap_or_else(|| json!([]));

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "dry_run": false,
        "document_id": session.document.id(),
        "revision": after_rev,
        "counts": mesh_counts_json(mesh),
        "bounds": mesh_bounds_json(mesh),
        "repair": preview.stats,
        "roles": roles,
    })))
}

fn call_remesh_mesh(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    require_ordinary_mode(session, "remesh_mesh")?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    session.guard(expected_revision)?;

    let active = session.document.mesh();
    if active.faces.is_empty() || active.vertices.is_empty() {
        return Err(
            "remesh_mesh requires a non-empty active mesh; build or import geometry first".into(),
        );
    }

    let mode = optional_str(args, "mode")?.unwrap_or("isotropic");
    let output_prefix = parse_output_prefix(args, "remesh_mesh", "remeshed")?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("remesh_mesh"));

    if mode == "voxel_shrinkwrap" {
        let resolution = optional_u32(args, "resolution")?.unwrap_or(48);
        if !(12..=128).contains(&resolution) {
            return Err(format!(
                "remesh_mesh(mode='voxel_shrinkwrap') 'resolution' must be in 12..=128 (got {resolution})"
            )
            .into());
        }
        let offset_f64 = optional_f64(args, "offset")?.unwrap_or(0.0);
        if !offset_f64.is_finite() {
            return Err("remesh_mesh 'offset' must be finite".into());
        }
        let offset = offset_f64 as f32;
        if !offset.is_finite() {
            return Err("remesh_mesh 'offset' exceeds finite f32 range".into());
        }
        let shell_thickness = match optional_f64(args, "shell_thickness")? {
            None => None,
            Some(v) => {
                if !v.is_finite() || v <= 0.0 {
                    return Err(format!(
                        "remesh_mesh 'shell_thickness' must be finite and > 0 (got {v})"
                    )
                    .into());
                }
                let t = v as f32;
                if !t.is_finite() || t <= 0.0 {
                    return Err(
                        "remesh_mesh 'shell_thickness' exceeds finite positive f32 range".into(),
                    );
                }
                Some(t)
            }
        };
        let voxel_opts = mesh_model::game::VoxelRemeshOptions {
            resolution: resolution as usize,
            offset,
            shell_thickness,
            ..Default::default()
        };
        let res = mesh_model::game::voxel_remesh_mesh(session.document.mesh(), &voxel_opts)?;
        let commands = vec![DocumentCommand::Operation {
            operation: Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(res.mesh),
                replace: true,
                allow_self_intersections: false,
            }),
            output_prefix: Some(output_prefix),
        }];
        let apply_res = session.apply_or_prepare_commands_with_assets(
            request_id,
            expected_revision,
            commands,
            false,
            ResponseDetail::Compact,
            |_mesh, _rev, assets| {
                assets.lods.clear();
                assets.colliders.clear();
                assets.character_skin = None;
                Ok(())
            },
        )?;
        let after_rev = session.document.revision();
        let mesh = session.document.mesh();
        let roles = apply_res
            .pointer("/receipt/outputs/roles")
            .cloned()
            .unwrap_or_else(|| json!([]));
        return Ok(ToolSuccess::Json(json!({
            "status": "ok",
            "mode": "voxel_shrinkwrap",
            "document_id": session.document.id(),
            "revision": after_rev,
            "mesh": mesh_counts_json(mesh),
            "bounds": mesh_bounds_json(mesh),
            "stats": {
                "resolution": res.resolution,
                "grid_dims": res.grid_dims,
                "cell_size": res.cell_size,
                "input_triangles": res.input_triangle_count,
                "output_triangles": res.triangle_count,
                "vertex_count": res.vertex_count,
                "projected_to_surface": res.projected_to_surface,
            },
            "output_roles": roles,
        })));
    }
    if mode != "isotropic" {
        return Err(format!(
            "invalid remesh_mesh mode {mode:?}; expected \"isotropic\" or \"voxel_shrinkwrap\""
        )
        .into());
    }

    let target_edge_length = match optional_f64(args, "target_edge_length")? {
        None => None,
        Some(v) => {
            if !v.is_finite() || v <= 0.0 {
                return Err(
                    format!("remesh_mesh 'target_edge_length' must be > 0 (got {v})").into(),
                );
            }
            let as_f32 = v as f32;
            if !as_f32.is_finite() || as_f32 <= 0.0 {
                return Err(
                    "remesh_mesh 'target_edge_length' exceeds finite positive f32 range".into(),
                );
            }
            Some(as_f32)
        }
    };
    let iterations = optional_u32(args, "iterations")?.unwrap_or(DEFAULT_REMESH_ITERATIONS);
    if !(MIN_REMESH_ITERATIONS..=MAX_REMESH_ITERATIONS).contains(&iterations) {
        return Err(format!(
            "remesh_mesh 'iterations' must be in {MIN_REMESH_ITERATIONS}..={MAX_REMESH_ITERATIONS} (got {iterations})"
        )
        .into());
    }
    let feature_angle_f64 =
        optional_f64(args, "feature_angle_deg")?.unwrap_or(DEFAULT_REMESH_FEATURE_ANGLE_DEG);
    if !feature_angle_f64.is_finite() || !(0.0..=180.0).contains(&feature_angle_f64) {
        return Err(format!(
            "remesh_mesh 'feature_angle_deg' must be in 0..=180 (got {feature_angle_f64})"
        )
        .into());
    }
    let relaxation_f64 = optional_f64(args, "relaxation")?.unwrap_or(DEFAULT_REMESH_RELAXATION);
    if !relaxation_f64.is_finite() || !(0.0..=1.0).contains(&relaxation_f64) {
        return Err(
            format!("remesh_mesh 'relaxation' must be in 0..=1 (got {relaxation_f64})").into(),
        );
    }
    let project_to_surface = optional_bool(args, "project_to_surface", true)?;
    let max_triangles_u64 =
        optional_u64(args, "max_triangles")?.unwrap_or(DEFAULT_REMESH_MAX_TRIANGLES);
    if !(MIN_REMESH_MAX_TRIANGLES..=MAX_REMESH_MAX_TRIANGLES).contains(&max_triangles_u64) {
        return Err(format!(
            "remesh_mesh 'max_triangles' must be in {MIN_REMESH_MAX_TRIANGLES}..={MAX_REMESH_MAX_TRIANGLES} (got {max_triangles_u64})"
        )
        .into());
    }
    let options = IsotropicRemeshOptions {
        target_edge_length,
        iterations,
        feature_angle_deg: feature_angle_f64 as f32,
        relaxation: relaxation_f64 as f32,
        project_to_surface,
        max_triangles: max_triangles_u64 as usize,
    };

    let report = isotropic_remesh(session.document.mesh(), &options)?;

    let commands = vec![DocumentCommand::Operation {
        operation: Operation::Game(GameOperation::LoadMesh {
            mesh: Box::new(report.mesh),
            replace: true,
            allow_self_intersections: false,
        }),
        output_prefix: Some(output_prefix),
    }];
    let apply_res = session.apply_or_prepare_commands_with_assets(
        request_id,
        expected_revision,
        commands,
        false,
        ResponseDetail::Compact,
        |_mesh, _rev, assets| {
            assets.lods.clear();
            assets.colliders.clear();
            assets.character_skin = None;
            Ok(())
        },
    )?;

    let after_rev = session.document.revision();

    let mesh = session.document.mesh();
    let roles = apply_res
        .pointer("/receipt/outputs/roles")
        .cloned()
        .unwrap_or_else(|| json!([]));

    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "document_id": session.document.id(),
        "revision": after_rev,
        "mesh": mesh_counts_json(mesh),
        "bounds": mesh_bounds_json(mesh),
        "stats": {
            "input_triangles": report.stats.input_triangles,
            "output_triangles": report.stats.output_triangles,
            "splits": report.stats.splits,
            "collapses": report.stats.collapses,
            "flips": report.stats.flips,
            "target_edge_length": report.stats.target_edge_length,
            "mean_edge_length": report.stats.mean_edge_length,
            "min_angle_deg": report.stats.min_angle_deg,
        },
        "output_roles": roles,
    })))
}

pub(super) fn call_import_tool(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    match name {
        "import_mesh" => call_import_mesh(session, args),
        "repair_mesh" => call_repair_mesh(session, args),
        "remesh_mesh" => call_remesh_mesh(session, args),
        other => Err(format!("unknown import modeling tool {other:?}").into()),
    }
}
