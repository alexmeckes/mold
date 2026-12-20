//! Phase 28 Native Character Creation Engine MCP Verbs:
//!   - `sculpt_sdf`           — Smooth-CSG SDF Surface-Net sculpting + Taubin smoothing + curvature baking
//!   - `build_character_base` — Parametric sculpted anatomical base meshes + 15 joint sockets
//!   - `fit_garment_shell`    — Body-conforming armor shell extraction & draped pleated garments
//!   - `character_workspace`  — Multi-subtool character studio, cross-subtool Contact AO + PBR baker,
//!                              native multi-subtool PBR preview, and rigid-socket rigged/animated GLB export

use super::*;
use crate::mcp::render::{CameraView, RenderOptions, ShadingMode, render_png};
use base64::{Engine, engine::general_purpose::STANDARD};
use mesh_model::game::{
    CharacterArchetype, CharacterBaseOptions, CharacterMaterialOptions, CharacterPartOptions,
    CharacterPartSpec, CharacterSockets, CharacterSubtool, CharacterWorkspace, GameOperation,
    GarmentShellOptions, SculptBrushKind, SculptFalloff, SculptMeshOptions, SculptMeshSpec,
    SculptSymmetry, SdfSculptOptions, SubdCageOptions, build_character_base, build_character_part,
    build_sculpt_mesh, build_sdf_sculpt, build_subd_cage, fit_garment_shell,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static SESSION_WORKSPACES: OnceLock<Mutex<BTreeMap<String, CharacterWorkspace>>> = OnceLock::new();

fn workspaces() -> &'static Mutex<BTreeMap<String, CharacterWorkspace>> {
    SESSION_WORKSPACES.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub(super) fn is_character_tool(name: &str) -> bool {
    matches!(
        name,
        "sculpt_sdf"
            | "build_character_base"
            | "fit_garment_shell"
            | "build_character_part"
            | "build_sculpt_mesh"
            | "build_subd_cage"
            | "character_workspace"
    )
}

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool_def(
            "sculpt_sdf",
            "Sculpt organic or stylized low-poly geometry from a smooth-CSG SDF tree (sphere, ellipsoid, tapered capsule, round_box, torus, cone, variable-radius curve_tube, half_space) using Surface-Net dual contouring with Newton isosurface projection, Taubin smoothing, auto-smooth creases, and optional curvature baking. Can replace the active mesh or insert directly into the live character_workspace as a named subtool.",
            json!({
                "type": "object",
                "properties": {
                    "nodes": {
                        "type": "array",
                        "minItems": 1,
                        "description": "Ordered SDF CSG nodes [{ shape: { kind, ... }, op?: 'union'|'subtract'|'intersect', smooth_k?: number, mirror_x?: bool }]."
                    },
                    "resolution": { "type": "integer", "minimum": 12, "maximum": 96, "default": 44 },
                    "taubin_iterations": { "type": "integer", "minimum": 0, "maximum": 16, "default": 3 },
                    "surface_project_steps": { "type": "integer", "minimum": 0, "maximum": 5, "default": 2 },
                    "auto_smooth_deg": { "type": "number", "default": 42.0 },
                    "uv_mode": { "type": "string", "enum": ["box_triplanar", "planar_front", "cylindrical"], "default": "box_triplanar" },
                    "uv_scale": { "type": "number", "default": 1.0 },
                    "bake_curvature_vcolor": { "type": "boolean", "default": false },
                    "subtool_name": { "type": "string", "description": "Optional: add directly into active character_workspace under this subtool name instead of only replacing the session mesh." },
                    "material": { "type": "object", "description": "Optional CharacterMaterialOptions when adding directly to character_workspace." },
                    "rigid_bone": { "type": "string", "description": "Optional rigid socket bone name (e.g. 'head', 'hand_r', 'hand_l', 'shoulder_l', 'chest') when adding to character_workspace." }
                },
                "required": ["nodes"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "build_character_base",
            "Build a parametric, anatomically sculpted 3D character base mesh ('heroic_humanoid', 'heroic_caster', 'anatomical_skeleton', 'digitigrade_beast', 'dread_overlord') with carved 3D facial features, grounded heroic A-stance, and 15 joint socket coordinates. Optionally initializes a live multi-subtool character_workspace with this base body.",
            json!({
                "type": "object",
                "properties": {
                    "archetype": {
                        "type": "string",
                        "enum": ["heroic_humanoid", "heroic_caster", "anatomical_skeleton", "digitigrade_beast", "dread_overlord"],
                        "default": "heroic_humanoid"
                    },
                    "height_scale": { "type": "number", "default": 1.0 },
                    "bulk": { "type": "number", "default": 1.0 },
                    "stance_width": { "type": "number", "default": 1.0 },
                    "resolution": { "type": "integer", "minimum": 24, "maximum": 96, "default": 54 },
                    "bake_curvature_vcolor": { "type": "boolean", "default": true },
                    "init_workspace": { "type": "boolean", "default": true, "description": "Initialize live character_workspace with this character's sockets and 'body' subtool." },
                    "character_name": { "type": "string", "default": "character" },
                    "material": { "type": "object", "description": "Optional CharacterMaterialOptions for the base 'body' subtool." },
                    "include_body_subtool": { "type": "boolean", "default": true }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "fit_garment_shell",
            "Extract a form-fitting solidified armor/clothing shell ('extract_shell') or generate a body-contoured draped garment ('drape_panel', 'pleated_robe') fitted directly to the active mesh or a named source subtool in character_workspace.",
            json!({
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["extract_shell", "drape_panel", "pleated_robe"], "default": "extract_shell" },
                    "region": {
                        "type": "string",
                        "enum": ["cuirass", "belt", "hips_skirt", "greaves", "boots", "bracers", "pauldrons", "helm_dome", "custom"],
                        "default": "cuirass"
                    },
                    "source_subtool": { "type": "string", "description": "Source subtool in character_workspace to fit onto (defaults to 'body' or active mesh)." },
                    "subtool_name": { "type": "string", "description": "Optional: add resulting garment directly into character_workspace under this name." },
                    "z_frac": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "abs_x_range": { "type": "array", "items": { "type": "number" }, "minItems": 2, "maxItems": 2 },
                    "side": { "type": "string", "enum": ["all", "front", "back"] },
                    "offset": { "type": "number", "default": 0.018 },
                    "thickness": { "type": "number", "default": 0.022 },
                    "front_ridge": { "type": "number", "default": 0.0 },
                    "bottom_flare": { "type": "number", "default": 0.0 },
                    "top_flare": { "type": "number", "default": 0.0 },
                    "pleats": { "type": "integer", "minimum": 0, "maximum": 32, "default": 6 },
                    "pleat_amp": { "type": "number", "default": 0.018 },
                    "arc_deg": { "type": "number", "default": 85.0 },
                    "planar_front_uv": { "type": "boolean", "default": false },
                    "material": { "type": "object", "description": "Optional CharacterMaterialOptions when storing in character_workspace." },
                    "rigid_bone": { "type": "string" }
                },
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "build_character_part",
            "Build crisp, beveled, stylized hard-surface character parts with exact parametric [0..1] UVs: 'faceted_loft' (multi-ring angular armor, pauldrons, helms, greaves, boots, pleated hexagonal robes, pointed hoods, tattered capes), 'armor_plate' (curved/flat beveled armor plates, chevron chestplates, tassets, knee-cops, shields), 'fur_tuft_cluster' (shingled jagged sculpted wolf-fur mantles & beast manes), or 'stylized_weapon' (crisp faceted swords, warhammers, gnarled staves, diamond crystals, twin-bit greataxes, spiked clubs, lanterns, kite shields). Adds directly into character_workspace when subtool_name is given.",
            json!({
                "type": "object",
                "properties": {
                    "spec": { "type": "object", "description": "CharacterPartSpec tagged by 'kind': 'faceted_loft' | 'armor_plate' | 'fur_tuft_cluster' | 'stylized_weapon'." },
                    "mirror_x": { "type": "boolean", "default": false },
                    "crease_deg": { "type": "number", "default": 24.0 },
                    "subdiv_levels": { "type": "integer", "minimum": 0, "maximum": 2, "default": 0 },
                    "subtool_name": { "type": "string", "description": "Optional: add directly into active character_workspace under this subtool name." },
                    "material": { "type": "object", "description": "Optional CharacterMaterialOptions when storing in character_workspace." },
                    "rigid_bone": { "type": "string", "description": "Optional rigid socket bone name (e.g. 'head', 'hand_r', 'hand_l', 'shoulder_l', 'chest')." }
                },
                "required": ["spec"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "build_sculpt_mesh",
            "Build studio-grade quad-topology stylized character components: 'bone_tube' (parallel-transport bone-aligned loft along any 3D spline with custom cross-sections), 'sculpted_head' (clean anatomical low-poly human head + separate 3D sclera, iris, eyebrows, hair bangs, beard), 'sculpted_hand' (articulated 5-finger hands & armored gauntlets in open/grip/fist/clawed/skeletal poses), 'sculpted_boot' (grounded outward-turned sabatons, wizard boots, skeletal feet, beast paws), 'sculpted_skull' & 'sculpted_skeleton_torso' (crisp faceted skull, teeth, 6-pair spaced ribs, spine & pelvis), and 'sculpted_gnoll_head' (chiseled snarling hyena head + fangs + ears). Adds straight into character_workspace when subtool_name is set.",
            json!({
                "type": "object",
                "properties": {
                    "spec": { "type": "object", "description": "SculptMeshSpec tagged by 'kind'." },
                    "mirror_x": { "type": "boolean", "default": false },
                    "crease_deg": { "type": "number", "default": 26.0 },
                    "subdiv_levels": { "type": "integer", "minimum": 0, "maximum": 2, "default": 0 },
                    "subtool_name": { "type": "string" },
                    "material": { "type": "object" },
                    "rigid_bone": { "type": "string" }
                },
                "required": ["spec"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "build_subd_cage",
            "Blender-grade Catmull-Clark Quad-Cage Subdivision + Mirror-X Weld + Pixar Semi-Sharp Edge Creases + Beveled Solidify Shell. Models genuine curvilinear sculptural fantasy armor, helmets, pauldrons, cuirasses, greaves, gauntlets, boots, capes, shields, and weapons from clean 3D quad control cages — zero stacked cylinder tubes!",
            json!({
                "type": "object",
                "properties": {
                    "vertices": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 } },
                    "quads": { "type": "array", "items": { "type": "array", "items": { "type": "integer" }, "minItems": 4, "maxItems": 4 } },
                    "creased_edges": { "type": "array", "items": { "type": "array", "minItems": 3, "maxItems": 3 } },
                    "mirror_x_weld": { "type": "boolean", "default": false },
                    "subdiv_levels": { "type": "integer", "minimum": 0, "maximum": 3, "default": 2 },
                    "solidify_thickness": { "type": "number", "default": 0.0 },
                    "rim_bevel": { "type": "number", "default": 0.22 },
                    "crease_deg": { "type": "number", "default": 34.0 },
                    "uv_mode": { "type": "string", "enum": ["planar_front", "cylindrical", "box_triplanar", "top_down"], "default": "planar_front" },
                    "uv_scale": { "type": "number", "default": 1.0 },
                    "subtool_name": { "type": "string" },
                    "material": { "type": "object" },
                    "rigid_bone": { "type": "string" }
                },
                "required": ["vertices", "quads"],
                "additionalProperties": false
            }),
            false,
        ),
        tool_def(
            "character_workspace",
            "Manage the live multi-subtool Character Studio workspace: 'init', 'add_current', 'mirror_subtool', 'transform_subtool', 'paint_subtool', 'remove_subtool', 'list', 'bake_character_ao' (cross-subtool raytraced Contact AO + 3D curvature + stylized character PBR maps), 'preview' (native multi-subtool PBR render), and 'export_glb' (static or 15-bone rigid-socket rigged & animated GLB with embedded PBR + emissive textures).",
            json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": [
                            "init",
                            "add_current",
                            "mirror_subtool",
                            "transform_subtool",
                            "sculpt_subtool",
                            "shrinkwrap_subtool",
                            "pose_all_subtools",
                            "paint_subtool",
                            "remove_subtool",
                            "list",
                            "bake_character_ao",
                            "preview",
                            "export_glb"
                        ]
                    },
                    "character_name": { "type": "string" },
                    "subtool_name": { "type": "string" },
                    "source_subtool": { "type": "string" },
                    "material": { "type": "object" },
                    "rigid_bone": { "type": "string" },
                    "translation": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "rotation_deg": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "scale": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "brush": { "type": "string", "enum": ["inflate", "deflate", "grab", "crease", "pinch", "flatten", "smooth"] },
                    "stroke": { "type": "array", "items": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 } },
                    "radius": { "type": "number" },
                    "strength": { "type": "number" },
                    "delta": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "falloff": { "type": "string", "enum": ["smooth", "linear", "sharp", "constant"], "default": "smooth" },
                    "symmetry": { "type": "string", "enum": ["x", "y", "z"] },
                    "target_subtool": { "type": "string" },
                    "offset": { "type": "number" },
                    "bone_rotations_deg": { "type": "object" },
                    "hips_translation": { "type": "array", "items": { "type": "number" }, "minItems": 3, "maxItems": 3 },
                    "ao_rays": { "type": "integer", "minimum": 4, "maximum": 24, "default": 12 },
                    "ao_distance": { "type": "number", "default": 0.32 },
                    "curvature_strength": { "type": "number", "default": 1.0 },
                    "bake_ao_into_albedo": { "type": "boolean", "default": true },
                    "view": { "type": "string", "enum": ["front", "back", "left", "right", "three_quarter", "quad_sheet"], "default": "quad_sheet" },
                    "size": { "type": "integer", "minimum": 128, "maximum": 1024, "default": 512 },
                    "path": { "type": "string" },
                    "rigged": { "type": "boolean", "default": false },
                    "clips": { "type": "array", "items": { "type": "string" }, "default": ["idle", "walk", "attack", "cast"] }
                },
                "required": ["action"],
                "additionalProperties": false
            }),
            false,
        ),
    ]
}

fn load_mesh_into_session(session: &mut Session, mesh: PolyMesh) -> Result<u64> {
    let rev = session.document.revision();
    let req = Request::Apply {
        detail: ResponseDetail::Compact,
        request_id: format!("char_engine_{rev}"),
        expected_revision: rev,
        commands: vec![DocumentCommand::Operation {
            operation: Operation::Game(GameOperation::LoadMesh {
                mesh: Box::new(mesh),
                replace: true,
                allow_self_intersections: true,
            }),
            output_prefix: None,
        }],
    };
    let _res = session
        .execute(req)
        .map_err(crate::mcp::tools::sanitize_mcp_error)?;
    Ok(session.document.revision())
}

fn parse_material_opts(args: &Map<String, Value>) -> Result<CharacterMaterialOptions> {
    if let Some(val) = args.get("material").filter(|v| !v.is_null()) {
        Ok(serde_json::from_value(val.clone())?)
    } else {
        Ok(CharacterMaterialOptions::default())
    }
}

fn default_sockets() -> CharacterSockets {
    CharacterSockets {
        hips: [0.0, 0.0, 0.88],
        spine: [0.0, 0.0, 1.08],
        chest: [0.0, -0.01, 1.29],
        neck: [0.0, 0.0, 1.48],
        head: [0.0, 0.0, 1.69],
        shoulder_l: [0.275, 0.0, 1.36],
        shoulder_r: [-0.275, 0.0, 1.36],
        elbow_l: [0.36, 0.025, 1.10],
        elbow_r: [-0.36, 0.025, 1.10],
        hand_l: [0.37, -0.125, 0.84],
        hand_r: [-0.37, -0.125, 0.84],
        knee_l: [0.17, -0.025, 0.49],
        knee_r: [-0.17, -0.025, 0.49],
        foot_l: [0.18, -0.04, 0.04],
        foot_r: [-0.18, -0.04, 0.04],
    }
}

pub(super) fn call_character_tool(
    session: &mut Session,
    name: &str,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    match name {
        "sculpt_sdf" => call_sculpt_sdf(session, args),
        "build_character_base" => call_build_character_base(session, args),
        "fit_garment_shell" => call_fit_garment_shell(session, args),
        "build_character_part" => call_build_character_part(session, args),
        "build_sculpt_mesh" => call_build_sculpt_mesh(session, args),
        "build_subd_cage" => call_build_subd_cage(session, args),
        "character_workspace" => call_character_workspace(session, args),
        other => Err(format!("unknown character tool {other:?}").into()),
    }
}

fn call_build_subd_cage(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let mut smap = Map::new();
    for k in [
        "vertices",
        "quads",
        "creased_edges",
        "mirror_x_weld",
        "subdiv_levels",
        "solidify_thickness",
        "rim_bevel",
        "crease_deg",
        "uv_mode",
        "uv_scale",
    ] {
        if let Some(v) = args.get(k) {
            smap.insert(k.to_owned(), v.clone());
        }
    }
    let opts: SubdCageOptions = serde_json::from_value(Value::Object(smap))?;
    let mesh = build_subd_cage(&opts)?;
    let vcount = mesh.vertices.len();
    let fcount = mesh.faces.len();

    if let Some(st_name) = optional_str(args, "subtool_name")? {
        let mat_opts = parse_material_opts(args)?;
        let rigid_bone = optional_str(args, "rigid_bone")?.map(str::to_owned);
        let ns = session.asset_token_namespace.clone();
        let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
        let ws = guard.entry(ns).or_insert_with(|| {
            CharacterWorkspace::new("character", CharacterArchetype::HeroicHumanoid, default_sockets())
        });
        ws.upsert_subtool(CharacterSubtool {
            name: st_name.to_owned(),
            mesh,
            material_opts: mat_opts,
            rigid_bone,
            baked_material: None,
            baked_textures: Default::default(),
        });
        return Ok(ToolSuccess::Json(json!({
            "status": "ok",
            "tool": "build_subd_cage",
            "subtool_name": st_name,
            "vertex_count": vcount,
            "face_count": fcount,
            "subtool_count": ws.subtools.len(),
        })));
    }

    let rev = load_mesh_into_session(session, mesh)?;
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "tool": "build_subd_cage",
        "vertex_count": vcount,
        "face_count": fcount,
        "revision": rev,
    })))
}

fn call_build_sculpt_mesh(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let spec_val = args
        .get("spec")
        .ok_or("build_sculpt_mesh requires 'spec'")?;
    let spec: SculptMeshSpec = serde_json::from_value(spec_val.clone())?;
    let mirror_x = optional_bool(args, "mirror_x", false)?;
    let crease_deg = optional_f32(args, "crease_deg")?.unwrap_or(26.0);
    let subdiv_levels = optional_u32(args, "subdiv_levels")?.unwrap_or(0).min(2);
    let mesh = build_sculpt_mesh(&SculptMeshOptions {
        spec,
        mirror_x,
        crease_deg,
        subdiv_levels,
        material: 0,
    })?;
    let vcount = mesh.vertices.len();
    let fcount = mesh.faces.len();

    if let Some(st_name) = optional_str(args, "subtool_name")? {
        let mat_opts = parse_material_opts(args)?;
        let rigid_bone = optional_str(args, "rigid_bone")?.map(str::to_owned);
        let ns = session.asset_token_namespace.clone();
        let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
        let ws = guard.entry(ns).or_insert_with(|| {
            CharacterWorkspace::new("character", CharacterArchetype::HeroicHumanoid, default_sockets())
        });
        ws.upsert_subtool(CharacterSubtool {
            name: st_name.to_owned(),
            mesh,
            material_opts: mat_opts,
            rigid_bone,
            baked_material: None,
            baked_textures: Default::default(),
        });
        return Ok(ToolSuccess::Json(json!({
            "status": "ok",
            "tool": "build_sculpt_mesh",
            "subtool_name": st_name,
            "vertex_count": vcount,
            "face_count": fcount,
            "subtool_count": ws.subtools.len(),
        })));
    }

    let rev = load_mesh_into_session(session, mesh)?;
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "tool": "build_sculpt_mesh",
        "vertex_count": vcount,
        "face_count": fcount,
        "revision": rev,
    })))
}

fn call_build_character_part(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let spec_val = args
        .get("spec")
        .ok_or("build_character_part requires 'spec'")?;
    let spec: CharacterPartSpec = serde_json::from_value(spec_val.clone())?;
    let mirror_x = optional_bool(args, "mirror_x", false)?;
    let crease_deg = optional_f32(args, "crease_deg")?.unwrap_or(24.0);
    let subdiv_levels = optional_u32(args, "subdiv_levels")?.unwrap_or(0).min(2);
    let mesh = build_character_part(&CharacterPartOptions {
        spec,
        mirror_x,
        crease_deg,
        subdiv_levels,
        material: 0,
    })?;
    let vcount = mesh.vertices.len();
    let fcount = mesh.faces.len();

    if let Some(st_name) = optional_str(args, "subtool_name")? {
        let mat_opts = parse_material_opts(args)?;
        let rigid_bone = optional_str(args, "rigid_bone")?.map(str::to_owned);
        let ns = session.asset_token_namespace.clone();
        let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
        let ws = guard.entry(ns).or_insert_with(|| {
            CharacterWorkspace::new("character", CharacterArchetype::HeroicHumanoid, default_sockets())
        });
        ws.upsert_subtool(CharacterSubtool {
            name: st_name.to_owned(),
            mesh,
            material_opts: mat_opts,
            rigid_bone,
            baked_material: None,
            baked_textures: Default::default(),
        });
        return Ok(ToolSuccess::Json(json!({
            "status": "ok",
            "tool": "build_character_part",
            "subtool_name": st_name,
            "vertex_count": vcount,
            "face_count": fcount,
            "subtool_count": ws.subtools.len(),
        })));
    }

    let rev = load_mesh_into_session(session, mesh)?;
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "tool": "build_character_part",
        "vertex_count": vcount,
        "face_count": fcount,
        "revision": rev,
    })))
}

fn call_sculpt_sdf(session: &mut Session, args: &Map<String, Value>) -> Result<ToolSuccess> {
    let mut sdf_map = Map::new();
    for k in [
        "nodes",
        "resolution",
        "taubin_iterations",
        "surface_project_steps",
        "auto_smooth_deg",
        "uv_mode",
        "uv_scale",
        "bounds_min",
        "bounds_max",
        "bake_curvature_vcolor",
    ] {
        if let Some(v) = args.get(k) {
            sdf_map.insert(k.to_owned(), v.clone());
        }
    }
    let opts: SdfSculptOptions = serde_json::from_value(Value::Object(sdf_map))?;
    let out = build_sdf_sculpt(&opts)?;

    if let Some(subtool_name) = optional_str(args, "subtool_name")? {
        let mat_opts = parse_material_opts(args)?;
        let rigid_bone = optional_str(args, "rigid_bone")?.map(str::to_owned);
        let ns = session.asset_token_namespace.clone();
        let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
        let ws = guard.entry(ns).or_insert_with(|| {
            CharacterWorkspace::new("character", CharacterArchetype::HeroicHumanoid, default_sockets())
        });
        ws.upsert_subtool(CharacterSubtool {
            name: subtool_name.to_owned(),
            mesh: out.mesh,
            material_opts: mat_opts,
            rigid_bone,
            baked_material: None,
            baked_textures: Default::default(),
        });
        return Ok(ToolSuccess::Json(json!({
            "status": "ok",
            "subtool_name": subtool_name,
            "subtool_count": ws.subtools.len(),
            "vertex_count": out.vertex_count,
            "face_count": out.face_count,
            "grid_dims": out.grid_dims,
            "voxel_size": out.voxel_size,
            "bounds_min": out.bounds_min,
            "bounds_max": out.bounds_max,
        })));
    }

    let rev = load_mesh_into_session(session, out.mesh)?;
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "revision": rev,
        "vertex_count": out.vertex_count,
        "face_count": out.face_count,
        "grid_dims": out.grid_dims,
        "voxel_size": out.voxel_size,
        "bounds_min": out.bounds_min,
        "bounds_max": out.bounds_max,
    })))
}

fn call_build_character_base(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let mut base_map = Map::new();
    for k in [
        "archetype",
        "height_scale",
        "bulk",
        "stance_width",
        "resolution",
        "bake_curvature_vcolor",
    ] {
        if let Some(v) = args.get(k) {
            base_map.insert(k.to_owned(), v.clone());
        }
    }
    let opts: CharacterBaseOptions = serde_json::from_value(Value::Object(base_map))?;
    let out = build_character_base(&opts)?;
    let init_ws = optional_bool(args, "init_workspace", true)?;
    let include_body = optional_bool(args, "include_body_subtool", true)?;
    let char_name = optional_str(args, "character_name")?.unwrap_or("character");
    let mat_opts = parse_material_opts(args)?;

    let vcount = out.mesh.vertices.len();
    let fcount = out.mesh.faces.len();

    if init_ws {
        let mut ws = CharacterWorkspace::new(char_name, out.archetype, out.sockets.clone());
        if include_body {
            ws.upsert_subtool(CharacterSubtool {
                name: "body".into(),
                mesh: out.mesh.clone(),
                material_opts: mat_opts,
                rigid_bone: None,
                baked_material: None,
                baked_textures: Default::default(),
            });
        }
        let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
        guard.insert(session.asset_token_namespace.clone(), ws);
    }

    let rev = if init_ws {
        session.document.revision()
    } else {
        load_mesh_into_session(session, out.mesh)?
    };
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "revision": rev,
        "character_name": char_name,
        "archetype": out.archetype,
        "vertex_count": vcount,
        "face_count": fcount,
        "bounds_min": out.bounds_min,
        "bounds_max": out.bounds_max,
        "sockets": out.sockets,
        "workspace_initialized": init_ws,
    })))
}

fn call_fit_garment_shell(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let mut gmap = Map::new();
    for k in [
        "kind",
        "region",
        "z_frac",
        "abs_x_range",
        "side",
        "offset",
        "thickness",
        "front_ridge",
        "bottom_flare",
        "top_flare",
        "pleats",
        "pleat_amp",
        "arc_deg",
        "planar_front_uv",
    ] {
        if let Some(v) = args.get(k) {
            gmap.insert(k.to_owned(), v.clone());
        }
    }
    let opts: GarmentShellOptions = serde_json::from_value(Value::Object(gmap))?;
    let source_name = optional_str(args, "source_subtool")?;
    let ns = session.asset_token_namespace.clone();

    let source_mesh: PolyMesh = {
        let guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ws) = guard.get(&ns) {
            let target_key = source_name.unwrap_or("body");
            if let Some(st) = ws.get_subtool(target_key) {
                st.mesh.clone()
            } else {
                session.document.mesh().clone()
            }
        } else {
            session.document.mesh().clone()
        }
    };

    let garment = fit_garment_shell(&source_mesh, &opts)?;
    let vcount = garment.vertices.len();
    let fcount = garment.faces.len();

    if let Some(subtool_name) = optional_str(args, "subtool_name")? {
        let mat_opts = parse_material_opts(args)?;
        let rigid_bone = optional_str(args, "rigid_bone")?.map(str::to_owned);
        let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
        let ws = guard.entry(ns).or_insert_with(|| {
            CharacterWorkspace::new("character", CharacterArchetype::HeroicHumanoid, default_sockets())
        });
        ws.upsert_subtool(CharacterSubtool {
            name: subtool_name.to_owned(),
            mesh: garment,
            material_opts: mat_opts,
            rigid_bone,
            baked_material: None,
            baked_textures: Default::default(),
        });
        return Ok(ToolSuccess::Json(json!({
            "status": "ok",
            "subtool_name": subtool_name,
            "subtool_count": ws.subtools.len(),
            "vertex_count": vcount,
            "face_count": fcount,
        })));
    }

    let rev = load_mesh_into_session(session, garment)?;
    Ok(ToolSuccess::Json(json!({
        "status": "ok",
        "revision": rev,
        "vertex_count": vcount,
        "face_count": fcount,
    })))
}

fn call_character_workspace(
    session: &mut Session,
    args: &Map<String, Value>,
) -> Result<ToolSuccess> {
    let action = require_str(args, "action")?;
    let ns = session.asset_token_namespace.clone();

    match action {
        "init" => {
            let cname = optional_str(args, "character_name")?.unwrap_or("character");
            let ws = CharacterWorkspace::new(cname, CharacterArchetype::HeroicHumanoid, default_sockets());
            workspaces().lock().unwrap_or_else(|e| e.into_inner()).insert(ns, ws);
            Ok(ToolSuccess::Json(json!({"status": "ok", "action": "init", "character_name": cname})))
        }
        "add_current" => {
            let st_name = require_str(args, "subtool_name")?;
            let mat_opts = parse_material_opts(args)?;
            let rigid_bone = optional_str(args, "rigid_bone")?.map(str::to_owned);
            let mesh = session.document.mesh().clone();
            if mesh.faces.is_empty() {
                return Err("character_workspace(add_current) requires a non-empty active mesh".into());
            }
            let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.entry(ns).or_insert_with(|| {
                CharacterWorkspace::new("character", CharacterArchetype::HeroicHumanoid, default_sockets())
            });
            let vcount = mesh.vertices.len();
            let fcount = mesh.faces.len();
            ws.upsert_subtool(CharacterSubtool {
                name: st_name.to_owned(),
                mesh,
                material_opts: mat_opts,
                rigid_bone,
                baked_material: None,
                baked_textures: Default::default(),
            });
            Ok(ToolSuccess::Json(json!({
                "status": "ok",
                "action": "add_current",
                "subtool_name": st_name,
                "vertex_count": vcount,
                "face_count": fcount,
                "subtool_count": ws.subtools.len(),
            })))
        }
        "mirror_subtool" => {
            let src = require_str(args, "source_subtool")?;
            let dst = require_str(args, "subtool_name")?;
            let rigid_bone = optional_str(args, "rigid_bone")?.map(str::to_owned);
            let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
            ws.mirror_subtool(src, dst, rigid_bone)?;
            Ok(ToolSuccess::Json(json!({
                "status": "ok",
                "action": "mirror_subtool",
                "source_subtool": src,
                "subtool_name": dst,
                "subtool_count": ws.subtools.len(),
            })))
        }
        "transform_subtool" => {
            let st_name = require_str(args, "subtool_name")?;
            let tr = parse_opt_vec3(args, "translation", [0.0; 3])?;
            let rot = parse_opt_vec3(args, "rotation_deg", [0.0; 3])?;
            let sc = parse_opt_vec3(args, "scale", [1.0; 3])?;
            let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
            ws.transform_subtool(st_name, tr, rot, sc)?;
            Ok(ToolSuccess::Json(json!({"status": "ok", "action": "transform_subtool", "subtool_name": st_name})))
        }
        "sculpt_subtool" => {
            let st_name = require_str(args, "subtool_name")?;
            let brush: SculptBrushKind = serde_json::from_value(
                args.get("brush")
                    .cloned()
                    .ok_or("sculpt_subtool requires 'brush'")?,
            )?;
            let stroke: Vec<[f32; 3]> = serde_json::from_value(
                args.get("stroke")
                    .cloned()
                    .ok_or("sculpt_subtool requires 'stroke'")?,
            )?;
            let radius = optional_f32(args, "radius")?.unwrap_or(0.08);
            let strength = optional_f32(args, "strength")?.unwrap_or(0.45);
            let delta: Option<[f32; 3]> = match args.get("delta") {
                Some(v) if !v.is_null() => Some(serde_json::from_value(v.clone())?),
                _ => None,
            };
            let falloff: SculptFalloff = match args.get("falloff") {
                Some(v) if !v.is_null() => serde_json::from_value(v.clone())?,
                _ => SculptFalloff::Smooth,
            };
            let symmetry: Option<SculptSymmetry> = match args.get("symmetry") {
                Some(v) if !v.is_null() => Some(serde_json::from_value(v.clone())?),
                _ => None,
            };
            let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
            ws.sculpt_subtool(st_name, brush, &stroke, radius, strength, delta, falloff, symmetry)?;
            Ok(ToolSuccess::Json(json!({
                "status": "ok",
                "action": "sculpt_subtool",
                "subtool_name": st_name,
                "brush": brush,
            })))
        }
        "shrinkwrap_subtool" => {
            let st_name = require_str(args, "subtool_name")?;
            let target = require_str(args, "target_subtool")?;
            let offset = optional_f32(args, "offset")?.unwrap_or(0.012);
            let strength = optional_f32(args, "strength")?.unwrap_or(1.0);
            let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
            ws.shrinkwrap_subtool(st_name, target, offset, strength)?;
            Ok(ToolSuccess::Json(json!({
                "status": "ok",
                "action": "shrinkwrap_subtool",
                "subtool_name": st_name,
                "target_subtool": target,
            })))
        }
        "pose_all_subtools" => {
            let rot_map: std::collections::HashMap<String, [f32; 3]> = match args.get("bone_rotations_deg") {
                Some(v) if !v.is_null() => serde_json::from_value(v.clone())?,
                _ => std::collections::HashMap::new(),
            };
            let hips_t = parse_opt_vec3(args, "hips_translation", [0.0; 3])?;
            let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
            ws.pose_all_subtools(&rot_map, hips_t)?;
            Ok(ToolSuccess::Json(json!({
                "status": "ok",
                "action": "pose_all_subtools",
                "posed_bones": rot_map.len(),
            })))
        }
        "paint_subtool" => {
            let st_name = require_str(args, "subtool_name")?;
            let mat_opts = parse_material_opts(args)?;
            let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
            let st = ws
                .get_subtool_mut(st_name)
                .ok_or_else(|| format!("subtool {st_name:?} not found"))?;
            st.material_opts = mat_opts;
            Ok(ToolSuccess::Json(json!({"status": "ok", "action": "paint_subtool", "subtool_name": st_name})))
        }
        "remove_subtool" => {
            let st_name = require_str(args, "subtool_name")?;
            let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
            let removed = ws.remove_subtool(st_name);
            Ok(ToolSuccess::Json(json!({"status": "ok", "action": "remove_subtool", "removed": removed, "subtool_count": ws.subtools.len()})))
        }
        "list" => {
            let guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.get(&ns).ok_or("no active character_workspace")?;
            let items: Vec<Value> = ws
                .subtools
                .iter()
                .map(|s| {
                    json!({
                        "name": s.name,
                        "vertices": s.mesh.vertices.len(),
                        "faces": s.mesh.faces.len(),
                        "style": s.material_opts.style,
                        "rigid_bone": s.rigid_bone,
                    })
                })
                .collect();
            Ok(ToolSuccess::Json(json!({
                "status": "ok",
                "character_name": ws.name,
                "archetype": ws.archetype,
                "baked": ws.baked,
                "subtools": items,
                "sockets": ws.sockets,
            })))
        }
        "bake_character_ao" => {
            let ao_rays = optional_u32(args, "ao_rays")?.unwrap_or(12);
            let ao_distance = optional_f32(args, "ao_distance")?.unwrap_or(0.32);
            let curv = optional_f32(args, "curvature_strength")?.unwrap_or(1.0);
            let bake_albedo = optional_bool(args, "bake_ao_into_albedo", true)?;
            let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
            let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
            ws.bake_all_materials(ao_rays, ao_distance, curv, bake_albedo)?;
            Ok(ToolSuccess::Json(json!({
                "status": "ok",
                "action": "bake_character_ao",
                "subtool_count": ws.subtools.len(),
                "ao_rays": ao_rays,
                "bake_ao_into_albedo": bake_albedo,
            })))
        }
        "preview" => {
            let view_str = optional_str(args, "view")?.unwrap_or("quad_sheet");
            let view = CameraView::parse(view_str)?;
            let size = optional_u32(args, "size")?.unwrap_or(512).clamp(128, 1024);
            let merged = {
                let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
                let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
                ws.merge_for_export()?
            };
            let opts = RenderOptions {
                view,
                size,
                shading: ShadingMode::Material,
                pbr_materials: &merged.materials,
                embedded_textures: &merged.embedded,
                aa: true,
                ao: true,
                perspective: true,
                annotate: true,
                ..Default::default()
            };
            let rendered = render_png(&merged.mesh, &opts)?;
            let saved_path = if let Some(p) = optional_str(args, "path")? {
                if let Some(parent) = Path::new(p).parent() {
                    if !parent.as_os_str().is_empty() {
                        std::fs::create_dir_all(parent)?;
                    }
                }
                std::fs::write(p, &rendered.png_bytes)?;
                Some(p.to_owned())
            } else {
                None
            };
            Ok(ToolSuccess::ImageAndText {
                png_base64: STANDARD.encode(&rendered.png_bytes),
                metadata: json!({
                    "status": "ok",
                    "action": "preview",
                    "view": rendered.view,
                    "width": rendered.width,
                    "height": rendered.height,
                    "triangles": rendered.triangle_count,
                    "vertices": rendered.vertex_count,
                    "materials": merged.materials.len(),
                    "path": saved_path,
                }),
            })
        }
        "export_glb" => {
            let path = require_str(args, "path")?.trim();
            let rigged = optional_bool(args, "rigged", false)?;
            let clips: Vec<String> = match args.get("clips") {
                Some(Value::Array(arr)) => arr
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect(),
                _ => vec!["idle".into(), "walk".into(), "attack".into(), "cast".into()],
            };
            let (bytes, vcount, fcount, mcount) = {
                let mut guard = workspaces().lock().unwrap_or_else(|e| e.into_inner());
                let ws = guard.get_mut(&ns).ok_or("no active character_workspace")?;
                ws.export_glb(rigged, &clips)?
            };
            if let Some(parent) = Path::new(path).parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent)?;
                }
            }
            super::super::tools::write_bytes_atomic(Path::new(path), &bytes)?;
            Ok(ToolSuccess::Json(json!({
                "status": "ok",
                "action": "export_glb",
                "path": path,
                "byte_length": bytes.len(),
                "rigged": rigged,
                "clips": if rigged { clips } else { Vec::new() },
                "vertex_count": vcount,
                "face_count": fcount,
                "material_count": mcount,
            })))
        }
        other => Err(format!("unknown character_workspace action {other:?}").into()),
    }
}

fn parse_opt_vec3(args: &Map<String, Value>, key: &str, default: [f32; 3]) -> Result<[f32; 3]> {
    if let Some(v) = args.get(key).filter(|v| !v.is_null()) {
        let arr = v
            .as_array()
            .ok_or_else(|| format!("{key:?} must be [x, y, z]"))?;
        if arr.len() != 3 {
            return Err(format!("{key:?} must have 3 elements").into());
        }
        Ok([
            arr[0].as_f64().ok_or("non-number")? as f32,
            arr[1].as_f64().ok_or("non-number")? as f32,
            arr[2].as_f64().ok_or("non-number")? as f32,
        ])
    } else {
        Ok(default)
    }
}
