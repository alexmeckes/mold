//! Focused LLM-ergonomic MCP surface backed by the stateful geometry Session.
use crate::{
    Result, Session,
    mcp::{
        modeling,
        render::{
            CameraOverride, CameraView, DEFAULT_SIZE, MAX_SIZE, MIN_SIZE, OverlayFlags,
            RenderOptions, RenderOverlayData, RoleLabel, ShadingMode,
            render_character_turnaround_png, render_expression_sheet_png,
            render_materials_from_view, render_png, render_pose_sheet_png, resolve_focus_role,
        },
        variants::{DEFAULT_TILE_SIZE, MAX_TILE_SIZE, MIN_TILE_SIZE, tool_explore_variants},
    },
    protocol::{CapabilitiesDetail, CommandScope, ObjUnits, Request, ResponseDetail, ViewMaterial},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use mesh_document::{Command as DocumentCommand, Document, EntityRef};
use mesh_model::{Operation, PolyMesh, Primitive};
use serde_json::{Map, Value, json};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

pub(crate) enum ToolSuccess {
    Json(Value),
    ImageAndText { png_base64: String, metadata: Value },
}

#[derive(Clone, Debug)]
pub(crate) struct CachedScenePrototype {
    pub mesh: PolyMesh,
    pub materials: BTreeMap<u32, mesh_model::game::export::Material>,
    pub embedded_textures: BTreeMap<String, Vec<u8>>,
}

#[derive(Clone, Debug)]
pub(crate) struct CachedScene {
    pub prototypes: BTreeMap<String, CachedScenePrototype>,
    pub instances: Vec<mesh_model::scene::SceneInstance>,
}

#[derive(Clone, Debug)]
pub(crate) struct CachedAssembly {
    pub output: mesh_model::assembly::Output,
    pub part_materials: BTreeMap<String, BTreeMap<u32, mesh_model::game::export::Material>>,
    pub part_textures: BTreeMap<String, BTreeMap<String, Vec<u8>>>,
}

pub(crate) fn store_session_scene(session: &mut Session, scene: CachedScene) {
    session.cached_scene = Some(scene);
}

pub(crate) fn store_session_assembly(session: &mut Session, assembly: CachedAssembly) {
    session.cached_assembly = Some(assembly);
}

fn load_session_scene(session: &Session) -> Option<&CachedScene> {
    session.cached_scene.as_ref()
}

fn load_session_assembly(session: &Session) -> Option<&CachedAssembly> {
    session.cached_assembly.as_ref()
}

fn clear_session_compositions(session: &mut Session) {
    session.cached_scene = None;
    session.cached_assembly = None;
}

pub(crate) fn is_known_tool(name: &str) -> bool {
    modeling::is_modeling_tool(name)
        || matches!(
            name,
            "discover_operations"
                | "describe_tool_contract"
                | "inspect_scene"
                | "measure_geometry"
                | "check_quality"
                | "build_primitive"
                | "apply_operations"
                | "prepare_edit"
                | "commit_edit"
                | "discard_edit"
                | "undo_redo"
                | "define_or_edit_program"
                | "manage_asset_or_precise"
                | "render_preview"
                | "explore_variants"
                | "export_mesh"
                | "kernel_raw"
        )
}

pub(crate) fn tool_def(
    name: &str,
    description: &str,
    input_schema: Value,
    read_only: bool,
) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
        "annotations": {
            "readOnlyHint": read_only
        }
    })
}

fn with_render_preview_lookdev_fields(mut schema: Value) -> Value {
    if let Some(props) = schema.get_mut("properties").and_then(Value::as_object_mut) {
        props.insert(
            "reference_png_path".into(),
            json!({
                "type": "string",
                "description": "Optional path to a 2D concept-art or turnaround reference PNG for perceptual lookdev alignment scoring (Silhouette IoU, aspect ratio, value histogram, color palette alignment, and actionable feedback under 'lookdev_alignment')."
            }),
        );
        props.insert(
            "extract_palette_colors".into(),
            json!({
                "type": "integer",
                "minimum": 2,
                "maximum": 12,
                "description": "Optional k (2..=12) to extract dominant linear/sRGB style swatches and MaterialGraph ColorRamp stops from reference_png_path (or from the rendered preview when reference_png_path is omitted) under 'extracted_palette'."
            }),
        );
    }
    schema
}

pub(crate) fn definitions() -> Value {
    let defs = vec![
        tool_def(
            "discover_operations",
            "Discover canonical geometry operations, task routes, and compact core_v2 capabilities/domain packs without mutating state.",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query (1..64 ASCII chars) over canonical operations, nested profile shapes, and domain terms." },
                    "task": { "type": "string", "description": "Modeling task name or alias (e.g. box, shell_cavity, profile_with_holes, through_cut, editable_program, reduce_mesh)." },
                    "detail": { "type": "string", "enum": ["core_v2", "compact", "full"], "default": "core_v2", "description": "Capabilities detail level when capabilities are included." },
                    "include_capabilities": { "type": "boolean", "description": "Include session capabilities catalog (defaults to true when neither query nor task is provided)." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 8, "default": 6 }
                },
                "additionalProperties": false
            }),
            true,
        ),
        tool_def(
            "describe_tool_contract",
            "Fetch the typed schema, semantic constraints, and runnable example for a specific operation or command before authoring.",
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["operation", "command"] },
                    "name": { "type": "string", "description": "Canonical operation or command name." },
                    "scope": { "type": "string", "enum": ["top_level", "transaction", "asset_transaction"], "description": "Optional scope filter when kind is 'command'." },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["kind", "name"],
                "additionalProperties": false
            }),
            true,
        ),
        tool_def(
            "inspect_scene",
            "Inspect the active scene (auto-routing status/full/program/path/resolve_target across ordinary, asset, and precise sessions).",
            json!({
                "type": "object",
                "properties": {
                    "view": {
                        "type": "string",
                        "enum": ["status", "full", "region", "face", "section", "program", "path", "history", "preview", "resolve_target"],
                        "default": "status"
                    },
                    "target": { "type": "object", "description": "Semantic Target object for region, face, section, preview, or resolve_target." },
                    "plane": { "type": "object", "description": "Cutting plane {origin: [x,y,z], normal: [x,y,z]} for view='section'." },
                    "token": { "type": "string", "description": "Optional prepared preview token for preview, face, or section inspection." },
                    "name": { "type": "string", "description": "Named path identifier for view='path'." },
                    "distances": { "type": "array", "items": { "type": "number" }, "description": "Optional sample distances for view='path'." },
                    "parameterization": { "description": "Optional path parameterization for view='path'." },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" },
                    "detail_limit": { "type": "integer", "minimum": 1, "maximum": 256, "default": 64 },
                    "max_corners": { "type": "integer", "minimum": 1, "maximum": 256, "default": 256 },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "expected_document_id": { "type": "string" },
                    "part": { "type": "string", "description": "Part name when inspecting part program, path, or targets in asset mode." }
                },
                "additionalProperties": false
            }),
            true,
        ),
        tool_def(
            "measure_geometry",
            "Run read-only geometric measurements: lossless measurement specs, ray casts, nearest surface point queries, or exact self-intersections.",
            json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["spec", "ray_cast", "nearest", "intersections"] },
                    "specification": { "type": "object", "description": "Measurement specification object for mode='spec' (parsed losslessly)." },
                    "metres_per_model_unit": { "type": "number", "default": 1.0 },
                    "sample_order": { "description": "Optional sample_order override for mode='spec'." },
                    "expected_document_id": { "type": "string" },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "origin": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "direction": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "point": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
                },
                "required": ["mode"],
                "additionalProperties": false
            }),
            true,
        ),
        tool_def(
            "check_quality",
            "Run read-only quality and verification checks: preflight, mesh_quality, uv_quality, lod_feasibility, attribute_preservation, verify_export, or character_audit. Note: mode='preflight' dry-runs a specific `request` (DocumentCommand / Operation dry-run: { kind: 'direct', operation } or { kind: 'target', target, operation }) before mutation; mode='character_audit' runs character readiness diagnostics (Z=0 foot grounding, watertightness, skin-weight coverage, animation stretch/clipping, and warnings) on the active mesh and optional character skin; full mesh validity, bounds, volume, Euler characteristic, and watertightness metrics are returned by inspect_scene(view='full', detail='compact'), and triangle shape metrics by check_quality(mode='mesh_quality').",
            json!({
                "type": "object",
                "properties": {
                    "mode": {
                        "type": "string",
                        "enum": ["preflight", "mesh_quality", "uv_quality", "lod_feasibility", "attribute_preservation", "verify_export", "character_audit"]
                    },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request": { "type": "object", "description": "Required for mode='preflight' (PreflightRequest: { kind: 'direct', operation: <Operation> } or { kind: 'target', target: <Target>, operation: <SelectionOperation> }) or mode='verify_export' (ExportCheckRequest)." },
                    "reference": { "type": "object", "description": "Optional reference PolyMesh for mesh_quality or required reference PolyMesh for attribute_preservation." },
                    "candidate": { "type": "object", "description": "Optional candidate PolyMesh for attribute_preservation." },
                    "options": { "type": "object", "description": "Mode-specific quality options." },
                    "selection": { "type": "string", "description": "Optional named face selection for uv_quality (omit or pass 'all' to inspect whole-mesh UV0 report)." },
                    "token": { "type": "string", "description": "Optional prepared preview token for uv_quality or attribute_preservation." },
                    "targets": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "description": "Decreasing triangle targets for lod_feasibility." },
                    "max_error": { "type": "number", "description": "Optional max vertex displacement error for lod_feasibility." },
                    "method": { "type": "string", "description": "Optional LOD method (midpoint, qem, quad_aware) for lod_feasibility." },
                    "ground_tolerance": { "type": "number", "minimum": 0.0, "description": "Optional Z=0 foot grounding tolerance in model units for mode='character_audit'." },
                    "clip_sample_steps": { "type": "integer", "minimum": 1, "description": "Optional number of sampled frames per animation clip for mode='character_audit'." },
                    "max_allowed_stretch": { "type": "number", "minimum": 1.0, "description": "Optional maximum allowed edge stretch ratio during animation checks for mode='character_audit'." }
                },
                "required": ["mode"],
                "additionalProperties": false
            }),
            true,
        ),
        tool_def(
            "build_primitive",
            "Create a starting 3D primitive (box, cylinder, sphere, cone, frustum, torus, capsule, plane, or profile) in an empty ordinary document. Auto-publishes cardinal face selections for immediate use without select_geometry: $top, $bottom, $front, $back, $right, $left for box; $top, $bottom, $side (when present) for cylinder and cone.",
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["box", "cylinder", "sphere", "cone", "frustum", "torus", "capsule", "plane", "profile"] },
                    "size": { "type": "array", "items": { "type": "number" }, "description": "[x, y, z] for box or [x, y] for plane." },
                    "radius": { "type": "number" },
                    "height": { "type": "number" },
                    "cylinder_height": { "type": "number" },
                    "bottom_radius": { "type": "number" },
                    "top_radius": { "type": "number" },
                    "major_radius": { "type": "number" },
                    "minor_radius": { "type": "number" },
                    "segments": { "type": "integer", "minimum": 3, "maximum": 64 },
                    "rings": { "type": "integer", "minimum": 2, "maximum": 63 },
                    "minor_segments": { "type": "integer", "minimum": 3, "maximum": 64 },
                    "hemisphere_rings": { "type": "integer", "minimum": 1, "maximum": 31 },
                    "profile": { "type": "object", "description": "Profile specification when kind='profile'." },
                    "output_prefix": { "type": "string" },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["kind"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "apply_operations",
            "Atomically apply a batch of document commands (with optional check_goals assertions) and publish a new revision.",
            json!({
                "type": "object",
                "properties": {
                    "commands": { "type": "array", "items": { "type": "object" }, "minItems": 1 },
                    "goals": { "type": "array", "items": { "type": "object" }, "description": "Optional Goal assertions appended as check_goals before publication." },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["commands"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "prepare_edit",
            "Validate and stage a batch of document commands into a private preview token without mutating the published document. Use render_preview or inspect_scene(view='preview') before commit_edit.",
            json!({
                "type": "object",
                "properties": {
                    "commands": { "type": "array", "items": { "type": "object" }, "minItems": 1 },
                    "goals": { "type": "array", "items": { "type": "object" }, "description": "Optional Goal assertions appended as check_goals." },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["commands"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "commit_edit",
            "Publish a previously prepared preview token (auto-routed across ordinary, asset, and precise sessions).",
            json!({
                "type": "object",
                "properties": {
                    "token": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" },
                    "request_id": { "type": "string", "description": "Required by asset_commit; auto-generated if omitted." }
                },
                "required": ["token"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "discard_edit",
            "Discard a prepared preview token without modifying the published document (auto-routed across ordinary, asset, and precise sessions).",
            json!({
                "type": "object",
                "properties": {
                    "token": { "type": "string" }
                },
                "required": ["token"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "undo_redo",
            "Undo or redo the last published revision (auto-routed across ordinary, asset, and precise sessions), or reset the session to a fresh empty document without restarting the server.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["undo", "redo", "reset"] },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["action"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "define_or_edit_program",
            "Define, replace, update parameters on, bake, or inspect a parametric modeling program.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["define", "replace", "set_parameters", "bake", "inspect"] },
                    "program": { "type": "object", "description": "Program definition for action='define' or 'replace'." },
                    "values": { "type": "object", "additionalProperties": { "type": "number" }, "description": "Parameter overrides for action='set_parameters'." },
                    "goals": { "type": "array", "items": { "type": "object" } },
                    "prepare_only": { "type": "boolean", "default": false },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "expected_document_id": { "type": "string" },
                    "request_id": { "type": "string" },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["action"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "manage_asset_or_precise",
            "Enter and operate the multi-part asset (local_parts_v1) or f64 precise (precise_polygon_mesh_v1) session namespaces, including precise auto_bake and quantize_to_standard.",
            json!({
                "type": "object",
                "properties": {
                    "namespace": { "type": "string", "enum": ["asset", "precise"] },
                    "action": { "type": "string", "description": "Action suffix without namespace prefix (e.g. begin, inspect, apply, preview, prepare, commit, discard, assemble, resolve, undo, redo, save, load, quantize_to_standard)." },
                    "params": { "type": "object", "description": "Action-specific parameters matching the typed asset_* or precise_* command envelope (e.g. auto_bake for precise begin, max_world_error for precise quantize_to_standard)." }
                },
                "required": ["namespace", "action"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "render_preview",
            "Render a visual preview of the published mesh, a prepared preview token, or the latest build_scene/assemble_parts composition (source='active'|'scene'|'assembly'). format='png' returns a native MCP image/png content block supporting single views (including posed/morphed preview via clip_name, clip_time, and morph_weights), 2x2 quad_sheet, 4-panel character_turnaround critique sheets (FRONT with X=0 centerline & 8-head proportion ruler, SIDE with height ticks, BACK with centerline, and 3/4 HEAD closeup), 2x2 facial expression_sheet (NEUTRAL + up to 3 morphed head closeups via morph_names), and 2x2 animation pose_sheet (BIND + clip at 25%/50%/75%), with optional 2x2 AA, crevice AO, perspective/orthographic projection, cutaway section_plane, HUD annotations, semantic face role callouts, and clay/normals/material/vcolor shading (including embedded PBR albedo/MR/normal/AO textures, decals, alpha-cutout foliage cards, and COLOR_0 vertex colors); format='html' writes an interactive standalone HTML viewer.",
            with_render_preview_lookdev_fields(json!({
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "enum": ["active", "scene", "assembly"],
                        "default": "active",
                        "description": "Geometry source to render: 'active' (default active mesh/token/LOD), 'scene' (latest build_scene instanced world), or 'assembly' (latest assemble_parts mated assembly)."
                    },
                    "format": { "type": "string", "enum": ["png", "html"], "default": "png" },
                    "view": {
                        "type": "string",
                        "enum": ["three_quarter", "front", "back", "left", "right", "top", "bottom", "quad_sheet", "character_turnaround", "expression_sheet", "pose_sheet"],
                        "default": "three_quarter",
                        "description": "Camera view preset: single orthographic/perspective view, 2x2 'quad_sheet', 4-panel 'character_turnaround' critique sheet (FRONT/SIDE/BACK/3/4 HEAD with 8-head ruler and X=0 centerline), 2x2 facial 'expression_sheet' (NEUTRAL + up to 3 morph targets), or 2x2 animation 'pose_sheet' (BIND + clip at 25%/50%/75%)."
                    },
                    "size": { "type": "integer", "minimum": MIN_SIZE, "maximum": MAX_SIZE, "default": DEFAULT_SIZE },
                    "wireframe": { "type": "boolean", "default": false },
                    "annotate": { "type": "boolean", "default": true, "description": "Draw view title badge, WxDxH dimension header, and bottom-left RGB axis triad." },
                    "labels": { "type": "boolean", "default": false, "description": "Project named face output role centroids onto the image as non-overlapping callout pins." },
                    "label_roles": { "type": "array", "items": { "type": "string" }, "description": "Optional subset of role/selection names to label (auto-enables labels)." },
                    "shading": { "type": "string", "enum": ["clay", "normals", "material", "vcolor"], "default": "clay", "description": "Surface shading mode: warm studio clay, unlit RGB world normals, PBR material (embedded albedo/metallic-roughness/normal/AO maps, decals, alpha-cutout cards, and COLOR_0 tinting), or unlit COLOR_0 vertex colors." },
                    "aa": { "type": "boolean", "default": true, "description": "Enable 2x2 supersampled anti-aliasing." },
                    "ao": { "type": "boolean", "default": true, "description": "Enable screen-space ambient occlusion in crevices." },
                    "perspective": { "type": "boolean", "default": false, "description": "Use perspective projection instead of orthographic." },
                    "clip_name": { "type": "string", "description": "Optional animation clip name to evaluate at clip_time (or select clip for view='pose_sheet'). Requires an active character rig." },
                    "clip_time": { "type": "number", "minimum": 0.0, "description": "Optional animation timestamp in seconds (>= 0.0) for posed single-view or turnaround preview. Requires an active character rig." },
                    "morph_weights": {
                        "type": "object",
                        "additionalProperties": { "type": "number", "minimum": -2.0, "maximum": 2.0 },
                        "description": "Optional map of morph target name -> finite weight (-2.0..=2.0) applied before rendering. Requires an active character rig."
                    },
                    "morph_names": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional explicit morph target names (up to 3) for view='expression_sheet'."
                    },
                    "section_plane": {
                        "type": "object",
                        "description": "Optional cutaway section plane { origin: [x, y, z], normal: [x, y, z] } clipping geometry on the positive half-space.",
                        "properties": {
                            "origin": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                            "normal": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 }
                        },
                        "required": ["origin", "normal"],
                        "additionalProperties": false
                    },
                    "camera_eye": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Optional custom world-space camera eye position [x, y, z] for look-at framing."
                    },
                    "camera_target": {
                        "type": "array",
                        "items": { "type": "number" },
                        "minItems": 3,
                        "maxItems": 3,
                        "description": "Optional custom world-space camera look-at target [x, y, z]."
                    },
                    "focus_role": {
                        "type": "string",
                        "description": "Optional semantic $role or named selection to frame tightly (zooming into a local feature, joint, pocket, or seam)."
                    },
                    "show_bones": {
                        "type": "boolean",
                        "default": false,
                        "description": "Overlay 3D skeleton bone shafts and joint markers from the active character rig (respecting clip_name/clip_time pose)."
                    },
                    "show_colliders": {
                        "type": "boolean",
                        "default": false,
                        "description": "Overlay 3D collision hull wireframes (cyan) and ragdoll capsules (orange) from the active document."
                    },
                    "show_sockets": {
                        "type": "boolean",
                        "default": false,
                        "description": "Overlay 3D RGB XYZ axis triads for bone-attached sockets from the active document."
                    },
                    "token": { "type": "string", "description": "Optional prepared preview token to render an unpublished candidate." },
                    "lod_level": { "type": "integer", "minimum": 0, "maximum": 8, "description": "Optional LOD level to render (0 = base mesh, 1..=8 = generated LOD from generate_lods)." },
                    "path": { "type": "string", "description": "Output file path (required for format='html'; optional to also write PNG to disk)." },
                    "overlays": { "type": "array", "items": { "type": "object" }, "description": "Optional overlays for HTML view_preview." },
                    "materials": { "type": "object", "description": "Optional material ID -> ViewMaterial visual overrides (merged on top of session PBR materials)." },
                    "gameplay_audit": { "type": "boolean", "default": false, "description": "When true with format='png', run perceptual gameplay-camera readability audit (silhouette coverage, aspect ratio, distinctiveness, negative-space pockets, focal-vs-body role contrast, interior Sobel shading energy) and attach report under 'gameplay_audit'." },
                    "camera_distance": { "type": "number", "exclusiveMinimum": 0.0, "default": 12.0, "description": "Gameplay camera distance in meters for gameplay_audit (default 12.0; e.g. 16.0 for isometric)." },
                    "fov_deg": { "type": "number", "minimum": 10.0, "maximum": 120.0, "default": 45.0, "description": "Vertical camera FOV in degrees for gameplay_audit (default 45.0)." },
                    "elevation_deg": { "type": "number", "minimum": -80.0, "maximum": 80.0, "default": 18.0, "description": "Camera elevation angle in degrees for gameplay_audit (default 18.0)." },
                    "baseline_png_path": { "type": "string", "description": "Optional path to a baseline PNG render for deterministic PSNR/SSIM visual regression diffing ('visual_diff')." },
                    "heatmap_png_path": { "type": "string", "description": "Optional output path to write the per-pixel visual diff heatmap PNG when baseline_png_path is provided." }
                },
                "additionalProperties": false
            })),
            true,
        ),
        tool_def(
            "explore_variants",
            "Evaluate 2..=8 design variants in parallel (CPU reference mode) against the current ordinary document, stage each valid variant as a committable preview token, and return a labeled PASS/FAIL visual comparison grid PNG plus structured metrics.",
            json!({
                "type": "object",
                "properties": {
                    "variants": {
                        "type": "array",
                        "minItems": 2,
                        "maxItems": 8,
                        "items": {
                            "type": "object",
                            "properties": {
                                "name": { "type": "string", "description": "Unique label for this variant (e.g. 'wall_2mm')." },
                                "commands": { "type": "array", "items": { "type": "object" }, "description": "Optional list of ordinary DocumentCommands for direct/selection edits." },
                                "steps": {
                                    "type": "array",
                                    "items": {
                                        "type": "object",
                                        "properties": {
                                            "op": {
                                                "type": "string",
                                                "enum": [
                                                    "build_primitive",
                                                    "select_geometry",
                                                    "extrude_faces",
                                                    "inset_faces",
                                                    "bevel_edges",
                                                    "boolean_op",
                                                    "sketch_extrude",
                                                    "transform_or_pattern",
                                                    "mirror_weld",
                                                    "subdivide_or_smooth",
                                                    "remesh_mesh",
                                                    "revolve_profile",
                                                    "loft_sections",
                                                    "sweep_profile",
                                                    "shell_solid",
                                                    "plane_cut",
                                                    "deform_mesh",
                                                    "assign_material",
                                                    "unwrap_and_pack_uvs",
                                                    "set_auto_smooth",
                                                    "generate_lods",
                                                    "build_collision_hull",
                                                    "build_architecture",
                                                    "build_foliage",
                                                    "build_terrain",
                                                    "sculpt_stroke",
                                                    "sculpt_noise",
                                                    "reshape_arap"
                                                ]
                                            }
                                        },
                                        "required": ["op"],
                                        "additionalProperties": true
                                    },
                                    "description": "Optional list of high-level flat modeling verb steps compiled via the same verb compiler as the top-level MCP modeling tools."
                                },
                                "set_parameters": { "type": "object", "additionalProperties": { "type": "number" }, "description": "Optional parameter overrides for sweeping an active Program." },
                                "goals": { "type": "array", "items": { "type": "object" }, "description": "Optional Goal assertions appended as check_goals." }
                            },
                            "required": ["name"],
                            "additionalProperties": false
                        }
                    },
                    "view": {
                        "type": "string",
                        "enum": ["three_quarter", "front", "back", "left", "right", "top", "bottom"],
                        "default": "three_quarter"
                    },
                    "tile_size": { "type": "integer", "minimum": MIN_TILE_SIZE, "maximum": MAX_TILE_SIZE, "default": DEFAULT_TILE_SIZE },
                    "wireframe": { "type": "boolean", "default": true },
                    "shading": { "type": "string", "enum": ["clay", "normals", "material"], "default": "clay" },
                    "expected_revision": { "type": "integer", "minimum": 0 }
                },
                "required": ["variants"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "export_mesh",
            "Export OBJ, GLB, STL (binary or ASCII), 3MF, or MOLDPAK1 zero-parse Kiln binary asset bundles (export_moldpack), save or load native JSON/binary checkpoints, or import OBJ (auto-routed across ordinary, asset, and precise sessions).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["export_obj", "export_glb", "export_stl", "export_3mf", "export_moldpack", "save", "save_compact", "save_current", "save_binary", "load", "load_binary", "import_obj"] },
                    "path": { "type": "string" },
                    "triangulated": { "type": "boolean", "default": false },
                    "ascii": { "type": "boolean", "default": false, "description": "When true with action='export_stl', write ASCII STL instead of compact binary STL." },
                    "unit": { "type": "string", "enum": ["millimeter", "centimeter", "meter", "inch"], "default": "millimeter", "description": "Physical model unit for action='export_3mf'." },
                    "units": { "type": "string", "enum": ["model", "metres"], "default": "model" },
                    "metres_per_model_unit": { "type": "number", "default": 1.0 },
                    "options": { "type": "object", "description": "Format-specific export/import options." },
                    "asset_name": { "type": "string", "default": "asset", "description": "Root node name for single-mesh or bundled GLB export (and LOD/collider prefix for bundled GLB, e.g. 'sci_fi_crate' -> 'sci_fi_crate_LOD0', 'UCX_sci_fi_crate_0'), or solid/object name for STL/3MF export." },
                    "include_lods": { "type": "boolean", "description": "Include generated session LODs in bundled GLB export (defaults to true when fresh LODs exist for the current revision)." },
                    "include_colliders": { "type": "boolean", "description": "Include generated session collision hulls in bundled GLB export (defaults to true when fresh colliders exist for the current revision)." },
                    "texture_files": { "type": "object", "additionalProperties": { "type": "string" }, "description": "Optional mapping of logical texture URI -> local PNG file path to embed in GLB." },
                    "target": { "type": "object", "description": "Face target required for precise export_glb." },
                    "placement": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3, "description": "Placement required for precise export_glb." },
                    "max_world_error": { "type": "number", "description": "Max world error required for precise export_glb." },
                    "expected_revision": { "type": "integer", "minimum": 0 },
                    "detail": { "type": "string", "enum": ["compact", "full"], "default": "compact" }
                },
                "required": ["action", "path"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "kernel_raw",
            "Lossless escape hatch to execute any typed JSONL kernel request object directly.",
            json!({
                "type": "object",
                "properties": {
                    "request": { "type": "object", "description": "Complete JSONL request object including its 'command' tag." }
                },
                "required": ["request"],
                "additionalProperties": false
            }),
            false,
        ),
    ];
    let mut all = defs;
    all.extend(modeling::definitions());
    Value::Array(all)
}

pub(crate) fn require_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing required string field {key:?}").into())
}

pub(crate) fn optional_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<Option<&'a str>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_str()
            .map(Some)
            .ok_or_else(|| format!("field {key:?} must be a string").into()),
    }
}

pub(crate) fn optional_bool(obj: &Map<String, Value>, key: &str, default: bool) -> Result<bool> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| format!("field {key:?} must be a boolean").into()),
    }
}

fn optional_bool_opt(obj: &Map<String, Value>, key: &str) -> Result<Option<bool>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("field {key:?} must be a boolean").into()),
    }
}

pub(crate) fn optional_u64(obj: &Map<String, Value>, key: &str) -> Result<Option<u64>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("field {key:?} must be a nonnegative integer").into()),
    }
}

pub(crate) fn optional_f32(obj: &Map<String, Value>, key: &str) -> Result<Option<f32>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .map(|n| Some(n as f32))
            .ok_or_else(|| format!("field {key:?} must be a number").into()),
    }
}

pub(crate) fn require_f32(obj: &Map<String, Value>, key: &str) -> Result<f32> {
    optional_f32(obj, key)?.ok_or_else(|| format!("missing required numeric field {key:?}").into())
}

pub(crate) fn optional_u32(obj: &Map<String, Value>, key: &str) -> Result<Option<u32>> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => {
            let n = v
                .as_u64()
                .ok_or_else(|| format!("field {key:?} must be a nonnegative integer"))?;
            u32::try_from(n)
                .map(Some)
                .map_err(|_| format!("field {key:?} exceeds u32 range").into())
        }
    }
}

fn parse_response_detail(
    obj: &Map<String, Value>,
    default: ResponseDetail,
) -> Result<ResponseDetail> {
    match optional_str(obj, "detail")? {
        None => Ok(default),
        Some("compact") => Ok(ResponseDetail::Compact),
        Some("full") => Ok(ResponseDetail::Full),
        Some(other) => {
            Err(format!("invalid detail {other:?}; expected \"compact\" or \"full\"").into())
        }
    }
}

fn parse_capabilities_detail(
    obj: &Map<String, Value>,
    default: CapabilitiesDetail,
) -> Result<CapabilitiesDetail> {
    match optional_str(obj, "detail")? {
        None => Ok(default),
        Some("core_v2") => Ok(CapabilitiesDetail::CoreV2),
        Some("compact") => Ok(CapabilitiesDetail::Compact),
        Some("full") => Ok(CapabilitiesDetail::Full),
        Some(other) => Err(format!(
            "invalid capabilities detail {other:?}; expected \"core_v2\", \"compact\", or \"full\""
        )
        .into()),
    }
}

fn parse_goals(obj: &Map<String, Value>) -> Result<Vec<mesh_document::guards::Goal>> {
    match obj.get("goals") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(v) => Ok(serde_json::from_value(v.clone())?),
    }
}

pub(crate) fn parse_vec3_f64(obj: &Map<String, Value>, key: &str) -> Result<[f64; 3]> {
    let val = obj
        .get(key)
        .ok_or_else(|| format!("missing required field {key:?}"))?;
    Ok(serde_json::from_value(val.clone())?)
}

fn parse_materials(obj: &Map<String, Value>) -> Result<BTreeMap<u32, ViewMaterial>> {
    match obj.get("materials") {
        None | Some(Value::Null) => Ok(BTreeMap::new()),
        Some(v) => {
            // Reuse Request::View's canonical key & factor validation via serde.
            let wrapper = json!({"command": "view", "path": "preview.html", "materials": v});
            match serde_json::from_value::<Request>(wrapper)? {
                Request::View { materials, .. } => Ok(materials),
                _ => unreachable!(),
            }
        }
    }
}

fn lossless_arguments_from_line(raw_line: Option<&str>) -> Result<Option<Value>> {
    let Some(line) = raw_line else {
        return Ok(None);
    };
    let parsed = mesh_model::export_checks::json_input::parse_lossless(line)?;
    Ok(parsed
        .get("params")
        .and_then(|p| p.get("arguments"))
        .cloned())
}

pub(crate) fn build_primitive_from_args(args: &Map<String, Value>) -> Result<Primitive> {
    let kind = require_str(args, "kind")?;
    match kind {
        "box" => {
            let size: [f32; 3] = match args.get("size") {
                Some(v) => serde_json::from_value(v.clone())?,
                None => [1.0, 1.0, 1.0],
            };
            Ok(Primitive::Box { size })
        }
        "plane" => {
            let size: [f32; 2] = match args.get("size") {
                Some(v) => serde_json::from_value(v.clone())?,
                None => [1.0, 1.0],
            };
            Ok(Primitive::Plane { size })
        }
        "cylinder" => Ok(Primitive::Cylinder {
            radius: require_f32(args, "radius")?,
            height: require_f32(args, "height")?,
            segments: optional_u32(args, "segments")?.unwrap_or(24),
        }),
        "sphere" => Ok(Primitive::Sphere {
            radius: require_f32(args, "radius")?,
            segments: optional_u32(args, "segments")?.unwrap_or(24),
            rings: optional_u32(args, "rings")?.unwrap_or(16),
        }),
        "cone" => Ok(Primitive::Cone {
            radius: require_f32(args, "radius")?,
            height: require_f32(args, "height")?,
            segments: optional_u32(args, "segments")?.unwrap_or(24),
        }),
        "frustum" => Ok(Primitive::Frustum {
            bottom_radius: require_f32(args, "bottom_radius")?,
            top_radius: require_f32(args, "top_radius")?,
            height: require_f32(args, "height")?,
            segments: optional_u32(args, "segments")?.unwrap_or(24),
        }),
        "torus" => Ok(Primitive::Torus {
            major_radius: require_f32(args, "major_radius")?,
            minor_radius: require_f32(args, "minor_radius")?,
            segments: optional_u32(args, "segments")?.unwrap_or(24),
            minor_segments: optional_u32(args, "minor_segments")?.unwrap_or(12),
        }),
        "capsule" => Ok(Primitive::Capsule {
            radius: require_f32(args, "radius")?,
            cylinder_height: require_f32(args, "cylinder_height")?,
            segments: optional_u32(args, "segments")?.unwrap_or(24),
            hemisphere_rings: optional_u32(args, "hemisphere_rings")?.unwrap_or(8),
        }),
        "profile" => {
            let profile_val = args
                .get("profile")
                .ok_or("missing required 'profile' object for kind='profile'")?;
            let profile: mesh_model::Profile = serde_json::from_value(profile_val.clone())?;
            Ok(Primitive::Profile { profile })
        }
        other => Err(format!("unknown primitive kind {other:?}").into()),
    }
}

fn face_selection_centroid(
    mesh: &PolyMesh,
    selection: &mesh_document::Selection,
) -> Option<[f32; 3]> {
    let mut vertex_ids = BTreeSet::new();
    for entity in &selection.entities {
        if let EntityRef::Face(fid) = entity
            && let Some(face) = mesh.faces.get(fid)
        {
            for &vid in &face.vertices {
                vertex_ids.insert(vid);
            }
        }
    }
    if vertex_ids.is_empty() {
        return None;
    }
    let mut sum = [0.0f64; 3];
    let mut count = 0usize;
    for vid in vertex_ids {
        if let Some(&pos) = mesh.vertices.get(&vid) {
            sum[0] += f64::from(pos[0]);
            sum[1] += f64::from(pos[1]);
            sum[2] += f64::from(pos[2]);
            count += 1;
        }
    }
    if count == 0 {
        return None;
    }
    let inv = 1.0 / count as f64;
    Some([
        (sum[0] * inv) as f32,
        (sum[1] * inv) as f32,
        (sum[2] * inv) as f32,
    ])
}

fn collect_role_labels(
    mesh: &PolyMesh,
    outputs: &BTreeMap<String, mesh_document::Selection>,
    selections: &BTreeMap<String, mesh_document::Selection>,
    filter: Option<&[String]>,
) -> Vec<RoleLabel> {
    let mut labels = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(requested) = filter {
        for name in requested {
            if !seen.insert(name.clone()) {
                continue;
            }
            if let Some(sel) = outputs.get(name).or_else(|| selections.get(name))
                && let Some(position) = face_selection_centroid(mesh, sel)
            {
                labels.push(RoleLabel {
                    name: name.clone(),
                    position,
                });
            }
        }
        return labels;
    }

    for (name, sel) in outputs {
        if let Some(position) = face_selection_centroid(mesh, sel) {
            seen.insert(name.clone());
            labels.push(RoleLabel {
                name: name.clone(),
                position,
            });
        }
    }
    for (name, sel) in selections {
        if seen.contains(name) {
            continue;
        }
        if let Some(position) = face_selection_centroid(mesh, sel) {
            labels.push(RoleLabel {
                name: name.clone(),
                position,
            });
        }
    }
    labels
}

fn preview_polymesh<'a>(
    session: &'a Session,
    token: Option<&str>,
    collect_labels: bool,
    label_filter: Option<&[String]>,
) -> Result<(Cow<'a, PolyMesh>, &'static str, Vec<RoleLabel>)> {
    match session.session_mode() {
        "ordinary" => {
            let (content, scope) = if let Some(tok) = token {
                let pending = session.pending.get(tok).ok_or("unknown preview token")?;
                session.guard(pending.base_revision())?;
                (pending.preview(), "unpublished_candidate")
            } else {
                (session.document.content(), "published")
            };
            let labels = if collect_labels {
                collect_role_labels(
                    &content.mesh,
                    &content.outputs,
                    &content.selections,
                    label_filter,
                )
            } else {
                Vec::new()
            };
            Ok((Cow::Borrowed(&content.mesh), scope, labels))
        }
        "precise" => {
            let (precise_content, scope) = if let Some(tok) = token {
                let pending = session
                    .precise_pending
                    .get(tok)
                    .ok_or("unknown precise preview token")?;
                let doc = session.precise.as_ref().ok_or("no precise document")?;
                if pending.base_revision() != doc.revision() {
                    return Err(mesh_document::DocumentError::Stale.into());
                }
                (pending.preview(), "unpublished_candidate")
            } else {
                (
                    session
                        .precise
                        .as_ref()
                        .ok_or("no precise document")?
                        .content(),
                    "published",
                )
            };
            let precise_mesh = &precise_content.mesh;
            let mut poly = PolyMesh {
                next_id: precise_mesh.next_id,
                ..PolyMesh::default()
            };
            for (&vid, pos) in &precise_mesh.vertices {
                poly.vertices
                    .insert(vid, [pos[0] as f32, pos[1] as f32, pos[2] as f32]);
            }
            poly.edges = precise_mesh.edges.clone();
            poly.faces = precise_mesh.faces.clone();
            let labels = if collect_labels {
                collect_role_labels(
                    &poly,
                    &precise_content.outputs,
                    &precise_content.selections,
                    label_filter,
                )
            } else {
                Vec::new()
            };
            Ok((Cow::Owned(poly), scope, labels))
        }
        "asset" => {
            if token.is_some() {
                return Err(
                    "render_preview with token is only supported in ordinary or precise sessions"
                        .into(),
                );
            }
            let asset = session.asset.as_ref().ok_or("no asset document")?;
            let resolved = asset.resolve()?;
            let mut combined = PolyMesh::default();
            let mut next_vid = 1u64;
            let mut next_eid = 1u64;
            let mut next_fid = 1u64;
            for instance in &resolved.instances {
                let Some(part) = resolved.parts.get(&instance.part) else {
                    continue;
                };
                let frame = &instance.frame;
                let mut vmap = BTreeMap::new();
                for (&old_vid, &p) in &part.mesh.vertices {
                    let local = [
                        p[0] - part.pivot[0],
                        p[1] - part.pivot[1],
                        p[2] - part.pivot[2],
                    ];
                    let rot = frame.rotation;
                    let world = [
                        rot[0][0] * local[0]
                            + rot[0][1] * local[1]
                            + rot[0][2] * local[2]
                            + frame.translation[0],
                        rot[1][0] * local[0]
                            + rot[1][1] * local[1]
                            + rot[1][2] * local[2]
                            + frame.translation[1],
                        rot[2][0] * local[0]
                            + rot[2][1] * local[1]
                            + rot[2][2] * local[2]
                            + frame.translation[2],
                    ];
                    let new_vid = mesh_model::VertexId(next_vid);
                    next_vid += 1;
                    vmap.insert(old_vid, new_vid);
                    combined.vertices.insert(new_vid, world);
                }
                for edge in part.mesh.edges.values() {
                    let new_eid = mesh_model::EdgeId(next_eid);
                    next_eid += 1;
                    let mut cloned = edge.clone();
                    cloned.vertices = [vmap[&edge.vertices[0]], vmap[&edge.vertices[1]]];
                    combined.edges.insert(new_eid, cloned);
                }
                for face in part.mesh.faces.values() {
                    let new_fid = mesh_model::FaceId(next_fid);
                    next_fid += 1;
                    let mut cloned = face.clone();
                    cloned.vertices = face.vertices.iter().map(|v| vmap[v]).collect();
                    combined.faces.insert(new_fid, cloned);
                }
            }
            combined.next_id = next_vid.max(next_eid).max(next_fid);
            Ok((Cow::Owned(combined), "published", Vec::new()))
        }
        _ => unreachable!(),
    }
}

#[inline(never)]
fn exec_req(session: &mut Session, req: Request) -> Result<Value> {
    session.execute(req)
}

#[inline(never)]
fn tool_discover_operations(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let query = optional_str(args, "query")?;
    let task = optional_str(args, "task")?;
    let include_caps = optional_bool(
        args,
        "include_capabilities",
        query.is_none() && task.is_none(),
    )?;
    let mut out = Map::new();
    out.insert("session_mode".into(), json!(session.session_mode()));
    if let Some(q) = query {
        let limit = optional_u64(args, "limit")?
            .map(|v| v as usize)
            .unwrap_or(crate::operation_search::DEFAULT_LIMIT);
        out.insert(
            "search".into(),
            exec_req(
                session,
                Request::SearchOperations {
                    query: q.to_owned(),
                    limit,
                },
            )?,
        );
    }
    if let Some(t) = task {
        out.insert(
            "task".into(),
            exec_req(session, Request::DescribeTask { task: t.to_owned() })?,
        );
    }
    if include_caps {
        let detail = parse_capabilities_detail(args, CapabilitiesDetail::CoreV2)?;
        out.insert(
            "capabilities".into(),
            exec_req(session, Request::Capabilities { detail })?,
        );
    }
    Ok(ToolSuccess::Json(Value::Object(out)))
}

#[inline(never)]
fn tool_describe_tool_contract(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let kind = require_str(args, "kind")?;
    let target_name = require_str(args, "name")?;
    let detail = parse_response_detail(args, ResponseDetail::Compact)?;
    let res = match kind {
        "operation" => exec_req(
            session,
            Request::DescribeOperation {
                operation: target_name.to_owned(),
                detail,
            },
        )?,
        "command" => {
            let scope = match optional_str(args, "scope")? {
                None => None,
                Some("top_level") => Some(CommandScope::TopLevel),
                Some("transaction") => Some(CommandScope::Transaction),
                Some("asset_transaction") => Some(CommandScope::AssetTransaction),
                Some(other) => {
                    return Err(format!("invalid command scope {other:?}").into());
                }
            };
            exec_req(
                session,
                Request::DescribeCommand {
                    command_name: target_name.to_owned(),
                    scope,
                    detail,
                },
            )?
        }
        other => {
            return Err(
                format!("invalid kind {other:?}; expected \"operation\" or \"command\"").into(),
            );
        }
    };
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
fn tool_inspect_scene(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let view = optional_str(args, "view")?.unwrap_or("status");
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    let expected_document_id = optional_str(args, "expected_document_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.active_document_id());
    let detail = parse_response_detail(args, ResponseDetail::Compact)?;
    let detail_limit = optional_u64(args, "detail_limit")?
        .map(|v| v as usize)
        .unwrap_or_else(crate::agent_api::detail_limit);
    let max_corners = optional_u64(args, "max_corners")?
        .map(|v| v as usize)
        .unwrap_or_else(crate::face_inspection::corner_limit);
    let mode = session.session_mode();

    let res = match view {
        "status" => match mode {
            "asset" => exec_req(
                session,
                Request::AssetInspect {
                    detail: ResponseDetail::Compact,
                },
            )?,
            "precise" => exec_req(session, Request::PreciseInspect {})?,
            _ => {
                let mut status = exec_req(
                    session,
                    Request::Inspect {
                        detail: ResponseDetail::Compact,
                    },
                )?;
                if let Some(obj) = status.as_object_mut() {
                    obj.insert(
                        "game_assets".into(),
                        json!({
                            "materials": session.materials.len(),
                            "lods": session.lods.len(),
                            "colliders": session.colliders.len(),
                            "embedded_textures": session.embedded_textures.len(),
                            "has_high_poly": session.high_poly_source.is_some(),
                            "scene_nodes": session.scene_graph().nodes.len(),
                        }),
                    );
                }
                status
            }
        },
        "full" => match mode {
            "asset" => exec_req(
                session,
                Request::AssetInspect {
                    detail: ResponseDetail::Full,
                },
            )?,
            "precise" => exec_req(session, Request::PreciseInspect {})?,
            _ => exec_req(
                session,
                Request::Inspect {
                    detail: ResponseDetail::Full,
                },
            )?,
        },
        "region" => {
            let target_val = args
                .get("target")
                .ok_or("inspect_scene(view='region') requires 'target'")?;
            let target = serde_json::from_value(target_val.clone())?;
            exec_req(
                session,
                Request::InspectRegion {
                    expected_revision,
                    target,
                    detail_limit,
                },
            )?
        }
        "face" => {
            let target_val = args
                .get("target")
                .ok_or("inspect_scene(view='face') requires 'target'")?;
            let target = serde_json::from_value(target_val.clone())?;
            let token = optional_str(args, "token")?.map(str::to_owned);
            exec_req(
                session,
                Request::InspectFace {
                    expected_document_id,
                    expected_revision,
                    token,
                    target,
                    max_corners,
                },
            )?
        }
        "section" => {
            let target_val = args
                .get("target")
                .ok_or("inspect_scene(view='section') requires 'target'")?;
            let plane_val = args
                .get("plane")
                .ok_or("inspect_scene(view='section') requires 'plane'")?;
            let target = serde_json::from_value(target_val.clone())?;
            if mode == "precise" {
                let plane = serde_json::from_value(plane_val.clone())?;
                exec_req(
                    session,
                    Request::PreciseInspectSection {
                        expected_revision,
                        target,
                        plane,
                    },
                )?
            } else {
                let plane = serde_json::from_value(plane_val.clone())?;
                let token = optional_str(args, "token")?.map(str::to_owned);
                exec_req(
                    session,
                    Request::InspectSection {
                        expected_revision,
                        target,
                        plane,
                        token,
                    },
                )?
            }
        }
        "program" => {
            if mode == "asset" {
                let part = require_str(args, "part")?.to_owned();
                exec_req(
                    session,
                    Request::AssetInspectPartProgram {
                        expected_asset_id: expected_document_id,
                        expected_revision,
                        part,
                        detail,
                    },
                )?
            } else {
                exec_req(
                    session,
                    Request::InspectProgram {
                        expected_document_id,
                        expected_revision,
                        detail,
                    },
                )?
            }
        }
        "path" => {
            let path_name = require_str(args, "name")?.to_owned();
            let distances: Vec<f64> = match args.get("distances") {
                None | Some(Value::Null) => Vec::new(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            let parameterization = match args.get("parameterization") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value(v.clone())?),
            };
            if mode == "asset" {
                let part = require_str(args, "part")?.to_owned();
                exec_req(
                    session,
                    Request::AssetInspectPartPath {
                        expected_asset_id: expected_document_id,
                        expected_revision,
                        part,
                        name: path_name,
                        distances,
                        parameterization,
                    },
                )?
            } else {
                exec_req(
                    session,
                    Request::InspectDocumentPath {
                        expected_document_id,
                        expected_revision,
                        name: path_name,
                        distances,
                        parameterization,
                    },
                )?
            }
        }
        "history" => exec_req(session, Request::History {})?,
        "preview" => {
            let token = require_str(args, "token")?.to_owned();
            let target = match args.get("target") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value(v.clone())?),
            };
            exec_req(
                session,
                Request::InspectPreview {
                    token,
                    target,
                    detail_limit,
                },
            )?
        }
        "resolve_target" => {
            let target_val = args
                .get("target")
                .ok_or("inspect_scene(view='resolve_target') requires 'target'")?;
            let target = serde_json::from_value(target_val.clone())?;
            match mode {
                "asset" => {
                    let part = require_str(args, "part")?.to_owned();
                    exec_req(
                        session,
                        Request::AssetResolveTarget {
                            expected_revision,
                            part,
                            target,
                        },
                    )?
                }
                "precise" => exec_req(session, Request::PreciseResolve { target })?,
                _ => exec_req(
                    session,
                    Request::ResolveTarget {
                        expected_revision,
                        target,
                    },
                )?,
            }
        }
        other => return Err(format!("unknown inspect_scene view {other:?}").into()),
    };
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
fn tool_measure_geometry(
    session: &mut Session,
    args: &Map<String, Value>,
    raw_line: Option<&str>,
) -> Result<ToolSuccess> {
    let mode = require_str(args, "mode")?;
    let res = match mode {
        "spec" => {
            let lossless_args = lossless_arguments_from_line(raw_line)?;
            let src = lossless_args
                .as_ref()
                .and_then(Value::as_object)
                .unwrap_or(args);
            let specification = src
                .get("specification")
                .cloned()
                .ok_or("measure_geometry(mode='spec') requires 'specification'")?;
            let metres_val = src
                .get("metres_per_model_unit")
                .cloned()
                .unwrap_or_else(|| json!(1.0));
            let sample_order = src.get("sample_order").cloned().filter(|v| !v.is_null());
            let expected_document_id = optional_str(args, "expected_document_id")?
                .map(str::to_owned)
                .unwrap_or_else(|| session.active_document_id());
            let expected_revision = optional_u64(args, "expected_revision")?
                .unwrap_or_else(|| session.active_revision());
            let req_val = json!({
                "command": "measure_geometry",
                "expected_document_id": expected_document_id,
                "expected_revision": expected_revision,
                "specification": specification,
                "metres_per_model_unit": metres_val,
                "sample_order": sample_order,
            });
            let req: Request = serde_json::from_value(req_val)?;
            exec_req(session, req)?
        }
        "ray_cast" => {
            let origin = parse_vec3_f64(args, "origin")?;
            let direction = parse_vec3_f64(args, "direction")?;
            exec_req(session, Request::RayCast { origin, direction })?
        }
        "nearest" => {
            let point = parse_vec3_f64(args, "point")?;
            exec_req(session, Request::Nearest { point })?
        }
        "intersections" => exec_req(session, Request::Intersections {})?,
        other => return Err(format!("unknown measure_geometry mode {other:?}").into()),
    };
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
fn tool_check_quality(
    session: &mut Session,
    args: &Map<String, Value>,
    raw_line: Option<&str>,
) -> Result<ToolSuccess> {
    let mode = require_str(args, "mode")?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    let res = match mode {
        "preflight" => {
            const PREFLIGHT_USAGE: &str = "check_quality(mode='preflight') dry-runs a specific DocumentCommand/Operation before mutation and requires a non-empty 'request' object of the form {\"kind\":\"direct\",\"operation\":<Operation>} or {\"kind\":\"target\",\"target\":<Target>,\"operation\":<SelectionOperation>}. For full mesh validity, bounds, volume, Euler characteristic, and watertightness metrics use inspect_scene(view='full', detail='compact'); for triangle shape metrics use check_quality(mode='mesh_quality').";
            let req_val = match args.get("request") {
                None | Some(Value::Null) => return Err(PREFLIGHT_USAGE.into()),
                Some(Value::Object(map)) if map.is_empty() => return Err(PREFLIGHT_USAGE.into()),
                Some(v) => v,
            };
            let request = Box::new(serde_json::from_value(req_val.clone()).map_err(|err| {
                format!(
                    "invalid check_quality(mode='preflight') 'request': {err}. {PREFLIGHT_USAGE}"
                )
            })?);
            exec_req(
                session,
                Request::Preflight {
                    expected_revision,
                    request,
                },
            )?
        }
        "mesh_quality" => {
            let reference = match args.get("reference") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value(v.clone())?),
            };
            let options = match args.get("options") {
                None | Some(Value::Null) => Default::default(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            exec_req(
                session,
                Request::InspectMeshQuality {
                    expected_revision,
                    reference,
                    options,
                },
            )?
        }
        "uv_quality" => {
            let selection = optional_str(args, "selection")?.map(str::to_owned);
            let token = optional_str(args, "token")?.map(str::to_owned);
            match selection {
                Some(sel) if sel != "all" => {
                    let options_val = args
                        .get("options")
                        .ok_or("check_quality(mode='uv_quality') with a named 'selection' requires 'options'")?;
                    let options = serde_json::from_value(options_val.clone())?;
                    exec_req(
                        session,
                        Request::AssessUvQuality {
                            expected_revision,
                            token,
                            selection: sel,
                            options,
                        },
                    )?
                }
                _ => {
                    session.guard(expected_revision)?;
                    let all_faces: Vec<mesh_model::FaceId> =
                        session.document.mesh().faces.keys().copied().collect();
                    let report = mesh_model::game::inspect_smart_uv_report(
                        session.document.mesh(),
                        &all_faces,
                        1024,
                    );
                    json!({
                        "mode": "uv_quality",
                        "selection": "all",
                        "revision": session.document.revision(),
                        "uv_report": report,
                    })
                }
            }
        }
        "lod_feasibility" => {
            let targets_val = args
                .get("targets")
                .ok_or("check_quality(mode='lod_feasibility') requires 'targets'")?;
            let targets: Vec<usize> = serde_json::from_value(targets_val.clone())?;
            let max_error = optional_f32(args, "max_error")?;
            let method = match args.get("method") {
                None | Some(Value::Null) => Default::default(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            exec_req(
                session,
                Request::InspectLodFeasibility {
                    targets,
                    max_error,
                    method,
                },
            )?
        }
        "attribute_preservation" => {
            let ref_val = args
                .get("reference")
                .ok_or("check_quality(mode='attribute_preservation') requires 'reference'")?;
            let reference = serde_json::from_value(ref_val.clone())?;
            let candidate = match args.get("candidate") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value(v.clone())?),
            };
            let options = match args.get("options") {
                None | Some(Value::Null) => Default::default(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            let token = optional_str(args, "token")?.map(str::to_owned);
            exec_req(
                session,
                Request::InspectAttributePreservation {
                    expected_revision,
                    reference,
                    candidate,
                    options,
                    token,
                },
            )?
        }
        "verify_export" => {
            let lossless_args = lossless_arguments_from_line(raw_line)?;
            let src = lossless_args
                .as_ref()
                .and_then(Value::as_object)
                .unwrap_or(args);
            let req_val = src
                .get("request")
                .cloned()
                .ok_or("check_quality(mode='verify_export') requires 'request'")?;
            let request = serde_json::from_value(req_val)?;
            exec_req(session, Request::VerifyExport { request })?
        }
        "character_audit" => {
            if session.session_mode() != "ordinary" {
                return Err(format!(
                    "check_quality(mode='character_audit') requires ordinary session mode (currently {})",
                    session.session_mode()
                )
                .into());
            }
            session.guard(expected_revision)?;
            let opt_obj = match args.get("options") {
                None | Some(Value::Null) => None,
                Some(Value::Object(map)) => Some(map),
                Some(_) => return Err("field \"options\" must be an object".into()),
            };
            let ground_tolerance = match optional_f32(args, "ground_tolerance")? {
                Some(v) => Some(v),
                None => match opt_obj {
                    Some(map) => optional_f32(map, "ground_tolerance")?,
                    None => None,
                },
            };
            let clip_sample_steps = match optional_u64(args, "clip_sample_steps")? {
                Some(v) => Some(v),
                None => match opt_obj {
                    Some(map) => optional_u64(map, "clip_sample_steps")?,
                    None => None,
                },
            };
            let max_allowed_stretch = match optional_f32(args, "max_allowed_stretch")? {
                Some(v) => Some(v),
                None => match opt_obj {
                    Some(map) => optional_f32(map, "max_allowed_stretch")?,
                    None => None,
                },
            };

            let mut opts = mesh_model::character_skin::CharacterAuditOptions::default();
            if let Some(gt) = ground_tolerance {
                if !gt.is_finite() || gt < 0.0 {
                    return Err(
                        "field \"ground_tolerance\" must be a finite nonnegative number".into(),
                    );
                }
                opts.ground_tolerance = gt;
            }
            if let Some(steps) = clip_sample_steps {
                let steps_usize = usize::try_from(steps)
                    .map_err(|_| "field \"clip_sample_steps\" exceeds usize range")?;
                if steps_usize == 0 {
                    return Err("field \"clip_sample_steps\" must be at least 1".into());
                }
                opts.clip_sample_steps = steps_usize;
            }
            if let Some(stretch) = max_allowed_stretch {
                if !stretch.is_finite() || stretch < 1.0 {
                    return Err(
                        "field \"max_allowed_stretch\" must be a finite number >= 1.0".into(),
                    );
                }
                opts.max_allowed_stretch = stretch;
            }

            let report = mesh_model::character_skin::audit_character(
                session.document.mesh(),
                session.character_skin.as_ref(),
                None,
                &opts,
            )?;
            let audit_json = serde_json::to_value(&report)?;
            let is_grounded = audit_json
                .get("is_grounded")
                .or_else(|| {
                    audit_json
                        .get("grounding")
                        .and_then(|g| g.get("is_grounded"))
                })
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let watertight = audit_json
                .get("watertight")
                .or_else(|| audit_json.get("is_watertight"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let animation_ready = audit_json
                .get("animation_ready")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let warnings = audit_json
                .get("warnings")
                .cloned()
                .unwrap_or_else(|| json!([]));
            json!({
                "status": "ok",
                "mode": "character_audit",
                "revision": session.document.revision(),
                "is_grounded": is_grounded,
                "watertight": watertight,
                "animation_ready": animation_ready,
                "warnings": warnings,
                "audit": audit_json,
            })
        }
        other => return Err(format!("unknown check_quality mode {other:?}").into()),
    };
    Ok(ToolSuccess::Json(res))
}

fn primitive_face_normal_f64(mesh: &PolyMesh, face_id: mesh_model::FaceId) -> Option<[f64; 3]> {
    let face = mesh.faces.get(&face_id)?;
    let outer_end = face
        .hole_starts
        .first()
        .map_or(face.vertices.len(), |&n| n as usize);
    let outer = &face.vertices[..outer_end];
    if outer.len() < 3 {
        return None;
    }
    let mut n = [0.0f64; 3];
    for i in 0..outer.len() {
        let a = mesh.vertices.get(&outer[i])?;
        let b = mesh.vertices.get(&outer[(i + 1) % outer.len()])?;
        let (ax, ay, az) = (f64::from(a[0]), f64::from(a[1]), f64::from(a[2]));
        let (bx, by, bz) = (f64::from(b[0]), f64::from(b[1]), f64::from(b[2]));
        n[0] += (ay - by) * (az + bz);
        n[1] += (az - bz) * (ax + bx);
        n[2] += (ax - bx) * (ay + by);
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if !len.is_finite() || len <= 1e-12 {
        return None;
    }
    Some([n[0] / len, n[1] / len, n[2] / len])
}

fn cardinal_selection_commands(
    session: &Session,
    primitive: &Primitive,
) -> (Vec<DocumentCommand>, Vec<&'static str>) {
    let mut commands = Vec::new();
    let mut roles = Vec::new();
    match primitive {
        Primitive::Box { .. } => {
            for (role, normal) in [
                ("top", [0.0, 0.0, 1.0]),
                ("bottom", [0.0, 0.0, -1.0]),
                ("front", [0.0, 1.0, 0.0]),
                ("back", [0.0, -1.0, 0.0]),
                ("right", [1.0, 0.0, 0.0]),
                ("left", [-1.0, 0.0, 0.0]),
            ] {
                commands.push(DocumentCommand::SelectNormal {
                    name: role.to_owned(),
                    normal,
                    min_dot: 0.9,
                });
                roles.push(role);
            }
        }
        Primitive::Cylinder { .. } | Primitive::Cone { .. } => {
            if session.session_mode() == "ordinary"
                && session.document.mesh().faces.is_empty()
                && session.document.mesh().vertices.is_empty()
                && let Ok((_plan, preview_mesh)) = mesh_model::plan_and_evaluate(
                    session.document.mesh(),
                    &Operation::Primitive(primitive.clone()),
                )
            {
                let mut top_faces = Vec::new();
                let mut bottom_faces = Vec::new();
                let mut side_faces = Vec::new();
                for &fid in preview_mesh.faces.keys() {
                    if let Some(n) = primitive_face_normal_f64(&preview_mesh, fid) {
                        if n[2] > 0.9 {
                            top_faces.push(fid);
                        } else if n[2] < -0.9 {
                            bottom_faces.push(fid);
                        } else if n[2].abs() < 0.7 {
                            side_faces.push(fid);
                        }
                    }
                }
                for (role, faces) in [
                    ("top", top_faces),
                    ("bottom", bottom_faces),
                    ("side", side_faces),
                ] {
                    if !faces.is_empty() {
                        commands.push(DocumentCommand::SetSelection {
                            name: role.to_owned(),
                            selection: mesh_document::Selection::faces(faces),
                        });
                        roles.push(role);
                    }
                }
            }
        }
        _ => {}
    }
    (commands, roles)
}

#[inline(never)]
fn tool_build_primitive(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let primitive = build_primitive_from_args(args)?;
    let output_prefix = optional_str(args, "output_prefix")?.map(str::to_owned);
    let prepare_only = optional_bool(args, "prepare_only", false)?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("primitive"));
    let detail = parse_response_detail(args, ResponseDetail::Compact)?;
    let (cardinal_cmds, cardinal_roles) = cardinal_selection_commands(session, &primitive);
    let mut commands = Vec::with_capacity(1 + cardinal_cmds.len());
    commands.push(DocumentCommand::Operation {
        operation: Operation::Primitive(primitive),
        output_prefix,
    });
    commands.extend(cardinal_cmds);
    let req = if prepare_only {
        Request::Prepare {
            detail,
            request_id,
            expected_revision,
            commands,
        }
    } else {
        Request::Apply {
            detail,
            request_id,
            expected_revision,
            commands,
        }
    };
    let mut res = exec_req(session, req)?;
    if !cardinal_roles.is_empty()
        && let Some(obj) = res.as_object_mut()
    {
        obj.insert("cardinal_roles".into(), json!(cardinal_roles));
    }
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
fn tool_apply_or_prepare(
    session: &mut Session,
    args: &Map<String, Value>,
    is_prepare: bool,
) -> Result<ToolSuccess> {
    let name = if is_prepare {
        "prepare_edit"
    } else {
        "apply_operations"
    };
    let commands_val = args
        .get("commands")
        .ok_or_else(|| format!("{name} requires a 'commands' array"))?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id(if is_prepare { "prep" } else { "apply" }));
    let detail = parse_response_detail(args, ResponseDetail::Compact)?;
    let mode = session.session_mode();

    let res = match mode {
        "asset" => {
            let commands: Vec<mesh_document::local_parts::Command> =
                serde_json::from_value(commands_val.clone())?;
            if is_prepare {
                exec_req(
                    session,
                    Request::AssetPrepare {
                        expected_revision,
                        commands,
                    },
                )?
            } else {
                exec_req(
                    session,
                    Request::AssetApply {
                        request_id,
                        expected_revision,
                        commands,
                    },
                )?
            }
        }
        "precise" => {
            let mut commands: Vec<DocumentCommand> = serde_json::from_value(commands_val.clone())?;
            let goals = parse_goals(args)?;
            if !goals.is_empty() {
                commands.push(DocumentCommand::CheckGoals { goals });
            }
            if is_prepare {
                exec_req(
                    session,
                    Request::PrecisePrepare {
                        request_id,
                        expected_revision,
                        commands,
                    },
                )?
            } else {
                exec_req(
                    session,
                    Request::PreciseApply {
                        request_id,
                        expected_revision,
                        commands,
                    },
                )?
            }
        }
        _ => {
            let mut commands: Vec<DocumentCommand> = serde_json::from_value(commands_val.clone())?;
            let goals = parse_goals(args)?;
            if !goals.is_empty() {
                commands.push(DocumentCommand::CheckGoals { goals });
            }
            if is_prepare {
                exec_req(
                    session,
                    Request::Prepare {
                        detail,
                        request_id,
                        expected_revision,
                        commands,
                    },
                )?
            } else {
                exec_req(
                    session,
                    Request::Apply {
                        detail,
                        request_id,
                        expected_revision,
                        commands,
                    },
                )?
            }
        }
    };
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
fn tool_commit_edit(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let token = require_str(args, "token")?.to_owned();
    let detail = parse_response_detail(args, ResponseDetail::Compact)?;
    let res = match session.session_mode() {
        "asset" => {
            let request_id = optional_str(args, "request_id")?
                .map(str::to_owned)
                .unwrap_or_else(|| session.next_mcp_request_id("asset-commit"));
            exec_req(session, Request::AssetCommit { token, request_id })?
        }
        "precise" => exec_req(session, Request::PreciseCommit { token })?,
        _ => exec_req(session, Request::Commit { detail, token })?,
    };
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
fn tool_discard_edit(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let token = require_str(args, "token")?.to_owned();
    let res = match session.session_mode() {
        "asset" => exec_req(session, Request::AssetDiscard { token })?,
        "precise" => exec_req(session, Request::PreciseDiscard { token })?,
        _ => exec_req(session, Request::Discard { token })?,
    };
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
fn tool_undo_redo(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let action = require_str(args, "action")?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    let detail = parse_response_detail(args, ResponseDetail::Compact)?;
    let mode = session.session_mode();
    let res = match (mode, action) {
        ("asset", "undo") => exec_req(session, Request::AssetUndo { expected_revision })?,
        ("asset", "redo") => exec_req(session, Request::AssetRedo { expected_revision })?,
        ("precise", "undo") => exec_req(session, Request::PreciseUndo { expected_revision })?,
        ("precise", "redo") => exec_req(session, Request::PreciseRedo { expected_revision })?,
        ("ordinary", "undo") => {
            let full = exec_req(session, Request::Undo { expected_revision })?;
            if detail == ResponseDetail::Compact {
                crate::compact_response::status(&session.document)
            } else {
                full
            }
        }
        ("ordinary", "redo") => {
            let full = exec_req(session, Request::Redo { expected_revision })?;
            if detail == ResponseDetail::Compact {
                crate::compact_response::status(&session.document)
            } else {
                full
            }
        }
        (_, "reset") => {
            session.document = Document::new(PolyMesh::default())?;
            session.asset = None;
            session.asset_pending = None;
            session.asset_committed.clear();
            session.precise = None;
            session.precise_pending.clear();
            session.pending.clear();
            clear_session_compositions(session);
            let mut status = crate::compact_response::status(&session.document);
            if let Some(obj) = status.as_object_mut() {
                obj.insert("reset".to_owned(), json!(true));
            }
            status
        }
        _ => {
            return Err(format!(
                "invalid undo_redo action {action:?}; expected \"undo\", \"redo\", or \"reset\""
            )
            .into());
        }
    };
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
fn tool_define_or_edit_program(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let action = require_str(args, "action")?;
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    let detail = parse_response_detail(args, ResponseDetail::Compact)?;
    if action == "inspect" {
        let expected_document_id = optional_str(args, "expected_document_id")?
            .map(str::to_owned)
            .unwrap_or_else(|| session.active_document_id());
        let res = exec_req(
            session,
            Request::InspectProgram {
                expected_document_id,
                expected_revision,
                detail,
            },
        )?;
        return Ok(ToolSuccess::Json(res));
    }
    let cmd = match action {
        "define" => {
            let prog_val = args
                .get("program")
                .ok_or("define_or_edit_program(action='define') requires 'program'")?;
            DocumentCommand::DefineProgram {
                program: serde_json::from_value(prog_val.clone())?,
            }
        }
        "replace" => {
            let prog_val = args
                .get("program")
                .ok_or("define_or_edit_program(action='replace') requires 'program'")?;
            DocumentCommand::ReplaceProgram {
                program: serde_json::from_value(prog_val.clone())?,
            }
        }
        "set_parameters" => {
            let values_val = args
                .get("values")
                .ok_or("define_or_edit_program(action='set_parameters') requires 'values'")?;
            DocumentCommand::SetParameters {
                values: serde_json::from_value(values_val.clone())?,
            }
        }
        "bake" => DocumentCommand::BakeProgram {},
        other => {
            return Err(format!(
                "unknown define_or_edit_program action {other:?}; expected define, replace, set_parameters, bake, or inspect"
            )
            .into());
        }
    };
    let mut commands = vec![cmd];
    let goals = parse_goals(args)?;
    if !goals.is_empty() {
        commands.push(DocumentCommand::CheckGoals { goals });
    }
    let prepare_only = optional_bool(args, "prepare_only", false)?;
    let request_id = optional_str(args, "request_id")?
        .map(str::to_owned)
        .unwrap_or_else(|| session.next_mcp_request_id("program"));
    let req = if prepare_only {
        Request::Prepare {
            detail,
            request_id,
            expected_revision,
            commands,
        }
    } else {
        Request::Apply {
            detail,
            request_id,
            expected_revision,
            commands,
        }
    };
    Ok(ToolSuccess::Json(exec_req(session, req)?))
}

#[inline(never)]
fn tool_manage_asset_or_precise(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let namespace = require_str(args, "namespace")?;
    if !matches!(namespace, "asset" | "precise") {
        return Err(
            format!("invalid namespace {namespace:?}; expected \"asset\" or \"precise\"").into(),
        );
    }
    let action = require_str(args, "action")?;
    let mut map = match args.get("params") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(m)) => m.clone(),
        Some(_) => return Err("manage_asset_or_precise 'params' must be an object".into()),
    };

    // Explicit f64 -> f32 precision bridge: exit precise mode into a fresh validated ordinary Document.
    if namespace == "precise" && action == "quantize_to_standard" {
        let precise_doc = session
            .precise
            .as_ref()
            .ok_or("no precise document; use precise begin or load first")?;
        if let Some(expected_revision) = optional_u64(&map, "expected_revision")?
            && expected_revision != precise_doc.revision()
        {
            return Err(mesh_document::DocumentError::Stale.into());
        }
        let max_world_error = match map.get("max_world_error") {
            None | Some(Value::Null) => 1e-4,
            Some(v) => v
                .as_f64()
                .ok_or("field \"max_world_error\" must be a finite number")?,
        };
        let (poly, report) = precise_doc.content().mesh.to_poly_mesh(max_world_error)?;
        let new_doc = Document::new(poly)?;
        session.fit_job = None;
        session.precise = None;
        session.precise_pending.clear();
        session.pending.clear();
        session.document = new_doc;
        return Ok(ToolSuccess::Json(json!({
            "session_mode": "ordinary",
            "document_id": session.document.id(),
            "revision": session.document.revision(),
            "report": report,
            "max_world_error": report.max_world_error,
            "vertices": report.vertices,
            "faces": report.faces,
        })));
    }

    // Optional auto_bake on precise begin when an ordinary parametric Program is active.
    let mut auto_baked = false;
    if namespace == "precise" && action == "begin" {
        let auto_bake = match map.remove("auto_bake") {
            None | Some(Value::Null) => false,
            Some(v) => v.as_bool().ok_or("field \"auto_bake\" must be a boolean")?,
        };
        if auto_bake
            && session.session_mode() == "ordinary"
            && session.document.content().program.is_some()
        {
            if let Some(expected_rev) = optional_u64(&map, "expected_revision")? {
                session.guard(expected_rev)?;
            }
            let bake_req_id = session.next_mcp_request_id("auto-bake");
            let cur_rev = session.document.revision();
            exec_req(
                session,
                Request::Apply {
                    detail: ResponseDetail::Compact,
                    request_id: bake_req_id,
                    expected_revision: cur_rev,
                    commands: vec![DocumentCommand::BakeProgram {}],
                },
            )?;
            map.insert(
                "expected_revision".into(),
                json!(session.document.revision()),
            );
            auto_baked = true;
        }
    }

    let command_name = format!("{namespace}_{action}");
    map.insert("command".into(), json!(command_name));
    let needs_expected_revision = matches!(
        (namespace, action),
        (
            "asset",
            "begin"
                | "inspect_subassemblies"
                | "apply"
                | "preview"
                | "prepare"
                | "inspect_part_program"
                | "inspect_part_path"
                | "resolve_target"
                | "inspect_path_pattern"
                | "inspect_closed_path_pattern"
                | "inspect_surface_pattern"
                | "inspect_surface_sockets"
                | "inspect_clearance"
                | "load"
                | "undo"
                | "redo"
        ) | (
            "precise",
            "begin"
                | "inspect_section"
                | "inspect_features"
                | "inspect_fairing"
                | "export_glb"
                | "inspect_surface_fit"
                | "inspect_surface_fit_conflicts"
                | "start_surface_fit"
                | "inspect_influence"
                | "apply"
                | "prepare"
                | "undo"
                | "redo"
                | "load"
        )
    );
    if needs_expected_revision && !map.contains_key("expected_revision") {
        map.insert("expected_revision".into(), json!(session.active_revision()));
    }
    let needs_request_id = matches!(
        (namespace, action),
        ("asset", "apply" | "commit") | ("precise", "apply" | "prepare")
    );
    if needs_request_id && !map.contains_key("request_id") {
        map.insert(
            "request_id".into(),
            json!(session.next_mcp_request_id(namespace)),
        );
    }
    let req: Request = serde_json::from_value(Value::Object(map))?;
    let mut res = exec_req(session, req)?;
    if auto_baked && let Some(obj) = res.as_object_mut() {
        obj.insert("auto_baked".into(), json!(true));
    }
    Ok(ToolSuccess::Json(res))
}

static NEXT_EXPORT_TMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn parse_threemf_unit(raw: Option<&str>) -> Result<mesh_model::threemf::ThreeMfUnit> {
    match raw {
        None | Some("millimeter") => Ok(mesh_model::threemf::ThreeMfUnit::Millimeter),
        Some("centimeter") => Ok(mesh_model::threemf::ThreeMfUnit::Centimeter),
        Some("meter") => Ok(mesh_model::threemf::ThreeMfUnit::Meter),
        Some("inch") => Ok(mesh_model::threemf::ThreeMfUnit::Inch),
        Some(other) => Err(format!(
            "invalid 3MF unit {other:?}; expected \"millimeter\", \"centimeter\", \"meter\", or \"inch\""
        )
        .into()),
    }
}

fn mesh_bounds_f32(mesh: &PolyMesh) -> Option<([f32; 3], [f32; 3])> {
    let mut iter = mesh.vertices.values();
    let first = *iter.next()?;
    let mut min = first;
    let mut max = first;
    for pos in iter {
        for k in 0..3 {
            min[k] = min[k].min(pos[k]);
            max[k] = max[k].max(pos[k]);
        }
    }
    Some((min, max))
}

pub(crate) fn write_bytes_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| std::path::Path::new("."));
    let seq = NEXT_EXPORT_TMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp_path = parent.join(format!(".mold-export-{}-{seq}.tmp", std::process::id()));
    if let Err(err) = std::fs::write(&tmp_path, bytes) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

fn glb_chunk_summary(bytes: &[u8]) -> (Vec<String>, usize) {
    if bytes.len() < 20 {
        return (Vec::new(), 0);
    }
    let json_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let Some(json_slice) = 20usize
        .checked_add(json_len)
        .and_then(|end| bytes.get(20..end))
    else {
        return (Vec::new(), 0);
    };
    let Ok(doc) = serde_json::from_slice::<Value>(json_slice) else {
        return (Vec::new(), 0);
    };
    let nodes = doc
        .get("nodes")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|n| n.get("name").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let material_count = doc
        .get("materials")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    (nodes, material_count)
}

fn lookup_session_lod(session: &Session, level: u32) -> Result<&crate::SessionLod> {
    if session.session_mode() != "ordinary" {
        return Err(
            "render_preview with lod_level >= 1 is only supported in ordinary session mode".into(),
        );
    }
    session
        .lods
        .iter()
        .find(|lod| lod.level == level as usize)
        .ok_or_else(|| {
            if session.lods.is_empty() {
                format!("LOD level {level} has not been generated yet; call generate_lods first")
                    .into()
            } else {
                let available: Vec<usize> = session.lods.iter().map(|l| l.level).collect();
                format!(
                    "LOD level {level} has not been generated (available levels: {available:?}); call generate_lods first"
                )
                .into()
            }
        })
}

struct MergedComposition {
    mesh: PolyMesh,
    pbr_materials: BTreeMap<u32, mesh_model::game::export::Material>,
    embedded_textures: BTreeMap<String, Vec<u8>>,
}

fn view_materials_from_pbr(
    pbr: &BTreeMap<u32, mesh_model::game::export::Material>,
) -> BTreeMap<u32, ViewMaterial> {
    pbr.iter()
        .map(|(&slot, mat)| {
            (
                slot,
                ViewMaterial {
                    base_color: Some(vec![
                        f64::from(mat.base_color[0]),
                        f64::from(mat.base_color[1]),
                        f64::from(mat.base_color[2]),
                    ]),
                    metallic: Some(f64::from(mat.metallic)),
                    roughness: Some(f64::from(mat.roughness)),
                    base_color_texture: None,
                },
            )
        })
        .collect()
}

fn remap_texture_ref(
    tex: &mut Option<mesh_model::game::export::TextureReference>,
    uri_map: &BTreeMap<String, String>,
) {
    if let Some(t) = tex
        && let Some(mapped) = uri_map.get(&t.uri)
    {
        t.uri = mapped.clone();
    }
}

fn register_prototype_materials(
    proto_idx: usize,
    mesh: &PolyMesh,
    proto_materials: &BTreeMap<u32, mesh_model::game::export::Material>,
    proto_textures: &BTreeMap<String, Vec<u8>>,
    next_slot: &mut u32,
    merged_pbr: &mut BTreeMap<u32, mesh_model::game::export::Material>,
    merged_textures: &mut BTreeMap<String, Vec<u8>>,
) -> Result<BTreeMap<u32, u32>> {
    let mut uri_map: BTreeMap<String, String> = BTreeMap::new();
    for (uri, png_bytes) in proto_textures {
        let final_uri = match merged_textures.get(uri) {
            None => {
                merged_textures.insert(uri.clone(), png_bytes.clone());
                uri.clone()
            }
            Some(existing) if existing == png_bytes => uri.clone(),
            Some(_) => {
                let mut candidate = format!("proto{proto_idx}_{uri}");
                let mut suffix = 2u32;
                while merged_textures
                    .get(&candidate)
                    .is_some_and(|existing| existing != png_bytes)
                {
                    candidate = format!("proto{proto_idx}_{suffix}_{uri}");
                    suffix = suffix.saturating_add(1);
                }
                merged_textures
                    .entry(candidate.clone())
                    .or_insert_with(|| png_bytes.clone());
                candidate
            }
        };
        uri_map.insert(uri.clone(), final_uri);
    }

    let used_slots: BTreeSet<u32> = mesh.faces.values().map(|f| f.material).collect();
    let mut slot_map = BTreeMap::new();
    for old_slot in used_slots {
        let new_slot = *next_slot;
        *next_slot = next_slot
            .checked_add(1)
            .ok_or("render_preview material slot counter overflow")?;
        if let Some(mat) = proto_materials.get(&old_slot) {
            let mut cloned = mat.clone();
            remap_texture_ref(&mut cloned.base_color_texture, &uri_map);
            remap_texture_ref(&mut cloned.metallic_roughness_texture, &uri_map);
            remap_texture_ref(&mut cloned.normal_texture, &uri_map);
            remap_texture_ref(&mut cloned.occlusion_texture, &uri_map);
            merged_pbr.insert(new_slot, cloned);
        }
        slot_map.insert(old_slot, new_slot);
    }
    Ok(slot_map)
}

fn append_transformed_mesh(
    combined: &mut PolyMesh,
    next_vid: &mut u64,
    next_eid: &mut u64,
    next_fid: &mut u64,
    source: &PolyMesh,
    slot_map: &BTreeMap<u32, u32>,
    transform: impl Fn([f32; 3]) -> [f32; 3],
) {
    let mut vmap = BTreeMap::new();
    for (&old_vid, &pos) in &source.vertices {
        let new_vid = mesh_model::VertexId(*next_vid);
        *next_vid += 1;
        vmap.insert(old_vid, new_vid);
        combined.vertices.insert(new_vid, transform(pos));
    }
    for edge in source.edges.values() {
        let new_eid = mesh_model::EdgeId(*next_eid);
        *next_eid += 1;
        let mut cloned = edge.clone();
        cloned.vertices = [vmap[&edge.vertices[0]], vmap[&edge.vertices[1]]];
        combined.edges.insert(new_eid, cloned);
    }
    for (&old_fid, face) in &source.faces {
        let new_fid = mesh_model::FaceId(*next_fid);
        *next_fid += 1;
        let mut cloned = face.clone();
        cloned.vertices = face.vertices.iter().map(|v| vmap[v]).collect();
        if let Some(&mapped_slot) = slot_map.get(&face.material) {
            cloned.material = mapped_slot;
        }
        combined.faces.insert(new_fid, cloned);
        if let Some(colors) = source.game_attributes.colors.get(&old_fid) {
            combined
                .game_attributes
                .colors
                .insert(new_fid, colors.clone());
        }
        if let Some(uv1) = source.game_attributes.uv1.get(&old_fid) {
            combined.game_attributes.uv1.insert(new_fid, uv1.clone());
        }
    }
}

fn merge_scene_for_render(scene: &CachedScene) -> Result<MergedComposition> {
    if scene.instances.is_empty() {
        return Err("render_preview(source='scene') has no placed instances to render".into());
    }
    let referenced: BTreeSet<&str> = scene.instances.iter().map(|i| i.asset.as_str()).collect();
    let mut merged_pbr = BTreeMap::new();
    let mut merged_textures = BTreeMap::new();
    let mut next_slot = 0u32;
    let mut proto_slot_maps: BTreeMap<&str, BTreeMap<u32, u32>> = BTreeMap::new();

    for (proto_idx, (proto_name, proto)) in scene.prototypes.iter().enumerate() {
        if !referenced.contains(proto_name.as_str()) {
            continue;
        }
        let slot_map = register_prototype_materials(
            proto_idx,
            &proto.mesh,
            &proto.materials,
            &proto.embedded_textures,
            &mut next_slot,
            &mut merged_pbr,
            &mut merged_textures,
        )?;
        proto_slot_maps.insert(proto_name.as_str(), slot_map);
    }

    let mut combined = PolyMesh::default();
    let mut next_vid = 1u64;
    let mut next_eid = 1u64;
    let mut next_fid = 1u64;
    for inst in &scene.instances {
        let Some(proto) = scene.prototypes.get(&inst.asset) else {
            continue;
        };
        let slot_map = &proto_slot_maps[inst.asset.as_str()];
        let m = mesh_model::scene::quat_to_matrix_col_major(
            inst.translation,
            inst.rotation_quat,
            inst.scale,
        );
        append_transformed_mesh(
            &mut combined,
            &mut next_vid,
            &mut next_eid,
            &mut next_fid,
            &proto.mesh,
            slot_map,
            |p| {
                [
                    m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
                    m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
                    m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
                ]
            },
        );
    }
    combined.next_id = next_vid.max(next_eid).max(next_fid);
    if combined.vertices.is_empty() || combined.faces.is_empty() {
        return Err("render_preview(source='scene') has no geometry to render".into());
    }
    Ok(MergedComposition {
        mesh: combined,
        pbr_materials: merged_pbr,
        embedded_textures: merged_textures,
    })
}

fn merge_assembly_for_render(assembly: &CachedAssembly) -> Result<MergedComposition> {
    if assembly.output.instances.is_empty() {
        return Err("render_preview(source='assembly') has no placed instances to render".into());
    }
    let referenced: BTreeSet<&str> = assembly
        .output
        .instances
        .iter()
        .map(|i| i.part.as_str())
        .collect();
    let empty_mats = BTreeMap::new();
    let empty_tex = BTreeMap::new();
    let mut merged_pbr = BTreeMap::new();
    let mut merged_textures = BTreeMap::new();
    let mut next_slot = 0u32;
    let mut part_slot_maps: BTreeMap<&str, BTreeMap<u32, u32>> = BTreeMap::new();

    for (part_idx, (part_name, part)) in assembly.output.parts.iter().enumerate() {
        if !referenced.contains(part_name.as_str()) {
            continue;
        }
        let mats = assembly
            .part_materials
            .get(part_name)
            .unwrap_or(&empty_mats);
        let texs = assembly.part_textures.get(part_name).unwrap_or(&empty_tex);
        let slot_map = register_prototype_materials(
            part_idx,
            &part.mesh,
            mats,
            texs,
            &mut next_slot,
            &mut merged_pbr,
            &mut merged_textures,
        )?;
        part_slot_maps.insert(part_name.as_str(), slot_map);
    }

    let mut combined = PolyMesh::default();
    let mut next_vid = 1u64;
    let mut next_eid = 1u64;
    let mut next_fid = 1u64;
    for inst in &assembly.output.instances {
        let Some(part) = assembly.output.parts.get(&inst.part) else {
            continue;
        };
        let slot_map = &part_slot_maps[inst.part.as_str()];
        let pivot = part.pivot;
        let frame = &inst.frame;
        append_transformed_mesh(
            &mut combined,
            &mut next_vid,
            &mut next_eid,
            &mut next_fid,
            &part.mesh,
            slot_map,
            |p| frame.transform_point([p[0] - pivot[0], p[1] - pivot[1], p[2] - pivot[2]]),
        );
    }
    combined.next_id = next_vid.max(next_eid).max(next_fid);
    if combined.vertices.is_empty() || combined.faces.is_empty() {
        return Err("render_preview(source='assembly') has no geometry to render".into());
    }
    Ok(MergedComposition {
        mesh: combined,
        pbr_materials: merged_pbr,
        embedded_textures: merged_textures,
    })
}

#[inline(never)]
fn tool_render_preview(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let source = optional_str(args, "source")?.unwrap_or("active");
    if !matches!(source, "active" | "scene" | "assembly") {
        return Err(format!(
            "invalid render_preview source {source:?}; expected \"active\", \"scene\", or \"assembly\""
        )
        .into());
    }
    let format = optional_str(args, "format")?.unwrap_or("png");
    let token = optional_str(args, "token")?.map(str::to_owned);
    let lod_level = optional_u32(args, "lod_level")?;
    if let Some(lvl) = lod_level
        && lvl > 8
    {
        return Err("field \"lod_level\" must be in 0..=8".into());
    }

    let override_materials = parse_materials(args)?;
    let composition = match source {
        "active" => None,
        "scene" => {
            if token.is_some() || lod_level.is_some_and(|l| l >= 1) {
                return Err(
                    "render_preview(source='scene') cannot be combined with token or lod_level >= 1"
                        .into(),
                );
            }
            let cached = load_session_scene(session).ok_or(
                "render_preview(source='scene') requires an active scene; call build_scene first",
            )?;
            Some(merge_scene_for_render(cached)?)
        }
        "assembly" => {
            if token.is_some() || lod_level.is_some_and(|l| l >= 1) {
                return Err(
                    "render_preview(source='assembly') cannot be combined with token or lod_level >= 1"
                        .into(),
                );
            }
            let cached: Cow<'_, CachedAssembly> = if let Some(cached) =
                load_session_assembly(session)
            {
                Cow::Borrowed(cached)
            } else if !session.scene_graph().nodes.is_empty() {
                let sg = session.scene_graph();
                let world = sg.resolve_world_transforms()?;
                let mut parts = BTreeMap::new();
                let mut instances = Vec::with_capacity(sg.nodes.len());
                let mut part_materials = BTreeMap::new();
                let mut part_textures = BTreeMap::new();
                for (name, node) in &sg.nodes {
                    parts.insert(
                        name.clone(),
                        mesh_model::assembly::ResolvedPart {
                            mesh: node.mesh.clone(),
                            pivot: [0.0, 0.0, 0.0],
                            sockets: BTreeMap::new(),
                        },
                    );
                    if !node.game_assets.materials.is_empty() {
                        part_materials.insert(name.clone(), node.game_assets.materials.clone());
                    }
                    if !node.game_assets.embedded_textures.is_empty() {
                        part_textures
                            .insert(name.clone(), node.game_assets.embedded_textures.clone());
                    }
                    instances.push(mesh_model::assembly::ResolvedInstance {
                        name: name.clone(),
                        part: name.clone(),
                        frame: world.get(name).cloned().unwrap_or_default(),
                    });
                }
                Cow::Owned(CachedAssembly {
                    output: mesh_model::assembly::Output { parts, instances },
                    part_materials,
                    part_textures,
                })
            } else if let Some(asset) = &session.asset {
                Cow::Owned(CachedAssembly {
                    output: asset.resolve()?,
                    part_materials: BTreeMap::new(),
                    part_textures: BTreeMap::new(),
                })
            } else {
                return Err(
                    "render_preview(source='assembly') requires an active assembly; call assemble_parts first"
                        .into(),
                );
            };
            Some(merge_assembly_for_render(cached.as_ref())?)
        }
        _ => unreachable!(),
    };

    let active_assets = if session.session_mode() == "ordinary"
        && let Some(tok) = token.as_deref()
        && let Some(pending) = session.pending.get(tok)
    {
        &pending.preview().game_assets
    } else {
        session.document.game_assets()
    };

    let mut materials = if let Some(comp) = &composition {
        view_materials_from_pbr(&comp.pbr_materials)
    } else if !active_assets.materials.is_empty() {
        view_materials_from_pbr(&active_assets.materials)
    } else {
        BTreeMap::new()
    };
    materials.extend(override_materials);

    match format {
        "html" => {
            let path = PathBuf::from(require_str(args, "path")?);
            let res = if let Some(comp) = &composition {
                crate::inspect::write_mesh_view(
                    &comp.mesh,
                    session.document.id(),
                    session.document.revision(),
                    mesh_document::Executor::backend_name(&session.backend),
                    &path,
                    None,
                    crate::inspect::ViewOptions {
                        materials: &materials,
                        compact_normals: false,
                    },
                )?;
                json!({
                    "viewer": path,
                    "source": source,
                    "revision": session.document.revision(),
                    "vertex_count": comp.mesh.vertices.len(),
                    "face_count": comp.mesh.faces.len(),
                })
            } else if let Some(lvl) = lod_level
                && lvl >= 1
            {
                if token.is_some() {
                    return Err(
                        "render_preview with lod_level >= 1 cannot be combined with token".into(),
                    );
                }
                let lod = lookup_session_lod(session, lvl)?;
                crate::inspect::write_mesh_view(
                    &lod.mesh,
                    session.document.id(),
                    session.document.revision(),
                    mesh_document::Executor::backend_name(&session.backend),
                    &path,
                    None,
                    crate::inspect::ViewOptions {
                        materials: &materials,
                        compact_normals: false,
                    },
                )?;
                json!({
                    "viewer": path,
                    "revision": session.document.revision(),
                    "lod_level": lvl,
                    "triangle_count": lod.actual_triangles,
                })
            } else if let Some(tok) = token {
                let overlays: Vec<crate::agent_api::Overlay> = match args.get("overlays") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(v) => serde_json::from_value(v.clone())?,
                };
                exec_req(
                    session,
                    Request::ViewPreview {
                        compact_normals: false,
                        token: tok,
                        path,
                        materials,
                        overlays,
                    },
                )?
            } else {
                exec_req(
                    session,
                    Request::View {
                        compact_normals: false,
                        path,
                        materials,
                    },
                )?
            };
            Ok(ToolSuccess::Json(res))
        }
        "png" => {
            let view = CameraView::parse(optional_str(args, "view")?.unwrap_or("three_quarter"))?;
            let size = optional_u32(args, "size")?.unwrap_or(DEFAULT_SIZE);
            let wireframe = optional_bool(args, "wireframe", false)?;
            let annotate = optional_bool(args, "annotate", true)?;
            let label_roles: Option<Vec<String>> = match args.get("label_roles") {
                None | Some(Value::Null) => None,
                Some(v) => Some(serde_json::from_value(v.clone())?),
            };
            let has_role_filter = label_roles.as_ref().is_some_and(|roles| !roles.is_empty());
            let labels = optional_bool(args, "labels", has_role_filter)? || has_role_filter;
            let shading = ShadingMode::parse(optional_str(args, "shading")?.unwrap_or("clay"))?;
            let aa = optional_bool(args, "aa", true)?;
            let ao = optional_bool(args, "ao", true)?;
            let perspective = optional_bool(args, "perspective", false)?;
            let clip_name = match optional_str(args, "clip_name")? {
                None => None,
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return Err("render_preview 'clip_name' must be non-empty".into());
                    }
                    Some(trimmed.to_owned())
                }
            };
            let clip_time: Option<f32> = match args.get("clip_time") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let t_f64 = v
                        .as_f64()
                        .ok_or("render_preview 'clip_time' must be a finite number >= 0.0")?;
                    if !t_f64.is_finite() || t_f64 < 0.0 {
                        return Err(format!(
                            "render_preview 'clip_time' must be finite and >= 0.0 (got {t_f64})"
                        )
                        .into());
                    }
                    let t = t_f64 as f32;
                    if !t.is_finite() || t < 0.0 {
                        return Err("render_preview 'clip_time' exceeds finite f32 range".into());
                    }
                    Some(t)
                }
            };
            let morph_weights: BTreeMap<String, f32> = match args.get("morph_weights") {
                None | Some(Value::Null) => BTreeMap::new(),
                Some(v) => {
                    let obj = v.as_object().ok_or(
                        "render_preview 'morph_weights' must be an object mapping morph target names to numbers",
                    )?;
                    let mut map = BTreeMap::new();
                    for (mname, mv) in obj {
                        let w_f64 = mv.as_f64().ok_or_else(|| {
                            format!("render_preview morph_weights[{mname:?}] must be a number")
                        })?;
                        if !w_f64.is_finite() || !(-2.0..=2.0).contains(&w_f64) {
                            return Err(format!(
                                "render_preview morph_weights[{mname:?}] must be finite in -2.0..=2.0 (got {w_f64})"
                            )
                            .into());
                        }
                        map.insert(mname.clone(), w_f64 as f32);
                    }
                    map
                }
            };
            let morph_names: Option<Vec<String>> = match args.get("morph_names") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let names: Vec<String> = serde_json::from_value(v.clone())?;
                    for name in &names {
                        if name.trim().is_empty() {
                            return Err(
                                "render_preview 'morph_names' entries must be non-empty strings"
                                    .into(),
                            );
                        }
                    }
                    Some(names)
                }
            };
            let has_skin_preview =
                matches!(view, CameraView::ExpressionSheet | CameraView::PoseSheet)
                    || clip_name.is_some()
                    || clip_time.is_some()
                    || !morph_weights.is_empty()
                    || morph_names.is_some();

            let section_plane: Option<([f64; 3], [f64; 3])> = match args.get("section_plane") {
                None | Some(Value::Null) => None,
                Some(v) => {
                    let obj = v
                        .as_object()
                        .ok_or("field \"section_plane\" must be an object { origin, normal }")?;
                    let origin = parse_vec3_f64(obj, "origin")?;
                    let normal = parse_vec3_f64(obj, "normal")?;
                    if origin.iter().chain(&normal).any(|x| !x.is_finite()) {
                        return Err(
                            "section_plane origin and normal must contain finite numbers".into(),
                        );
                    }
                    let n2 = normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2];
                    if n2 <= 1e-24 {
                        return Err("section_plane normal must be nonzero".into());
                    }
                    Some((origin, normal))
                }
            };
            let camera_eye: Option<[f32; 3]> = match args.get("camera_eye") {
                None | Some(Value::Null) => None,
                Some(_) => {
                    let v = parse_vec3_f64(args, "camera_eye")?;
                    if v.iter().any(|x| !x.is_finite()) {
                        return Err(
                            "render_preview 'camera_eye' must contain finite numbers".into()
                        );
                    }
                    let f = [v[0] as f32, v[1] as f32, v[2] as f32];
                    if f.iter().any(|x| !x.is_finite()) {
                        return Err("render_preview 'camera_eye' exceeds finite f32 range".into());
                    }
                    Some(f)
                }
            };
            let camera_target: Option<[f32; 3]> = match args.get("camera_target") {
                None | Some(Value::Null) => None,
                Some(_) => {
                    let v = parse_vec3_f64(args, "camera_target")?;
                    if v.iter().any(|x| !x.is_finite()) {
                        return Err(
                            "render_preview 'camera_target' must contain finite numbers".into()
                        );
                    }
                    let f = [v[0] as f32, v[1] as f32, v[2] as f32];
                    if f.iter().any(|x| !x.is_finite()) {
                        return Err(
                            "render_preview 'camera_target' exceeds finite f32 range".into()
                        );
                    }
                    Some(f)
                }
            };
            let focus_role: Option<String> = match optional_str(args, "focus_role")? {
                None => None,
                Some(raw) => {
                    let trimmed = raw.trim();
                    if trimmed.is_empty() {
                        return Err("render_preview 'focus_role' must be non-empty".into());
                    }
                    Some(trimmed.to_owned())
                }
            };
            let show_bones = optional_bool(args, "show_bones", false)?;
            let show_colliders = optional_bool(args, "show_colliders", false)?;
            let show_sockets = optional_bool(args, "show_sockets", false)?;
            let overlay_flags = OverlayFlags {
                show_bones,
                show_colliders,
                show_sockets,
            };
            let render_materials = render_materials_from_view(&materials);

            let render_for_view = |mesh: &PolyMesh, opts: &RenderOptions<'_>| {
                if opts.view == CameraView::CharacterTurnaround {
                    render_character_turnaround_png(mesh, opts)
                } else {
                    render_png(mesh, opts)
                }
            };

            let mut posed = false;
            let (rendered, entity_scope, role_labels) = if let Some(comp) = &composition {
                if has_skin_preview {
                    return Err(
                        "render_preview with expression_sheet, pose_sheet, clip_name, clip_time, morph_weights, or morph_names requires source='active'"
                            .into(),
                    );
                }
                if focus_role.is_some() {
                    return Err("render_preview 'focus_role' requires source='active'".into());
                }
                let opts = RenderOptions {
                    view,
                    size,
                    wireframe,
                    annotate,
                    labels: false,
                    shading,
                    aa,
                    ao,
                    perspective,
                    section_plane,
                    materials: &render_materials,
                    pbr_materials: &comp.pbr_materials,
                    embedded_textures: &comp.embedded_textures,
                    role_labels: &[],
                    camera: CameraOverride {
                        camera_eye,
                        camera_target,
                        ..CameraOverride::default()
                    },
                    overlays: OverlayFlags::default(),
                    overlay_data: RenderOverlayData::default(),
                };
                (render_for_view(&comp.mesh, &opts)?, source, Vec::new())
            } else {
                if has_skin_preview && (token.is_some() || lod_level.is_some_and(|l| l >= 1)) {
                    return Err(
                        "render_preview with expression_sheet, pose_sheet, clip_name, clip_time, or morph_weights cannot be combined with token or lod_level >= 1"
                            .into(),
                    );
                }
                let (mesh, entity_scope, role_labels) = if let Some(lvl) = lod_level
                    && lvl >= 1
                {
                    if token.is_some() {
                        return Err(
                            "render_preview with lod_level >= 1 cannot be combined with token"
                                .into(),
                        );
                    }
                    let lod = lookup_session_lod(session, lvl)?;
                    (Cow::Borrowed(&lod.mesh), "lod", Vec::new())
                } else {
                    preview_polymesh(session, token.as_deref(), labels, label_roles.as_deref())?
                };
                let mut camera = if let Some(ref role) = focus_role {
                    resolve_focus_role(session, token.as_deref(), mesh.as_ref(), role)?
                } else {
                    CameraOverride::default()
                };
                camera.camera_eye = camera_eye;
                camera.camera_target = camera_target;

                let collider_mesh_refs: Vec<&PolyMesh> =
                    active_assets.colliders.iter().map(|c| &c.mesh).collect();
                let ragdoll_capsules = active_assets
                    .character_ragdoll
                    .as_ref()
                    .map(|r| r.capsules.as_slice())
                    .unwrap_or(&[]);
                let evaluated_pose = if let Some(skin) = active_assets.character_skin.as_ref()
                    && (clip_name.is_some() || clip_time.is_some())
                {
                    let target_clip = match clip_name.as_deref() {
                        Some(name) => skin.clips.iter().find(|c| c.name == name),
                        None => skin.clips.first(),
                    };
                    if let Some(clip) = target_clip {
                        mesh_model::character_skin::evaluate_clip_pose(
                            &skin.bones,
                            clip,
                            clip_time.unwrap_or(0.0),
                            true,
                        )
                        .ok()
                    } else {
                        None
                    }
                } else {
                    None
                };
                let overlay_data = RenderOverlayData {
                    skin: active_assets.character_skin.as_ref(),
                    pose: evaluated_pose.as_ref(),
                    bone_world_frames: &[],
                    collider_meshes: &collider_mesh_refs,
                    indexed_colliders: &[],
                    ragdoll_capsules,
                    pack_sockets: &active_assets.character_sockets,
                    bone_sockets: None,
                    world_sockets: &[],
                };
                let opts = RenderOptions {
                    view,
                    size,
                    wireframe,
                    annotate,
                    labels,
                    shading,
                    aa,
                    ao,
                    perspective,
                    section_plane,
                    materials: &render_materials,
                    pbr_materials: &active_assets.materials,
                    embedded_textures: &active_assets.embedded_textures,
                    role_labels: &role_labels,
                    camera,
                    overlays: overlay_flags,
                    overlay_data,
                };
                let out = match view {
                    CameraView::ExpressionSheet => {
                        if session.session_mode() != "ordinary" {
                            return Err(
                                "render_preview(view='expression_sheet') requires ordinary session mode"
                                    .into(),
                            );
                        }
                        let skin = session.character_skin.as_ref().ok_or(
                            "render_preview(view='expression_sheet') requires an active character rig; run rig_and_skin(action='auto_rig') first",
                        )?;
                        modeling::with_validated_session_mesh(session, || {
                            mesh_model::character_skin::validate(
                                mesh.as_ref(),
                                session.active_content_revision(),
                                skin,
                            )?;
                            Ok(())
                        })?;
                        posed = true;
                        render_expression_sheet_png(
                            mesh.as_ref(),
                            skin,
                            morph_names.as_deref(),
                            &opts,
                        )?
                    }
                    CameraView::PoseSheet => {
                        if session.session_mode() != "ordinary" {
                            return Err(
                                "render_preview(view='pose_sheet') requires ordinary session mode"
                                    .into(),
                            );
                        }
                        let skin = session.character_skin.as_ref().ok_or(
                            "render_preview(view='pose_sheet') requires an active character rig; run rig_and_skin(action='auto_rig') first",
                        )?;
                        modeling::with_validated_session_mesh(session, || {
                            mesh_model::character_skin::validate(
                                mesh.as_ref(),
                                session.active_content_revision(),
                                skin,
                            )?;
                            Ok(())
                        })?;
                        posed = true;
                        render_pose_sheet_png(mesh.as_ref(), skin, clip_name.as_deref(), &opts)?
                    }
                    _ if clip_name.is_some()
                        || clip_time.is_some()
                        || !morph_weights.is_empty() =>
                    {
                        if session.session_mode() != "ordinary" {
                            return Err(
                                "posed render_preview requires ordinary session mode".into()
                            );
                        }
                        let skin = session.character_skin.as_ref().ok_or(
                            "render_preview with clip_name, clip_time, or morph_weights requires an active character rig; run rig_and_skin(action='auto_rig') first",
                        )?;
                        modeling::with_validated_session_mesh(session, || {
                            mesh_model::character_skin::validate(
                                mesh.as_ref(),
                                session.active_content_revision(),
                                skin,
                            )?;
                            Ok(())
                        })?;
                        let deformed =
                            mesh_model::character_skin::evaluate_skinned_mesh_for_preview(
                                mesh.as_ref(),
                                skin,
                                clip_name.as_deref(),
                                clip_time,
                                &morph_weights,
                            )?;
                        posed = true;
                        render_for_view(&deformed, &opts)?
                    }
                    _ => render_for_view(mesh.as_ref(), &opts)?,
                };
                (out, entity_scope, role_labels)
            };
            let gameplay_audit_enabled = optional_bool(args, "gameplay_audit", false)?;
            let baseline_png_path = optional_str(args, "baseline_png_path")?.map(str::to_owned);
            let heatmap_png_path = optional_str(args, "heatmap_png_path")?.map(str::to_owned);
            let reference_png_path = optional_str(args, "reference_png_path")?.map(str::to_owned);
            let extract_palette_colors = match optional_u32(args, "extract_palette_colors")? {
                None => None,
                Some(k) if (2..=12).contains(&k) => Some(k as usize),
                Some(k) => {
                    return Err(format!(
                        "render_preview 'extract_palette_colors' must be in 2..=12 (got {k})"
                    )
                    .into());
                }
            };
            let saved_path = if let Some(path_str) = optional_str(args, "path")? {
                std::fs::write(path_str, &rendered.png_bytes)?;
                Some(path_str.to_owned())
            } else {
                None
            };
            let gameplay_audit_json = if gameplay_audit_enabled {
                let mut audit_opts = mesh_render::GameplayAuditOptions::default();
                if let Some(d) = optional_f32(args, "camera_distance")? {
                    audit_opts.camera_distance = d;
                }
                if let Some(fov) = optional_f32(args, "fov_deg")? {
                    audit_opts.fov_deg = fov;
                }
                if let Some(el) = optional_f32(args, "elevation_deg")? {
                    audit_opts.elevation_deg = el;
                }
                audit_opts.size = size.clamp(64, 256);
                let mut role_faces: BTreeMap<String, Vec<mesh_model::FaceId>> = BTreeMap::new();
                if composition.is_none() && session.session_mode() == "ordinary" {
                    let content = if let Some(tok) = token.as_deref()
                        && let Some(pending) = session.pending.get(tok)
                    {
                        pending.preview()
                    } else {
                        session.document.content()
                    };
                    for (name, sel) in &content.selections {
                        let fids: Vec<mesh_model::FaceId> = sel
                            .entities
                            .iter()
                            .filter_map(|e| match e {
                                mesh_document::EntityRef::Face(id) => Some(*id),
                                _ => None,
                            })
                            .collect();
                        if !fids.is_empty() {
                            role_faces.insert(name.clone(), fids);
                        }
                    }
                    for (name, out) in &content.outputs {
                        let fids: Vec<mesh_model::FaceId> = out
                            .entities
                            .iter()
                            .filter_map(|e| match e {
                                mesh_document::EntityRef::Face(id) => Some(*id),
                                _ => None,
                            })
                            .collect();
                        if !fids.is_empty() {
                            role_faces.entry(name.clone()).or_insert(fids);
                        }
                    }
                }
                let report = if let Some(comp) = &composition {
                    mesh_render::audit_gameplay_readability(
                        &comp.mesh,
                        &comp.pbr_materials,
                        &comp.embedded_textures,
                        &role_faces,
                        &audit_opts,
                    )?
                } else {
                    let (audit_mesh, _, _) = if let Some(lvl) = lod_level
                        && lvl >= 1
                    {
                        let lod = lookup_session_lod(session, lvl)?;
                        (Cow::Borrowed(&lod.mesh), "lod", Vec::new())
                    } else {
                        preview_polymesh(session, token.as_deref(), false, None)?
                    };
                    mesh_render::audit_gameplay_readability(
                        audit_mesh.as_ref(),
                        &active_assets.materials,
                        &active_assets.embedded_textures,
                        &role_faces,
                        &audit_opts,
                    )?
                };
                Some(serde_json::to_value(&report)?)
            } else {
                None
            };
            let visual_diff_json = if let Some(base_path) = baseline_png_path {
                let baseline_bytes = std::fs::read(&base_path)
                    .map_err(|e| format!("failed to read baseline_png_path {base_path:?}: {e}"))?;
                let diff = mesh_render::compare_renders_png(&baseline_bytes, &rendered.png_bytes)
                    .map_err(|e| format!("visual diff failed: {e}"))?;
                if let Some(hm_path) = heatmap_png_path.as_deref() {
                    write_bytes_atomic(std::path::Path::new(hm_path), &diff.heatmap_png)?;
                }
                let mut dj = serde_json::to_value(&diff)?;
                if let Some(hm_path) = heatmap_png_path
                    && let Some(obj) = dj.as_object_mut()
                {
                    obj.insert("heatmap_png_path".into(), json!(hm_path));
                }
                Some(dj)
            } else {
                None
            };
            let (lookdev_alignment_json, extracted_palette_json) = if let Some(ref_path) =
                reference_png_path
            {
                let ref_bytes = std::fs::read(&ref_path)
                    .map_err(|e| format!("failed to read reference_png_path {ref_path:?}: {e}"))?;
                let k = extract_palette_colors.unwrap_or(5);
                let alignment =
                    mesh_render::score_against_reference_with_k(&rendered.png_bytes, &ref_bytes, k)
                        .map_err(|e| format!("lookdev alignment failed: {e}"))?;
                let palette_json = if extract_palette_colors.is_some() {
                    Some(serde_json::to_value(&alignment.reference_palette)?)
                } else {
                    None
                };
                (Some(serde_json::to_value(&alignment)?), palette_json)
            } else if let Some(k) = extract_palette_colors {
                let palette = mesh_render::extract_style_palette(&rendered.png_bytes, k)
                    .map_err(|e| format!("palette extraction failed: {e}"))?;
                (None, Some(serde_json::to_value(&palette)?))
            } else {
                (None, None)
            };
            let png_base64 = STANDARD.encode(&rendered.png_bytes);
            let labeled_roles: Vec<&str> = role_labels.iter().map(|r| r.name.as_str()).collect();
            let mut metadata = json!({
                "source": source,
                "format": "png",
                "view": rendered.view,
                "width": rendered.width,
                "height": rendered.height,
                "wireframe": wireframe,
                "annotate": annotate,
                "labels": labels && composition.is_none(),
                "labeled_roles": labeled_roles,
                "shading": shading.as_str(),
                "aa": aa,
                "ao": ao,
                "perspective": perspective,
                "section_plane": section_plane.map(|(o, n)| json!({"origin": o, "normal": n})),
                "camera_eye": camera_eye,
                "camera_target": camera_target,
                "focus_role": focus_role,
                "show_bones": show_bones,
                "show_colliders": show_colliders,
                "show_sockets": show_sockets,
                "entity_scope": entity_scope,
                "token": token,
                "lod_level": lod_level,
                "session_mode": session.session_mode(),
                "document_id": session.active_document_id(),
                "revision": session.active_revision(),
                "vertex_count": rendered.vertex_count,
                "triangle_count": rendered.triangle_count,
                "bounds": rendered.bounds.map(|(lo, hi)| json!({"min": lo, "max": hi})),
                "bytes": rendered.png_bytes.len(),
                "saved_path": saved_path,
            });
            if let Some(ga) = gameplay_audit_json
                && let Some(obj) = metadata.as_object_mut()
            {
                obj.insert("gameplay_audit".into(), ga);
            }
            if let Some(vd) = visual_diff_json
                && let Some(obj) = metadata.as_object_mut()
            {
                obj.insert("visual_diff".into(), vd);
            }
            if let Some(la) = lookdev_alignment_json
                && let Some(obj) = metadata.as_object_mut()
            {
                obj.insert("lookdev_alignment".into(), la);
            }
            if let Some(ep) = extracted_palette_json
                && let Some(obj) = metadata.as_object_mut()
            {
                obj.insert("extracted_palette".into(), ep);
            }
            if posed && let Some(obj) = metadata.as_object_mut() {
                obj.insert("posed".into(), json!(true));
                if let Some(ref cn) = clip_name {
                    obj.insert("clip_name".into(), json!(cn));
                }
                if let Some(ct) = clip_time {
                    obj.insert("clip_time".into(), json!(ct));
                }
                if !morph_weights.is_empty() {
                    obj.insert("morph_weights".into(), json!(morph_weights));
                }
                if let Some(ref mns) = morph_names {
                    obj.insert("morph_names".into(), json!(mns));
                }
            }
            Ok(ToolSuccess::ImageAndText {
                png_base64,
                metadata,
            })
        }
        other => Err(format!(
            "unknown render_preview format {other:?}; expected \"png\" or \"html\""
        )
        .into()),
    }
}

#[inline(never)]
fn tool_export_mesh(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let action = require_str(args, "action")?;
    let path = PathBuf::from(require_str(args, "path")?);
    let expected_revision =
        optional_u64(args, "expected_revision")?.unwrap_or_else(|| session.active_revision());
    let detail = parse_response_detail(args, ResponseDetail::Compact)?;
    let mode = session.session_mode();

    let res = match (mode, action) {
        ("asset", "save") => exec_req(session, Request::AssetSave { path })?,
        ("asset", "save_compact") => exec_req(session, Request::AssetSaveCompact { path })?,
        ("asset", "load") => exec_req(
            session,
            Request::AssetLoad {
                expected_revision,
                path,
                detail,
            },
        )?,
        ("asset", "export_glb") => {
            let options = match args.get("options") {
                None | Some(Value::Null) => Default::default(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            exec_req(session, Request::AssetExportGlb { path, options })?
        }
        ("precise", "save") => exec_req(session, Request::PreciseSave { path })?,
        ("precise", "load") => exec_req(
            session,
            Request::PreciseLoad {
                path,
                expected_revision,
            },
        )?,
        ("precise", "export_glb") => {
            let target_val = args
                .get("target")
                .ok_or("precise export_glb requires 'target'")?;
            let target = serde_json::from_value(target_val.clone())?;
            let placement = parse_vec3_f64(args, "placement")?;
            let max_world_error = args
                .get("max_world_error")
                .and_then(Value::as_f64)
                .ok_or("precise export_glb requires numeric 'max_world_error'")?;
            let options = match args.get("options") {
                None | Some(Value::Null) => Default::default(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            exec_req(
                session,
                Request::PreciseExportGlb {
                    expected_revision,
                    path,
                    target,
                    placement,
                    max_world_error,
                    options,
                },
            )?
        }
        ("ordinary", "export_obj") => {
            let triangulated = optional_bool(args, "triangulated", false)?;
            let units = match optional_str(args, "units")? {
                None | Some("model") => ObjUnits::Model,
                Some("metres") => ObjUnits::Metres,
                Some(other) => {
                    return Err(format!(
                        "invalid OBJ units {other:?}; expected \"model\" or \"metres\""
                    )
                    .into());
                }
            };
            let metres_per_model_unit = match args.get("metres_per_model_unit") {
                None | Some(Value::Null) => 1.0,
                Some(v) => v.as_f64().ok_or("metres_per_model_unit must be a number")?,
            };
            exec_req(
                session,
                Request::ExportObj {
                    path,
                    triangulated,
                    units,
                    metres_per_model_unit,
                },
            )?
        }
        ("ordinary", "export_glb") => {
            let mut options: mesh_model::game::export::Options = match args.get("options") {
                None | Some(Value::Null) => Default::default(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            for (&slot, mat) in &session.materials {
                options.materials.entry(slot).or_insert_with(|| mat.clone());
            }
            let mut merged_textures: mesh_model::game::export::EmbeddedTextures =
                session.embedded_textures.clone();
            if let Some(v) = args.get("texture_files").filter(|v| !v.is_null()) {
                let file_map: BTreeMap<String, PathBuf> = serde_json::from_value(v.clone())?;
                merged_textures.extend(crate::export_textures::load(&file_map)?);
            }
            let asset_name = optional_str(args, "asset_name")?.unwrap_or("asset");
            if asset_name.is_empty()
                || asset_name.chars().count() > 128
                || asset_name.chars().any(char::is_control)
            {
                return Err(
                    "field \"asset_name\" must be a non-empty string of at most 128 characters without control characters"
                        .into(),
                );
            }
            let include_lods = optional_bool_opt(args, "include_lods")?;
            let include_colliders = optional_bool_opt(args, "include_colliders")?;
            let cur_rev = session.active_content_revision();
            let selected_lods: Vec<mesh_model::game::export::BundleLod<'_>> = match include_lods {
                Some(false) => Vec::new(),
                Some(true) => session
                    .lods
                    .iter()
                    .map(|lod| mesh_model::game::export::BundleLod {
                        level: lod.level,
                        mesh: &lod.mesh,
                    })
                    .collect(),
                None => session
                    .lods
                    .iter()
                    .filter(|lod| lod.source_revision == cur_rev)
                    .map(|lod| mesh_model::game::export::BundleLod {
                        level: lod.level,
                        mesh: &lod.mesh,
                    })
                    .collect(),
            };
            let selected_colliders: Vec<mesh_model::game::export::BundleCollider<'_>> =
                match include_colliders {
                    Some(false) => Vec::new(),
                    Some(true) => session
                        .colliders
                        .iter()
                        .map(|col| mesh_model::game::export::BundleCollider {
                            name: &col.name,
                            kind: &col.kind,
                            mesh: &col.mesh,
                        })
                        .collect(),
                    None => session
                        .colliders
                        .iter()
                        .filter(|col| col.source_revision == cur_rev)
                        .map(|col| mesh_model::game::export::BundleCollider {
                            name: &col.name,
                            kind: &col.kind,
                            mesh: &col.mesh,
                        })
                        .collect(),
                };
            let mut used_materials = BTreeSet::<u32>::new();
            for face in session.document.mesh().faces.values() {
                used_materials.insert(face.material);
            }
            for lod in &selected_lods {
                for face in lod.mesh.faces.values() {
                    used_materials.insert(face.material);
                }
            }
            let referenced_uris: BTreeSet<String> = options
                .materials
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
                .map(|t| t.uri.clone())
                .collect();
            let filtered_textures: mesh_model::game::export::EmbeddedTextures = merged_textures
                .into_iter()
                .filter(|(uri, _)| referenced_uris.contains(uri))
                .collect();
            let embedded_texture_count = filtered_textures.len();
            if !selected_lods.is_empty() || !selected_colliders.is_empty() {
                let bundle = mesh_model::game::export::AssetBundle {
                    asset_name,
                    lod0: session.document.mesh(),
                    lods: &selected_lods,
                    colliders: &selected_colliders,
                };
                let bytes = session.with_validated_mesh_reuse(|| {
                    Ok(mesh_model::game::export::glb_bundle(
                        &bundle,
                        &options,
                        &filtered_textures,
                    )?)
                })?;
                let check = mesh_model::export_checks::check_glb_bytes(&bytes)
                    .map_err(|err| format!("bundled GLB verification failed: {err}"))?;
                if check.get("ok").and_then(Value::as_bool) != Some(true) {
                    return Err(format!(
                        "bundled GLB verification reported issues: {}",
                        check.get("issues").unwrap_or(&Value::Null)
                    )
                    .into());
                }
                write_bytes_atomic(&path, &bytes)?;
                let (nodes, material_count) = glb_chunk_summary(&bytes);
                json!({
                    "path": path,
                    "format": "glb",
                    "byte_length": bytes.len(),
                    "asset_name": asset_name,
                    "bundled": true,
                    "lod_count": 1 + selected_lods.len(),
                    "collider_count": selected_colliders.len(),
                    "material_count": material_count,
                    "embedded_textures": embedded_texture_count,
                    "has_tangents": true,
                    "nodes": nodes,
                })
            } else if !filtered_textures.is_empty() {
                let bytes = session.with_validated_mesh_reuse(|| {
                    Ok(mesh_model::game::export::glb_with_textures_named(
                        session.document.mesh(),
                        &options,
                        &filtered_textures,
                        asset_name,
                    )?)
                })?;
                write_bytes_atomic(&path, &bytes)?;
                let (nodes, material_count) = glb_chunk_summary(&bytes);
                json!({
                    "path": path,
                    "format": "glb",
                    "byte_length": bytes.len(),
                    "asset_name": asset_name,
                    "bundled": false,
                    "material_count": material_count,
                    "embedded_textures": embedded_texture_count,
                    "has_tangents": true,
                    "nodes": nodes,
                })
            } else {
                let bytes = session.with_validated_mesh_reuse(|| {
                    Ok(mesh_model::game::export::glb_named(
                        session.document.mesh(),
                        &options,
                        asset_name,
                    )?)
                })?;
                write_bytes_atomic(&path, &bytes)?;
                let (nodes, material_count) = glb_chunk_summary(&bytes);
                json!({
                    "path": path,
                    "format": "glb",
                    "byte_length": bytes.len(),
                    "asset_name": asset_name,
                    "bundled": false,
                    "material_count": material_count,
                    "embedded_textures": 0,
                    "has_tangents": true,
                    "nodes": nodes,
                })
            }
        }
        ("ordinary", "export_stl") => {
            let mesh = session.document.mesh();
            if mesh.faces.is_empty() || mesh.vertices.is_empty() {
                return Err("export_stl requires a non-empty mesh".into());
            }
            let ascii = optional_bool(args, "ascii", false)?;
            let asset_name = optional_str(args, "asset_name")?.unwrap_or("asset");
            if asset_name.is_empty()
                || asset_name.chars().count() > 128
                || asset_name.chars().any(char::is_control)
            {
                return Err(
                    "field \"asset_name\" must be a non-empty string of at most 128 characters without control characters"
                        .into(),
                );
            }
            let (bytes, triangle_count, bounds) = if ascii {
                let text = session.with_validated_mesh_reuse(|| {
                    Ok(mesh_model::stl::to_ascii_stl(
                        session.document.mesh(),
                        asset_name,
                    )?)
                })?;
                let tri_count = text.matches("facet normal ").count();
                let bounds = mesh_bounds_f32(session.document.mesh());
                (text.into_bytes(), tri_count, bounds)
            } else {
                let bytes = session.with_validated_mesh_reuse(|| {
                    Ok(mesh_model::stl::to_binary_stl(
                        session.document.mesh(),
                        asset_name,
                    )?)
                })?;
                let summary = mesh_model::stl::verify_binary_stl(&bytes)
                    .map_err(|err| format!("binary STL verification failed: {err}"))?;
                (bytes, summary.triangle_count as usize, Some(summary.bounds))
            };
            write_bytes_atomic(&path, &bytes)?;
            json!({
                "path": path,
                "format": "stl",
                "binary": !ascii,
                "byte_length": bytes.len(),
                "triangle_count": triangle_count,
                "bounds": bounds.map(|(lo, hi)| json!({ "min": lo, "max": hi })),
            })
        }
        ("ordinary", "export_3mf") => {
            let mesh = session.document.mesh();
            if mesh.faces.is_empty() || mesh.vertices.is_empty() {
                return Err("export_3mf requires a non-empty mesh".into());
            }
            let unit = parse_threemf_unit(optional_str(args, "unit")?)?;
            let asset_name = optional_str(args, "asset_name")?.unwrap_or("asset");
            if asset_name.is_empty()
                || asset_name.chars().count() > 128
                || asset_name.chars().any(char::is_control)
            {
                return Err(
                    "field \"asset_name\" must be a non-empty string of at most 128 characters without control characters"
                        .into(),
                );
            }
            let bytes = session.with_validated_mesh_reuse(|| {
                Ok(mesh_model::threemf::to_3mf(
                    session.document.mesh(),
                    asset_name,
                    unit,
                )?)
            })?;
            let summary = mesh_model::threemf::verify_3mf(&bytes)
                .map_err(|err| format!("3MF verification failed: {err}"))?;
            let bounds = mesh_bounds_f32(session.document.mesh());
            write_bytes_atomic(&path, &bytes)?;
            json!({
                "path": path,
                "format": "3mf",
                "unit": unit.as_str(),
                "byte_length": bytes.len(),
                "triangle_count": summary.triangle_count,
                "bounds": bounds.map(|(lo, hi)| json!({ "min": lo, "max": hi })),
            })
        }
        ("ordinary", "export_moldpack") => {
            if path.as_os_str().is_empty() || path.to_str().is_some_and(|s| s.trim().is_empty()) {
                return Err("export_moldpack requires a non-empty \"path\"".into());
            }
            let mesh = session.document.mesh();
            if mesh.faces.is_empty() || mesh.vertices.is_empty() {
                return Err("export_moldpack requires a non-empty mesh".into());
            }
            let asset_name = optional_str(args, "asset_name")?.unwrap_or("asset");
            if asset_name.is_empty()
                || asset_name.chars().count() > 128
                || asset_name.chars().any(char::is_control)
            {
                return Err(
                    "field \"asset_name\" must be a non-empty string of at most 128 characters without control characters"
                        .into(),
                );
            }
            let include_lods = optional_bool(args, "include_lods", true)?;
            let include_colliders = optional_bool(args, "include_colliders", true)?;
            let lod_entries: Vec<(usize, PolyMesh, f32, f32)> = if include_lods {
                session
                    .lods
                    .iter()
                    .map(|lod| {
                        (
                            lod.level,
                            lod.mesh.clone(),
                            lod.max_distance_error,
                            lod.max_normal_error_deg,
                        )
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let collider_entries: Vec<(String, String, PolyMesh)> = if include_colliders {
                session
                    .colliders
                    .iter()
                    .map(|col| (col.name.clone(), col.kind.clone(), col.mesh.clone()))
                    .collect()
            } else {
                Vec::new()
            };
            let has_vertex_colors = !mesh.game_attributes.colors.is_empty();
            let has_skin = session.character_skin.is_some();
            let morph_targets = session
                .character_skin
                .as_ref()
                .map_or(0, |s| s.morph_targets.len());
            let clips = session.character_skin.as_ref().map_or(0, |s| s.clips.len());
            let material_count = session.materials.len();
            let embedded_texture_count = session.embedded_textures.len();
            let lod_count = 1 + lod_entries.len();
            let collider_count = collider_entries.len();

            let asset = session.with_validated_mesh_reuse(|| {
                Ok(mesh_model::moldpack::pack_asset_from_mesh(
                    asset_name,
                    session.document.mesh(),
                    &lod_entries,
                    &collider_entries,
                    &session.materials,
                    &session.embedded_textures,
                    session.character_skin.as_ref(),
                )?)
            })?;
            let pack = mesh_model::moldpack::MoldPack {
                assets: vec![asset],
                scenes: Vec::new(),
            };
            let bytes = pack.to_bytes()?;
            let hdr = mesh_model::moldpack::MoldPack::inspect_header(&bytes)?;
            let indexed = (hdr.flags & mesh_model::moldpack::MOLDPAK_FLAG_INDEXED) != 0;
            write_bytes_atomic(&path, &bytes)?;
            json!({
                "status": "ok",
                "action": "export_moldpack",
                "format": "moldpack",
                "version": hdr.version,
                "indexed": indexed,
                "path": path,
                "asset_name": asset_name,
                "bytes": bytes.len(),
                "content_hash": format!("{:016x}", hdr.content_hash),
                "lods": lod_count,
                "colliders": collider_count,
                "materials": material_count,
                "embedded_textures": embedded_texture_count,
                "has_skin": has_skin,
                "morph_targets": morph_targets,
                "clips": clips,
                "has_vertex_colors": has_vertex_colors,
            })
        }
        ("ordinary", "save") => exec_req(session, Request::Save { path })?,
        ("ordinary", "save_compact") => exec_req(session, Request::SaveCompact { path })?,
        ("ordinary", "save_current") => exec_req(session, Request::SaveCurrent { path })?,
        ("ordinary", "save_binary") => exec_req(
            session,
            Request::SaveBinary {
                path: path.to_string_lossy().into_owned(),
            },
        )?,
        ("ordinary", "load") => exec_req(
            session,
            Request::Load {
                path,
                expected_revision,
                detail,
            },
        )?,
        ("ordinary", "load_binary") => exec_req(
            session,
            Request::LoadBinary {
                path: path.to_string_lossy().into_owned(),
                expected_revision,
                detail,
            },
        )?,
        ("ordinary", "import_obj") => {
            let options = match args.get("options") {
                None | Some(Value::Null) => Default::default(),
                Some(v) => serde_json::from_value(v.clone())?,
            };
            exec_req(
                session,
                Request::ImportObj {
                    path,
                    expected_revision,
                    options,
                },
            )?
        }
        (m, a) => {
            return Err(
                format!("export_mesh action {a:?} is not supported in {m} session mode").into(),
            );
        }
    };
    Ok(ToolSuccess::Json(res))
}

#[inline(never)]
fn tool_kernel_raw(
    session: &mut Session,
    args: &Map<String, Value>,
    raw_line: Option<&str>,
) -> Result<ToolSuccess> {
    let lossless_args = lossless_arguments_from_line(raw_line)?;
    let req_val = lossless_args
        .as_ref()
        .and_then(|v| v.get("request"))
        .or_else(|| args.get("request"))
        .ok_or("kernel_raw requires a 'request' object")?;
    let bytes = serde_json::to_vec(req_val)?;
    let request = crate::parse_session_request(&bytes)?;
    Ok(ToolSuccess::Json(exec_req(session, request)?))
}

const MAX_MCP_ERROR_BYTES: usize = 1024;
const TRUNCATED_SUFFIX: &str = "... [truncated]";

pub(crate) fn truncate_mcp_error_message(msg: &str, max_bytes: usize) -> String {
    if msg.len() <= max_bytes {
        return msg.to_owned();
    }
    let keep = max_bytes.saturating_sub(TRUNCATED_SUFFIX.len());
    let mut end = keep.min(msg.len());
    while end > 0 && !msg.is_char_boundary(end) {
        end -= 1;
    }
    let mut out = String::with_capacity(end + TRUNCATED_SUFFIX.len());
    out.push_str(&msg[..end]);
    out.push_str(TRUNCATED_SUFFIX);
    out
}

fn operation_oversized_summary(op: &Operation) -> Option<String> {
    match op {
        Operation::BooleanSolid { kind, operand, .. } => Some(format!(
            "boolean_solid({kind:?}, operand_vertices={}, operand_faces={})",
            operand.vertices.len(),
            operand.faces.len()
        )),
        Operation::AttributedBooleanSolid { kind, operand, .. } => Some(format!(
            "attributed_boolean_solid({kind:?}, operand_vertices={}, operand_faces={})",
            operand.vertices.len(),
            operand.faces.len()
        )),
        Operation::Boolean { kind, operand } => Some(format!(
            "boolean({kind:?}, operand_vertices={}, operand_faces={})",
            operand.vertices.len(),
            operand.faces.len()
        )),
        Operation::ConformSurface { target, .. } => Some(format!(
            "conform_surface(target_vertices={}, target_faces={})",
            target.vertices.len(),
            target.faces.len()
        )),
        Operation::Conform { target, .. } => Some(format!(
            "conform(target_vertices={}, target_faces={})",
            target.vertices.len(),
            target.faces.len()
        )),
        _ => {
            if serde_json::to_vec(op).is_ok_and(|b| b.len() > MAX_MCP_ERROR_BYTES) {
                Some("oversized_operation".to_owned())
            } else {
                None
            }
        }
    }
}

fn sanitize_model_error(err: mesh_model::ModelError) -> mesh_model::ModelError {
    match err {
        mesh_model::ModelError::Invalid(msg) => {
            mesh_model::ModelError::Invalid(truncate_mcp_error_message(&msg, MAX_MCP_ERROR_BYTES))
        }
        mesh_model::ModelError::Unsupported(msg) => mesh_model::ModelError::Unsupported(
            truncate_mcp_error_message(&msg, MAX_MCP_ERROR_BYTES),
        ),
        other => other,
    }
}

fn sanitize_document_error(err: mesh_document::DocumentError) -> mesh_document::DocumentError {
    use mesh_document::DocumentError;
    use mesh_model::ModelError;
    match err {
        DocumentError::Operation {
            index,
            operation,
            source,
        } => {
            if let Some(summary) = operation_oversized_summary(&operation) {
                // Avoid serializing multi-KB embedded operand PolyMesh JSON into
                // protocol::diagnostic's `operation` field while preserving structured
                // ModelError codes, intersections, and concise operation context.
                let compact_source = match source {
                    ModelError::Invalid(msg) => ModelError::Invalid(truncate_mcp_error_message(
                        &format!("operation {index} ({summary}): {msg}"),
                        MAX_MCP_ERROR_BYTES,
                    )),
                    ModelError::Unsupported(msg) => {
                        ModelError::Unsupported(truncate_mcp_error_message(
                            &format!("operation {index} ({summary}): {msg}"),
                            MAX_MCP_ERROR_BYTES,
                        ))
                    }
                    other => other,
                };
                DocumentError::Model(compact_source)
            } else {
                DocumentError::Operation {
                    index,
                    operation,
                    source: sanitize_model_error(source),
                }
            }
        }
        DocumentError::Model(source) => DocumentError::Model(sanitize_model_error(source)),
        DocumentError::Execution { backend, reason } => DocumentError::Execution {
            backend,
            reason: truncate_mcp_error_message(&reason, MAX_MCP_ERROR_BYTES),
        },
        DocumentError::Invalid(msg) => {
            DocumentError::Invalid(truncate_mcp_error_message(&msg, MAX_MCP_ERROR_BYTES))
        }
        DocumentError::Program {
            step,
            condition,
            candidates,
            candidate_count,
            source,
        } => DocumentError::Program {
            step,
            condition: truncate_mcp_error_message(&condition, MAX_MCP_ERROR_BYTES),
            candidates,
            candidate_count,
            source: source.map(|s| Box::new(sanitize_document_error(*s))),
        },
        other => other,
    }
}

pub(crate) fn sanitize_mcp_error(err: Box<dyn std::error::Error>) -> Box<dyn std::error::Error> {
    let err = match err.downcast::<mesh_document::DocumentError>() {
        Ok(doc_err) => return Box::new(sanitize_document_error(*doc_err)),
        Err(other) => other,
    };
    let err = match err.downcast::<mesh_document::local_parts::AssetError>() {
        Ok(asset_err) => {
            let sanitized = match *asset_err {
                mesh_document::local_parts::AssetError::Part { part, source } => {
                    mesh_document::local_parts::AssetError::Part {
                        part,
                        source: sanitize_document_error(source),
                    }
                }
                mesh_document::local_parts::AssetError::Document(source) => {
                    mesh_document::local_parts::AssetError::Document(sanitize_document_error(
                        source,
                    ))
                }
            };
            return Box::new(sanitized);
        }
        Err(other) => other,
    };
    let err = match err.downcast::<mesh_model::ModelError>() {
        Ok(model_err) => return Box::new(sanitize_model_error(*model_err)),
        Err(other) => other,
    };
    let msg = err.to_string();
    if msg.len() > MAX_MCP_ERROR_BYTES {
        truncate_mcp_error_message(&msg, MAX_MCP_ERROR_BYTES).into()
    } else {
        err
    }
}

#[inline(never)]
pub(crate) fn call(
    session: &mut Session,
    name: &str,
    arguments: Value,
    raw_line: Option<&str>,
) -> Result<ToolSuccess> {
    let args_owned = match arguments {
        Value::Object(map) => map,
        Value::Null => Map::new(),
        _ => return Err("tool arguments must be a JSON object".into()),
    };
    let args = &args_owned;

    match name {
        "discover_operations" => tool_discover_operations(session, args),
        "describe_tool_contract" => tool_describe_tool_contract(session, args),
        "inspect_scene" => tool_inspect_scene(session, args),
        "measure_geometry" => tool_measure_geometry(session, args, raw_line),
        "check_quality" => tool_check_quality(session, args, raw_line),
        "build_primitive" => tool_build_primitive(session, args),
        "apply_operations" => tool_apply_or_prepare(session, args, false),
        "prepare_edit" => tool_apply_or_prepare(session, args, true),
        "commit_edit" => tool_commit_edit(session, args),
        "discard_edit" => tool_discard_edit(session, args),
        "undo_redo" => tool_undo_redo(session, args),
        "define_or_edit_program" => tool_define_or_edit_program(session, args),
        "manage_asset_or_precise" => tool_manage_asset_or_precise(session, args),
        "render_preview" => tool_render_preview(session, args),
        "explore_variants" => tool_explore_variants(session, args),
        "export_mesh" => tool_export_mesh(session, args),
        "kernel_raw" => tool_kernel_raw(session, args, raw_line),
        other if modeling::is_modeling_tool(other) => modeling::call(session, other, args),
        other => Err(format!("unknown MCP tool {other:?}").into()),
    }
    .map_err(sanitize_mcp_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_mcp_error_message_preserves_short_and_caps_utf8_cleanly() {
        assert_eq!(
            truncate_mcp_error_message("degenerate polygon", MAX_MCP_ERROR_BYTES),
            "degenerate polygon"
        );
        let multi_byte = "λ".repeat(700); // 1400 bytes
        let capped = truncate_mcp_error_message(&multi_byte, MAX_MCP_ERROR_BYTES);
        assert!(capped.len() <= MAX_MCP_ERROR_BYTES);
        assert!(capped.ends_with(TRUNCATED_SUFFIX));
    }

    #[test]
    fn sanitize_mcp_error_strips_boolean_polymesh_json_dump() {
        let (_, cyl) = mesh_model::plan_and_evaluate(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius: 0.5,
                height: 2.0,
                segments: 24,
            }),
        )
        .unwrap();
        let raw_err: Box<dyn std::error::Error> =
            Box::new(mesh_document::DocumentError::Operation {
                index: 0,
                operation: Box::new(Operation::BooleanSolid {
                    kind: mesh_model::BooleanKind::Difference,
                    operand: Box::new(cyl),
                    operand_roles: BTreeMap::new(),
                }),
                source: mesh_model::ModelError::Invalid("degenerate polygon".into()),
            });

        let sanitized = sanitize_mcp_error(raw_err);
        let diag = crate::protocol::diagnostic(sanitized.as_ref());
        let serialized = serde_json::to_string(&diag).unwrap();
        assert_eq!(diag["code"], json!("invalid_geometry"));
        assert!(
            diag["condition"]
                .as_str()
                .unwrap()
                .contains("degenerate polygon")
        );
        assert!(diag.get("operation").is_none());
        assert!(
            serialized.len() <= MAX_MCP_ERROR_BYTES,
            "sanitized diagnostic should be compact, got {} bytes: {serialized}",
            serialized.len()
        );
    }

    #[test]
    fn sanitize_mcp_error_leaves_concise_errors_untouched() {
        let stale: Box<dyn std::error::Error> = Box::new(mesh_document::DocumentError::Stale);
        let sanitized = sanitize_mcp_error(stale);
        let diag = crate::protocol::diagnostic(sanitized.as_ref());
        assert_eq!(diag["code"], json!("stale_revision"));

        let oversized_plain: Box<dyn std::error::Error> =
            format!("{{\"vertices\":{}}}", "x".repeat(4096)).into();
        let capped = sanitize_mcp_error(oversized_plain);
        let msg = capped.to_string();
        assert!(msg.len() <= MAX_MCP_ERROR_BYTES);
        assert!(msg.ends_with(TRUNCATED_SUFFIX));
    }
}
