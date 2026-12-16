//! Bounded discovery and observation for controllers; no implicit mutation or retry.
use crate::{Result, character, protocol::Request};
use mesh_document::{Content, Document, EntityRef, SelectionOperation, program::Target};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, sync::OnceLock};

const TASK_NAMES: &[&str] = &[
    "box",
    "shell_cavity",
    "profile_with_holes",
    "through_cut",
    "editable_program",
    "triangulated_obj_export",
    "reduce_mesh",
];

/// Small task routes publish exact next discovery requests, never guessed envelopes.
pub fn task_catalog() -> Value {
    json!({"command":"describe_task","tasks":TASK_NAMES,"scope":"ordinary modeling; read-only routing; geometry guards still apply"})
}

pub fn task_for_alias(name: &str) -> Option<&'static str> {
    match name {
        "reduce_mesh" => Some("reduce_mesh"),
        "box" | "cube" | "create_box" => Some("box"),
        "shell" | "cavity" | "hollow" | "shell_cavity" => Some("shell_cavity"),
        "profile" | "profile_solid" | "profile_with_holes" | "holes" => Some("profile_with_holes"),
        "through_cut" | "through_hole" | "cut_through" => Some("through_cut"),
        "program" | "set_program" | "define_program" | "editable_program" => {
            Some("editable_program")
        }
        "obj" | "export" | "export_obj" | "triangulated_obj" | "triangulated_obj_export" => {
            Some("triangulated_obj_export")
        }
        _ => None,
    }
}

/// Enrich typed lookup failures without suggesting a mutating automatic retry.
pub fn add_task_lookup_guidance(diagnostic: &mut Value, alias: &str) {
    if let Some(task) = task_for_alias(alias) {
        diagnostic["next_request"] = json!({"command":"describe_task","task":task});
        if matches!(task, "box" | "editable_program" | "profile_with_holes") {
            let description = describe_task(task).expect("known construction task");
            diagnostic["example_request"] = description["example_request"].clone();
            diagnostic["example_request_usage"] = description["example_request_usage"].clone();
        }
    }
}

/// Bounded hints against the advertised task names, never executable command aliases.
fn unique_task_token_match(name: &str) -> Option<(&'static str, Vec<String>)> {
    if name.len() > 128 || !name.is_ascii() {
        return None;
    }
    let query: BTreeSet<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let mut best = None;
    let mut best_score = 0;
    let mut tied = false;
    // Canonical advertised names only: task aliases are handled by the existing route.
    for &task in TASK_NAMES {
        // Reduction needs explicit intent/context, not a generic match on mesh.
        if task == "reduce_mesh" {
            continue;
        }
        let matched: Vec<String> = task
            .split('_')
            .filter(|token| *token != "with" && query.contains(*token))
            .map(str::to_owned)
            .collect();
        let score = matched.len();
        if score > best_score {
            best = Some((task, matched));
            best_score = score;
            tied = false;
        } else if score > 0 && score == best_score {
            tied = true;
        }
    }
    if tied { None } else { best }
}

/// Add ordinary task discovery without changing exact lookup or mutation semantics.
pub fn add_command_lookup_guidance(diagnostic: &mut Value, name: &str) {
    if name == "asset_set_parameters" {
        diagnostic["parameter_routes"] = json!({
            "read_only":true,"ambiguous":true,
            "usage":"This spelling remains rejected. Choose the existing owner of the controls; these are read-only discovery routes, not executable aliases or automatic retries.",
            "routes":[
                {"intent":"original ordinary part-program controls","outer_context":"asset_apply.commands, asset_preview.commands or asset_prepare.commands contains edit_part; edit_part.commands contains ordinary set_parameters","next_requests":[
                    {"command":"describe_command","command_name":"edit_part","scope":"asset_transaction","detail":"compact"},
                    {"command":"describe_command","command_name":"set_parameters","scope":"transaction","detail":"compact"}]},
                {"intent":"controls in an existing asset parametric definition","outer_context":"asset_apply.commands, asset_preview.commands or asset_prepare.commands contains set_asset_parameters; requires an existing asset parametric definition","next_requests":[
                    {"command":"describe_command","command_name":"set_asset_parameters","scope":"asset_transaction","detail":"compact"}]}
            ]
        });
    }
    add_task_lookup_guidance(diagnostic, name);
    if name.starts_with("precise_") || name.starts_with("asset_") {
        return;
    }
    diagnostic["task_discovery"] = task_catalog();
    if diagnostic.get("next_request").is_none()
        && let Some((task, matched)) = unique_task_token_match(name)
    {
        diagnostic["next_request"] = json!({"command":"describe_task","task":task});
        diagnostic["task_suggestion"] = json!({"task":task,"matched_tokens":matched,"read_only":true,"match_kind":"canonical_task_tokens","usage":"Read-only task discovery suggestion, not a command alias, translation or automatic retry."});
    }
}

/// Read-only recovery for a bounded, explicit reduction vocabulary. These are
/// intent hints, never aliases accepted by command or operation execution.
pub fn add_reduction_lookup_guidance(diagnostic: &mut Value, name: &str) {
    if name.len() > 128
        || !name.is_ascii()
        || name.starts_with("precise_")
        || name.starts_with("asset_")
    {
        return;
    }
    let tokens: BTreeSet<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let has = |s: &str| tokens.contains(s);
    let bare_simplify = tokens.len() == 1 && has("simplify");
    let path = name == "derive_path"
        || (has("simplify")
            && has("path")
            && tokens
                .iter()
                .all(|t| matches!(t.as_str(), "simplify" | "path")));
    let mesh = tokens.iter().any(|t| {
        matches!(
            t.as_str(),
            "reduce" | "reduction" | "decimate" | "decimation" | "lod" | "lods"
        )
    }) || (has("simplify") && has("mesh"));
    let mesh = mesh
        && tokens.iter().all(|t| {
            matches!(
                t.as_str(),
                "reduce"
                    | "reduction"
                    | "decimate"
                    | "decimation"
                    | "lod"
                    | "lods"
                    | "mesh"
                    | "triangle"
                    | "triangles"
                    | "budget"
                    | "derive"
                    | "inspect"
                    | "generate"
                    | "level"
                    | "levels"
                    | "simplify"
                    | "qem"
            )
        });
    let mut hints = Vec::new();
    if mesh || bare_simplify {
        hints.push(json!({"intent":"triangle_budget_reduction","scope":"ordinary_mesh_derivation","read_only":true,"next_request":{"command":"describe_task","task":"reduce_mesh"},"usage":"Read-only discovery, not a translation or automatic retry of the rejected name."}));
    }
    if path || bare_simplify {
        hints.push(json!({"intent":"sampled_path_edit","scope":"ordinary_program_action","read_only":true,"next_request":{"command":"describe_operation","operation":"derive_path","detail":"compact"},"usage":"derive_path is a program action; its simplify edit references an earlier named open path, not a triangle reducer."}));
    }
    if hints.is_empty() {
        return;
    }
    let existing_suggestions = diagnostic["suggestions"]
        .as_array()
        .is_some_and(|v| !v.is_empty());
    if hints.len() == 1 && diagnostic.get("next_request").is_none() && !existing_suggestions {
        diagnostic["next_request"] = hints[0]["next_request"].clone();
    }
    if bare_simplify {
        diagnostic["ambiguity"] = json!(
            "simplify can mean triangle-budget mesh reduction or a named sampled-path edit; choose the intended scope from recovery_hints."
        );
    }
    diagnostic["recovery_hints"] = json!(hints);
}

pub fn describe_task(task: &str) -> Result<Value> {
    let task = task_for_alias(task).ok_or("unknown task; use capabilities.task_discovery.tasks")?;
    let (notes, requests, guide) = match task {
        "box" => (
            "Direct boxes are nested primitive operations: kind=primitive, parameters={kind:box,size:[x,y,z]}. Editable boxes use a program action kind=box with size Scalar values. These envelopes differ.",
            json!([{"command":"describe_operation","operation":"primitive"},{"command":"describe_task","task":"editable_program"}]),
            "docs/modeling-foundation.md",
        ),
        "shell_cavity" => (
            "For a new open-top cavity, construct an isolated profile then profile_hollow with stations, wall and floor (floor=0 gives a through sleeve). shell_finish thickens complete open sheets; it does not hollow an existing closed box. Choose the input topology first.",
            json!([{"command":"describe_task","task":"profile_with_holes"},{"command":"describe_operation","operation":"profile_hollow"},{"command":"describe_operation","operation":"shell_finish"}]),
            "docs/profile-solid-construction.md",
        ),
        "profile_with_holes" => (
            "Direct profiles use primitive.parameters kind=profile with profile.outer and named profile.holes. Program profile actions use outer and holes directly. Loops must be disjoint and strictly contained. extrude_profile makes closed thickness while preserving openings; use named cap/wall outputs.",
            json!([{"command":"describe_operation","operation":"primitive"},{"command":"describe_operation","operation":"extrude_profile"},{"command":"describe_task","task":"editable_program"}]),
            "docs/profiles-and-holes.md",
        ),
        "through_cut" => (
            "profile_pocket cuts an existing closed oriented solid. Through termination requires an explicit paired exit face, not a guessed depth. Direct exit_face IDs differ from count-checked program exit targets. Discover the program_edit form and resolve entrance and exit at the current revision.",
            json!([{"command":"describe_operation","operation":"profile_pocket"},{"command":"describe_command","command_name":"resolve_target"},{"command":"describe_command","command_name":"prepare"}]),
            "docs/profile-pockets.md",
        ),
        "editable_program" => (
            "Define a program inside apply/prepare commands using command=define_program. Named steps contain typed program actions; edits need count-checked targets. Set named scalar parameters with command=set_parameters. A live program rejects direct modeling edits; save native state to retain editability.",
            json!([{"command":"describe_command","command_name":"define_program","scope":"transaction","detail":"compact"},{"command":"describe_command","command_name":"set_parameters","scope":"transaction","detail":"compact"},{"command":"describe_command","command_name":"prepare","detail":"compact"},{"command":"describe_command","command_name":"apply","detail":"compact"},{"command":"describe_command","command_name":"save","detail":"compact"}]),
            "docs/parameterized-modeling.md",
        ),
        "reduce_mesh" => (
            "Triangle-budget reduction is a read-only ordinary JSONL derivation, not a direct modeling operation. Inspect feasibility with the same method and optional original-cluster displacement max_error; a necessary lower bound or failed attempt is not a reachability proof. generate_lods returns independently derived meshes without replacing the document. Keep target reachability, displacement, topology/attributes and sampled quality outcomes separate; do not relax caller constraints.",
            json!([{"command":"describe_command","command_name":"inspect_lod_feasibility","scope":"top_level","detail":"compact"},{"command":"describe_command","command_name":"generate_lods","scope":"top_level","detail":"compact"}]),
            "docs/lod-diagnostics.md",
        ),
        "triangulated_obj_export" => (
            "Discover export_obj and explicitly choose its triangulated option for triangle-only OBJ. Default export preserves logical polygon boundaries. Create the parent directory first; export is a snapshot and native save retains editable construction.",
            json!([{"command":"describe_command","command_name":"export_obj"},{"command":"describe_command","command_name":"save"}]),
            "docs/modeling-foundation.md",
        ),
        _ => unreachable!(),
    };
    let mut response = json!({"schema_version":1,"task":task,"requires_ordinary_session":true,"read_only":true,"guidance":notes,"next_requests":requests,"guide":guide,"schema_validity":"syntax does not establish geometric validity; preserve bounds, attributes and named output roles"});
    if task == "reduce_mesh" {
        response["example_requests"] = json!([
            {"command":"inspect_lod_feasibility","targets":[60,40],"method":"qem","max_error":0.01},
            {"command":"generate_lods","targets":[60,40],"max_error":0.01,"options":{"method":"qem"}}
        ]);
        response["example_requirements"] = json!(
            "Requires an existing valid ordinary mesh. Adapt targets, original-cluster displacement budget and explicit quality/attribute policies to the intended asset; these examples do not establish acceptance."
        );
    }
    if task == "box" {
        response["example_request"] = json!({"command":"apply","request_id":"box-example","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[4,3,2]}}}]});
        response["example_usage"] = json!(
            "Fresh ordinary session example; use the current expected_revision and a new request_id for a new edit."
        );
    }
    if task == "editable_program" {
        response["example_document_commands"] = json!([
            {"command":"define_program","program":{"version":1,"parameters":{"width":{"value":4.0,"min":1.0,"max":10.0}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},3.0,2.0]}}]}},
            {"command":"set_parameters","values":{"width":5.0}}
        ]);
        response["example_usage"] = json!(
            "Submit each document command in its own apply/prepare transaction at the current expected_revision. Example defines a box from the current immutable mesh base."
        );
    }
    if task == "profile_with_holes" {
        response["example_program_steps"] = json!([
            {"name":"sketch","action":{"kind":"profile","outer":{"kind":"rectangle","center":[0,0],"size":[6,4]},"holes":[{"name":"mount","shape":{"kind":"circle","center":[0,0],"radius":0.5,"segments":16}}]}},
            {"name":"solid","action":{"kind":"edit","target":{"source":{"kind":"output","step":"sketch","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"extrude_profile","height":1.0}}}
        ]);
        response["example_usage"] = json!(
            "Steps belong in define_program.program.steps. The profile action is differently named from primitive; a null same-named program_action in describe_operation does not rule out this typed profile action."
        );
    }
    // Reuse the typed examples above while supplying a complete JSONL envelope.
    if task == "editable_program" || task == "profile_with_holes" {
        let command = if task == "editable_program" {
            response["example_document_commands"][0].clone()
        } else {
            json!({"command":"define_program","program":{"version":1,"parameters":{},"steps":response["example_program_steps"]}})
        };
        response["example_request"] = json!({"command":"apply","request_id":format!("{task}-example"),"expected_revision":0,"commands":[command]});
    }
    if matches!(task, "box" | "editable_program" | "profile_with_holes") {
        response["example_request_usage"] = json!(
            "Executable example for a fresh ordinary session at revision 0. Applying it creates example geometry; it is not an automatic retry or a translation of the rejected request. Inspect and adapt the geometry, request_id and expected_revision for the intended edit."
        );
    }
    if task == "triangulated_obj_export" {
        response["example_request"] = json!({"command":"export_obj","path":"artifacts/local/my-model/model.obj","triangulated":true,"units":"metres","metres_per_model_unit":0.001});
        response["units"] = json!(
            "Default units=model and scale=1 preserve coordinates; explicit metres requires positive finite metres_per_model_unit. Example assumes one model unit is one millimetre; choose the authored scale."
        );
    }
    Ok(response)
}

pub fn detail_limit() -> usize {
    64
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PreflightRequest {
    Direct {
        operation: mesh_model::Operation,
    },
    Target {
        target: Target,
        operation: SelectionOperation,
    },
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Overlay {
    pub label: String,
    pub target: Target,
    /// Red/orange offending region, cyan target, or green pins.
    pub role: OverlayRole,
}
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum OverlayRole {
    Target,
    Pins,
    Offending,
}

pub fn preflight(document: &Document, request: PreflightRequest) -> Result<Value> {
    let operation = match request {
        PreflightRequest::Direct { operation } => operation,
        PreflightRequest::Target { target, operation } => {
            document.resolve_target_operation(&target, &operation)?
        }
    };
    Ok(
        json!({"document_id":document.id(),"revision":document.revision(),"report":mesh_model::diagnostics::preflight(document.mesh(),&operation)}),
    )
}
pub fn region(
    content: &Content,
    target: &Target,
    limit: usize,
    document: &str,
    revision: u64,
    scope: &str,
) -> Result<Value> {
    if limit > 256 {
        return Err("detail_limit must be <=256".into());
    }
    let selected = mesh_document::targets::resolve(content, target)?;
    let mut vertices = BTreeSet::new();
    let mut faces = BTreeSet::new();
    let mut edges = BTreeSet::new();
    for e in &selected.entities {
        match e {
            EntityRef::Vertex(v) => {
                vertices.insert(*v);
            }
            EntityRef::Edge(e) => {
                edges.insert(*e);
                vertices.extend(content.mesh.edges[e].vertices);
            }
            EntityRef::Face(f) => {
                faces.insert(*f);
                vertices.extend(&content.mesh.faces[f].vertices);
            }
        }
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in &vertices {
        for k in 0..3 {
            let p = f64::from(content.mesh.vertices[v][k]);
            lo[k] = lo[k].min(p);
            hi[k] = hi[k].max(p);
        }
    }
    let bounds = if vertices.is_empty() {
        Value::Null
    } else {
        json!({"min":lo,"max":hi})
    };
    Ok(
        json!({"document_id":document,"revision":revision,"entity_scope":scope,"target":target,"count":selected.entities.len(),"entities":selected.entities.iter().take(limit).collect::<Vec<_>>(),"details_truncated":selected.entities.len()>limit,"selected_faces":faces.len(),"selected_edges":edges.len(),"covered_vertices":vertices.len(),"bounds":bounds,"mesh_downloaded":false}),
    )
}
pub fn overlays(content: &Content, overlays: &[Overlay]) -> Result<Value> {
    if overlays.len() > 16 {
        return Err("at most 16 overlays".into());
    }
    let mut result = vec![];
    let mut count = 0;
    for overlay in overlays {
        if overlay.label.is_empty() || overlay.label.len() > 128 {
            return Err("overlay label requires 1..128 bytes".into());
        }
        let selection = mesh_document::targets::resolve(content, &overlay.target)?;
        count += selection.entities.len();
        if count > 4096 {
            return Err("at most 4096 overlay entities".into());
        }
        let color = match overlay.role {
            OverlayRole::Target => [0.2, 0.9, 1.],
            OverlayRole::Pins => [0.3, 1., 0.3],
            OverlayRole::Offending => [1., 0.3, 0.1],
        };
        let mut points = vec![];
        let mut faces = vec![];
        for entity in selection.entities {
            match entity {
                EntityRef::Vertex(v) => points.push(content.mesh.vertices[&v]),
                EntityRef::Edge(e) => {
                    for v in content.mesh.edges[&e].vertices {
                        points.push(content.mesh.vertices[&v]);
                    }
                }
                EntityRef::Face(f) => faces.push(f.0.to_string()),
            }
        }
        result.push(json!({"label":overlay.label,"color":color,"points":points,"faces":faces}));
    }
    Ok(json!({"scope":"unpublished_candidate","groups":result}))
}
/// Bounded discovery from retained contracts; does not construct the full schema bundle.
/// Example fields intentionally describe the demonstrated form, not every optional field.
pub fn describe_operation_compact(operation: &str) -> Result<Value> {
    let resource = mesh_document::schema::program_resource_contract(operation);
    let contract = resource
        .or_else(|| mesh_document::schema::operation_contract(operation))
        .ok_or_else(|| mesh_document::schema::UnknownOperation {
            operation: operation.to_owned(),
        })?;
    let inspection = match operation {
        "define_curve" | "define_closed_curve" | "derive_curve" => Some("inspect_program_curve"),
        "define_clothoid" | "define_catenary" | "define_arc" | "define_helix" | "define_path"
        | "sample_curve_path" | "derive_path" | "join_paths" => Some("inspect_program_path"),
        "define_profile" | "resample_profile" => Some("inspect_program_profile"),
        "define_open_section" => Some("inspect_program_open_section"),
        _ => None,
    };
    let mut result = json!({
        "schema_version": 1,
        "operation": operation,
        "detail": "compact",
        "contract": contract,
        "example_fields": compact_example_fields(&contract["example"]),
        "field_scope": "Example form only; request full detail for all required/optional fields and type alternatives.",
        "units": {"positions_and_lengths":"model units unless explicitly specified", "angles":"field-specific; *_degrees uses degrees"},
        "full_description": {"command":"describe_operation","operation":operation,"detail":"full"},
        "typed_bundle": {"command":"schema"},
        "program_usage": if resource.is_some() {
            "Program-only form. Definitions use their step name; consumers resolve earlier definitions in the same lexical scope."
        } else {
            "Direct geometry example; discover full detail before selecting a selection operation or Scalar program form."
        }
    });
    if let Some(command) = inspection {
        result["inspection"] = json!({"command":command,"describe":{"command":"describe_command","command_name":command},"executor":"cpu_diagnostic","published":false});
    }
    if matches!(
        operation,
        "density_remesh"
            | "volume_arap"
            | "surface_trace"
            | "subdivision_joint_fit"
            | "subdivision_constrained_fair"
            | "subdivision_curve_brush"
            | "subdivision_contour_spacing"
            | "subdivision_directional_handles"
            | "subdivision_frame_fit"
            | "subdivision_view_contour_fit"
            | "subdivision_surface_handles"
            | "subdivision_contour_fit"
            | "subdivision_patch_fit"
            | "subdivision_patch_fair"
            | "subdivision_crease_fair"
            | "arap"
            | "remesh"
    ) {
        result["inspection"] = json!({"command":"character_surface", "kind":format!("inspect_{operation}"), "expected_revision":"current revision", "executor":"cpu_diagnostic", "published":false, "describe":{"command":"describe_command","command_name":"character_surface"}});
    }
    if matches!(
        operation,
        "define_clothoid" | "define_catenary" | "define_arc" | "define_helix"
    ) {
        result["inspection"]["source"] =
            json!("prospective explicit program; supply program, name and optional distances");
        result["active_inspection"] = json!({"command":"inspect_document_path","describe":{"command":"describe_command","command_name":"inspect_document_path"},"source":"published active ordinary program; use retained step name and current document identity/revision","request":{"command":"inspect_document_path","expected_document_id":"current document_id","expected_revision":"current revision","name":"retained path step name","distances":[]},"executor":"cpu_diagnostic","published":false});
    }
    if operation == "define_profile" {
        result["profile_shape"] = json!({
            "fields": ["outer", "holes[].shape"],
            "schema": schemars::schema_for!(mesh_document::program::ProfileShape)
        });
    }
    if operation == "define_clothoid" {
        result["fields"] = json!({"kind":{"const":"define_clothoid"},"start":{"type":"[Scalar;3]","units":"model units"},"start_direction":{"type":"[Scalar;3]","units":"direction"},"normal":{"type":"[Scalar;3]","units":"oriented plane direction"},"length":{"type":"Scalar","units":"ideal arclength in model units","exclusive_minimum":0},"start_curvature":{"type":"Scalar","units":"signed inverse model units"},"end_curvature":{"type":"Scalar","units":"signed inverse model units"},"segments":{"type":"integer","minimum":2,"maximum":512}});
    }
    if operation == "define_catenary" {
        result["fields"] = json!({
            "kind":{"const":"define_catenary"},
            "start":{"type":"[Scalar;3]","units":"model units"},
            "end":{"type":"[Scalar;3]","units":"model units"},
            "gravity_direction":{"type":"[Scalar;3]","units":"nonzero direction"},
            "length":{"type":"Scalar","units":"ideal catenary model units"},
            "segments":{"type":"integer","minimum":2,"maximum":512},
            "max_chord_deficit":{"type":"Scalar","units":"absolute model units","exclusive_minimum":0}
        });
    }
    if operation == "define_arc" {
        result["fields"] = json!({
            "kind":{"const":"define_arc"},
            "center":{"type":"[Scalar; 3]","units":"model units"},
            "normal":{"type":"[Scalar; 3]","units":"direction"},
            "start_direction":{"type":"[Scalar; 3]","units":"direction"},
            "radius":{"type":"Scalar","units":"model units","exclusive_minimum":0},
            "sweep_degrees":{"type":"Scalar","units":"degrees","range":"nonzero, absolute value below 360"},
            "segments_per_quarter":{"type":"integer","minimum":1,"maximum":128}
        });
    }
    Ok(result)
}

fn compact_example_fields(value: &Value) -> Value {
    match value {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(name, value)| (name.clone(), compact_example_fields(value)))
                .collect(),
        ),
        Value::Array(items) => {
            json!({"type":"array","example_length":items.len(),"items":items.first().map(compact_example_fields)})
        }
        Value::String(_) => json!({"type":"string"}),
        Value::Bool(_) => json!({"type":"boolean"}),
        Value::Number(_) => json!({"type":"number"}),
        Value::Null => Value::Null,
    }
}

/// Reduce specialized precise discovery while preserving its routing and contracts.
pub fn compact_description(mut result: Value) -> Value {
    result
        .as_object_mut()
        .expect("operation description object")
        .remove("schemas");
    result["detail"] = json!("compact");
    let operation = result["operation"].clone();
    result["full_description"] =
        json!({"command":"describe_operation","operation":operation,"detail":"full"});
    result["example_fields"] = compact_example_fields(&result["contract"]["example"]);
    result
}

// Only full discovery touches these two fixed source trees. Never retain a
// result per operation name or initialize the full request bundle on compact reads.
fn full_surface_request_source() -> &'static Value {
    static SOURCE: OnceLock<Value> = OnceLock::new();
    SOURCE.get_or_init(|| {
        serde_json::to_value(schemars::schema_for!(character::SurfaceRequest))
            .expect("surface request schema serializes")
    })
}
fn full_commit_receipt_source() -> &'static Value {
    static SOURCE: OnceLock<Value> = OnceLock::new();
    SOURCE.get_or_init(|| {
        serde_json::to_value(schemars::schema_for!(mesh_document::CommitReceipt))
            .expect("commit receipt schema serializes")
    })
}

pub fn describe_operation(operation: &str) -> Result<Value> {
    let mut result = mesh_document::schema::describe_operation(operation)?;
    // The backend emits a null direct form exactly for resource-only entries.
    // Reuse that routing decision instead of reparsing the resource catalog.
    if result["schemas"]["operation"].is_null() {
        result["preflight_supported"] = json!(false);
        result["detailed_patch_support"] = json!(false);
        result["inspection_envelope"] = Value::Null;
        if matches!(
            operation,
            "define_curve" | "define_closed_curve" | "derive_curve"
        ) {
            let requests = serde_json::to_value(schemars::schema_for!(Request))?;
            result["schemas"]["inspection_request"] = mesh_document::schema::focused_schema(
                &requests,
                "command",
                "inspect_program_curve",
            )
            .expect("curve inspection schema");
            result["schemas"]["inspection_report"] =
                serde_json::to_value(schemars::schema_for!(mesh_model::authored_curve::Report))?;
            result["inspection_envelope"] = json!({"command":"inspect_program_curve", "executor":"cpu_diagnostic", "published":false});
        }
        if matches!(
            operation,
            "define_clothoid"
                | "define_catenary"
                | "define_arc"
                | "define_helix"
                | "define_path"
                | "sample_curve_path"
                | "derive_path"
                | "join_paths"
        ) {
            let requests = serde_json::to_value(schemars::schema_for!(Request))?;
            result["schemas"]["inspection_request"] =
                mesh_document::schema::focused_schema(&requests, "command", "inspect_program_path")
                    .expect("path inspection schema");
            result["schemas"]["inspection_report"] = serde_json::to_value(schemars::schema_for!(
                mesh_document::program_paths::PathReport
            ))?;
            result["inspection_envelope"] = json!({"command":"inspect_program_path", "executor":"cpu_diagnostic", "published":false});
        }
        if matches!(
            operation,
            "define_profile" | "resample_profile" | "define_open_section"
        ) {
            let command = if operation == "define_open_section" {
                "inspect_program_open_section"
            } else {
                "inspect_program_profile"
            };
            let requests = serde_json::to_value(schemars::schema_for!(Request))?;
            result["schemas"]["inspection_request"] =
                mesh_document::schema::focused_schema(&requests, "command", command)
                    .expect("section inspection schema");
            result["schemas"]["inspection_report"] = if operation == "define_open_section" {
                serde_json::to_value(schemars::schema_for!(Vec<[f64; 2]>))?
            } else {
                serde_json::to_value(schemars::schema_for!(
                    mesh_document::program_surface_resources::ProfileReport
                ))?
            };
            result["inspection_envelope"] =
                json!({"command":command,"executor":"cpu_diagnostic","published":false});
        }
        return Ok(result);
    }
    let surface = full_surface_request_source();
    let inspector = format!("inspect_{operation}");
    result["schemas"]["inspection_request"] =
        mesh_document::schema::focused_schema(surface, "kind", &inspector).unwrap_or(Value::Null);
    result["inspection_envelope"] = json!({"command":"character_surface","expected_revision":"current revision","request":"inspection_request"});
    result["schemas"]["inspection_report"] = match operation {
        "subdivision_joint_fit" => serde_json::to_value(schemars::schema_for!(
            mesh_model::subdivision_constraint::JointFitReport
        ))?,
        "subdivision_constrained_fair" => serde_json::to_value(schemars::schema_for!(
            mesh_model::subdivision_constraint::FairReport
        ))?,
        "subdivision_curve_brush" => serde_json::to_value(schemars::schema_for!(
            mesh_model::subdivision_curve_brush::Report
        ))?,
        "subdivision_contour_spacing" => serde_json::to_value(schemars::schema_for!(
            mesh_model::subdivision_contour_spacing::Report
        ))?,
        _ => Value::Null,
    };
    result["schemas"]["commit_receipt"] = full_commit_receipt_source().clone();
    result["preflight_supported"] = json!(true);
    result["detailed_patch_support"] = json!(matches!(
        operation,
        "subdivision_joint_fit"
            | "subdivision_constrained_fair"
            | "subdivision_curve_brush"
            | "subdivision_contour_spacing"
    ));
    if operation == "subdivision_surface_fit" {
        result["geometry"] = json!("precise_polygon_mesh_v1");
        result["requires_precise_session"] = json!(true);
        result["preflight_supported"] = json!(false);
        result["detailed_patch_support"] = json!(false);
        result["contract"]["native_capability"] = json!("precise_polygon_mesh_v1");
        let requests = serde_json::to_value(schemars::schema_for!(Request))?;
        result["schemas"]["inspection_request"] = mesh_document::schema::focused_schema(
            &requests,
            "command",
            "precise_inspect_surface_fit",
        )
        .ok_or("missing precise surface fit schema")?;
        result["schemas"]["inspection_report"] = serde_json::to_value(schemars::schema_for!(
            mesh_model::precise::reconstruction::Report
        ))?;
        result["schemas"]["influence_request"] = mesh_document::schema::focused_schema(
            &requests,
            "command",
            "precise_inspect_influence",
        )
        .ok_or("missing precise influence schema")?;
        result["schemas"]["influence_report"] = serde_json::to_value(schemars::schema_for!(
            mesh_model::precise::influence::Report
        ))?;
        result["schemas"]["program_edit"] = Value::Null;
        result["schemas"]["program_action"] = Value::Null;
        result["inspection_envelope"] = json!({"command":"precise_inspect_surface_fit","expected_revision":"current precise revision","executor":"cpu_planning_reference","published":false});
        result["diagnostic_jobs"] = json!({"commands":["precise_start_surface_fit","precise_poll_surface_fit","precise_cancel_surface_fit"],"max_active_workers":1,"max_retained_jobs":1,"max_work_range":[1,1000000],"executor":"cpu_planning_reference","publication":false,"prepare_reuse":false,"native_resume":false,"cancellation":"cooperative between model checkpoints; individual guards are noninterruptible"});
        result["schemas"]["conflicts_report"] = serde_json::to_value(schemars::schema_for!(
            mesh_document::precise::SurfaceFitConflictReport
        ))?;
        result["program_usage"] = json!("programs unavailable in precise_polygon_mesh_v1");
        result["usage"] = json!(
            "Begin a precise session, then precise_prepare/precise_apply with count-checked named/output/spatial face targets and independently named sample faces and pins."
        );
    }
    Ok(result)
}
// These schema-only types describe the JSON job envelope assembled by precise_session.
#[allow(dead_code)]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum SurfaceFitJobStatus {
    Running,
    Completed,
    Rejected,
    BudgetExhausted,
    Cancelled,
    Failed,
}
#[allow(dead_code)]
#[derive(schemars::JsonSchema)]
struct SurfaceFitJobState {
    status: SurfaceFitJobStatus,
    work: u64,
    progress: Option<mesh_model::precise::reconstruction::BuildObservation>,
    /// Latest rejected-step observation, retained across later checkpoints.
    last_rejection: Option<mesh_model::precise::reconstruction::BuildObservation>,
    report: Option<mesh_model::precise::reconstruction::Report>,
    guard_reason: Option<String>,
}
#[allow(dead_code)]
#[derive(schemars::JsonSchema)]
struct SurfaceFitJobResponse {
    #[schemars(range(min = 1))]
    job_id: u64,
    document_id: String,
    revision: u64,
    stale: bool,
    executor: String,
    published: bool,
    diagnostics_only: bool,
    reusable_for_prepare: bool,
    target: Target,
    operation: Box<SelectionOperation>,
    #[schemars(range(min = 1, max = 1000000))]
    max_work: u64,
    cancel_requested: bool,
    state: SurfaceFitJobState,
}
// Both response shapes are intentional: omitted LOD options keep the legacy payload.
#[derive(schemars::JsonSchema)]
#[serde(untagged)]
#[allow(dead_code)]
enum DerivedLodReport {
    Quality(Box<mesh_model::game::derived::QualityLod>),
    Legacy(mesh_model::game::derived::Lod),
}

#[derive(schemars::JsonSchema)]
#[allow(dead_code)]
struct AssessedLodResult {
    backend: String,
    document_id: String,
    revision: u64,
    error_semantics: String,
    lods: Vec<mesh_model::game::derived::QualityLod>,
    feasibility: mesh_model::game::derived::LodFeasibility,
    assessments: Vec<mesh_model::game::derived::LodAssessment>,
}

#[derive(schemars::JsonSchema)]
#[allow(dead_code)]
struct BinaryCheckpointResult {
    saved: std::path::PathBuf,
    document_id: String,
    revision: u64,
    encoding: String,
    bytes: u64,
    unique_meshes: usize,
}

#[derive(schemars::JsonSchema)]
#[allow(dead_code)]
struct CompactCheckpointResult {
    saved: std::path::PathBuf,
    document_id: String,
    revision: u64,
    encoding: String,
    history_policy: String,
    historical_replay_retained: bool,
}

#[derive(schemars::JsonSchema)]
#[allow(dead_code)]
struct DimensionTargetResult {
    document_id: String,
    revision: u64,
    target_revision: Option<u64>,
    target: Option<serde_json::Map<String, Value>>,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct QualityLodExportResponse {
    pub backend: String,
    pub document_id: String,
    pub revision: u64,
    pub document_changed: bool,
    pub exported: bool,
    pub path: Option<String>,
    pub bytes_written: usize,
    pub result: mesh_model::game::derived::QualityLodExportResult,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct QualityLodExportVerificationResponse {
    pub backend: String,
    pub document_id: String,
    pub revision: u64,
    pub document_changed: bool,
    pub read_only: bool,
    pub verified: bool,
    pub path: String,
    pub bytes_read: usize,
    pub result: mesh_model::game::derived::QualityLodExportVerification,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct QualityLodPipelineResponse {
    pub backend: String,
    pub document_id: String,
    pub revision: u64,
    pub read_only: bool,
    pub published: bool,
    pub result: mesh_model::game::derived::QualityLodPipelineResult,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct TriangleQualityRepairResponse {
    pub backend: String,
    pub document_id: String,
    pub revision: u64,
    pub read_only: bool,
    pub published: bool,
    pub result: mesh_model::game::derived::TriangleQualityRepairResult,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct UvQualityResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidate_scope: Option<String>,
    pub backend: String,
    pub document_id: String,
    pub revision: u64,
    pub read_only: bool,
    pub document_changed: bool,
    pub selection: String,
    pub report: mesh_model::game::uv_quality::Assessment,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct QualityRepairResponse {
    pub backend: String,
    pub document_id: String,
    pub revision: u64,
    pub read_only: bool,
    pub published: bool,
    pub mesh: mesh_model::PolyMesh,
    pub report: QualityRepairReport,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct QualityRepairReport {
    pub success: bool,
    pub changed: bool,
    pub initial_quality: mesh_model::quality::Report,
    pub final_quality: mesh_model::quality::Report,
    pub initial_violation: mesh_model::game::derived::QualityRepairViolation,
    pub final_violation: mesh_model::game::derived::QualityRepairViolation,
    pub reduction: QualityRepairReduction,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(crate) struct QualityRepairReduction {
    pub minimum_triangles: usize,
    pub actual_triangles: usize,
    pub floor_reached: bool,
    pub collapsed_edges: usize,
    pub termination: String,
    pub method: mesh_model::game::derived::LodMethod,
    pub reduction_cost: Option<f64>,
    pub max_cluster_error: f64,
    pub logical_quads: usize,
    pub candidate_attempts: usize,
    pub diagnostics: Option<mesh_model::game::derived::LodDiagnostics>,
    pub fidelity: Option<mesh_model::game::derived::LodFidelity>,
    pub quality_guard: Option<mesh_model::game::derived::LodQualityGuardReport>,
}

pub(crate) fn quality_repair_response(
    document: &Document,
    result: mesh_model::game::derived::QualityRepairResult,
) -> QualityRepairResponse {
    let lod = result.lod;
    QualityRepairResponse {
        backend: "cpu-asset-derivation".into(),
        document_id: document.id().into(),
        revision: document.revision(),
        read_only: true,
        published: false,
        mesh: lod.lod.mesh,
        report: QualityRepairReport {
            success: result.success,
            changed: result.changed,
            initial_quality: result.initial_quality,
            final_quality: result.final_quality,
            initial_violation: result.initial_violation,
            final_violation: result.final_violation,
            reduction: QualityRepairReduction {
                minimum_triangles: lod.lod.requested_triangles,
                actual_triangles: lod.lod.actual_triangles,
                floor_reached: lod.lod.target_reached,
                collapsed_edges: lod.lod.collapsed_edges,
                termination: lod.lod.termination,
                method: lod.method,
                reduction_cost: lod.reduction_cost,
                max_cluster_error: lod.max_cluster_error,
                logical_quads: lod.logical_quads,
                candidate_attempts: lod.candidate_attempts,
                diagnostics: lod.diagnostics,
                fidelity: lod.fidelity,
                quality_guard: lod.quality_guard,
            },
        },
    }
}

#[derive(Debug)]
pub struct UnknownCommand(pub String);
impl std::fmt::Display for UnknownCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "unknown command {:?}; discover task routes with capabilities.task_discovery",
            self.0
        )
    }
}
impl std::error::Error for UnknownCommand {}

/// Full descriptions reuse one generated source schema per requested namespace.
/// Compact-only sessions retain their existing field catalogs independently.
fn full_command_schema(scope: crate::protocol::CommandScope) -> Result<&'static Value> {
    use crate::protocol::CommandScope;
    use std::sync::OnceLock;
    static TOP_LEVEL: OnceLock<Value> = OnceLock::new();
    static TRANSACTION: OnceLock<Value> = OnceLock::new();
    static ASSET_TRANSACTION: OnceLock<Value> = OnceLock::new();

    let cache = match scope {
        CommandScope::TopLevel => &TOP_LEVEL,
        CommandScope::Transaction => &TRANSACTION,
        CommandScope::AssetTransaction => &ASSET_TRANSACTION,
    };
    if let Some(schema) = cache.get() {
        return Ok(schema);
    }
    let schema = match scope {
        CommandScope::TopLevel => serde_json::to_value(schemars::schema_for!(Request))?,
        CommandScope::Transaction => {
            serde_json::to_value(schemars::schema_for!(mesh_document::Command))?
        }
        CommandScope::AssetTransaction => {
            serde_json::to_value(schemars::schema_for!(mesh_document::local_parts::Command))?
        }
    };
    Ok(cache.get_or_init(|| schema))
}

/// Ordinary commands live inside apply/prepare.commands, never as JSONL requests.
fn describe_transaction_command(name: &str) -> Result<Value> {
    // Precise commands have a distinct session and discovery route.
    if name.starts_with("precise_") {
        return Err(UnknownCommand(name.to_owned()).into());
    }
    let schema = full_command_schema(crate::protocol::CommandScope::Transaction)?;
    let request = mesh_document::schema::focused_schema(schema, "command", name)
        .ok_or_else(|| UnknownCommand(name.to_owned()))?;
    let mut description = json!({
        "schema_version":1,"command":name,"scope":"transaction",
        "request_schema":request,"requires_ordinary_session":true,
        "envelope":{"commands":["apply","prepare"],"payload_field":"commands"},
        "usage":"Place this command inside apply.commands or prepare.commands; it is not a top-level JSONL request. Discover each outer envelope with describe_command.",
        "discovery":{"command":"describe_command","command_name":name,"scope":"transaction"}
    });
    if name == "check_goals" {
        description["preserve_face_boundary"] = json!({"kind":"preserve_face_boundary","target":"semantic face target with min_count=max_count=1, independently resolved on base and final candidate","comparison":"exact represented positions in winding order modulo cyclic start; outer ring and named holes preserved bijectively; no IDs or tolerance","limits":{"holes":16,"corners_per_ring":64,"total_corners":1024},"measured":["base_ring_count","candidate_ring_count","base_corner_count","candidate_corner_count","matched_ring_count"],"native_capability":"preserve_face_boundary_v1"});
        description["preserve_face_attributes"] = json!({"kind":"preserve_face_attributes","target":"semantic face target min_count=max_count=1; independently resolved on base/final candidate","comparison":"same numeric exact represented oriented boundary; bit-exact UV0 and optional UV1/RGBA using the SAME cyclic corner correspondence in each named ring; material/shading labels and optional presence exact","limits":{"holes":16,"corners_per_ring":64,"total_corners":1024},"measured":["base_ring_count","candidate_ring_count","base_corner_count","candidate_corner_count","matched_attribute_ring_count","material_equal","shading_equal","uv1_presence_equal","rgba_presence_equal"],"excludes":["ID preservation","derived normals","textures","interpolation","quad diagonal parity"],"native_capability":"preserve_face_attributes_v1"});
    }
    if matches!(name, "set_parameters" | "check_goals") {
        description["example_setup"] = json!({"command":"apply","request_id":"discovery-program-box","expected_revision":0,"commands":[{"command":"define_program","program":{"version":1,"parameters":{"width":{"value":4.0,"min":1.0,"max":10.0}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},3.0,2.0]}}]}}]});
        description["example"] = json!({"command":"prepare","request_id":"discovery-program-box-edit","expected_revision":1,"commands":[{"command":"set_parameters","values":{"width":5.0}},{"command":"check_goals","goals":[{"kind":"topology","vertices":8,"edges":12,"faces":6,"components":1,"closed_components":1}]}]});
        description["example_requirements"] = json!(
            "Run example_setup in a fresh empty ordinary session, then example. Otherwise use the current expected_revision and a compatible editable box program with parameter width. These topology counts describe this single box fixture, not arbitrary geometry. Goals compare the transaction base with its final private candidate before publication. Prepare does not publish; inspect its token, then commit or discard."
        );
    }
    Ok(description)
}

/// Asset commands have their own typed transaction namespace, never executable aliases.
fn asset_transaction_guidance(description: &mut Value, name: &str) {
    description["requires_asset_session"] = json!(true);
    description["envelope"] = json!({"commands":["asset_apply","asset_preview","asset_prepare"],"payload_field":"commands"});
    description["usage"] = json!(
        "Place this command inside asset_apply.commands, asset_preview.commands or asset_prepare.commands in an asset session; it is not a top-level JSONL request or ordinary transaction command."
    );
    if name == "set_patterns" {
        description["analytic_clothoid_patterns"] = analytic_clothoid_pattern_contract();
        description["next_requests"] = json!([{"command":"describe_command","command_name":"asset_inspect_path_pattern","scope":"top_level","detail":"compact"}]);
    } else if name == "edit_part" {
        description["nested_document_commands"] = json!({"scope":"transaction","payload_field":"commands","usage":"edit_part.commands contains ordinary document commands; discover each with scope transaction"});
    }
}
fn asset_apply_followups(description: &mut Value) {
    description["next_requests"] = json!(["set_patterns","set_instances","edit_part"].map(|name| json!({"command":"describe_command","command_name":name,"scope":"asset_transaction","detail":"compact"})));
}
fn describe_asset_transaction_command(name: &str) -> Result<Value> {
    let schema = full_command_schema(crate::protocol::CommandScope::AssetTransaction)?;
    let request = mesh_document::schema::focused_schema(schema, "command", name)
        .ok_or_else(|| UnknownCommand(name.to_owned()))?;
    let mut description = json!({"schema_version":1,"command":name,"scope":"asset_transaction","request_schema":request,
        "discovery":{"command":"describe_command","command_name":name,"scope":"asset_transaction"}});
    asset_transaction_guidance(&mut description, name);
    Ok(description)
}

/// Summarize one real variant without constructing focused definitions or result schemas.
pub fn describe_command_compact(
    name: &str,
    scope: Option<crate::protocol::CommandScope>,
) -> Result<Value> {
    use crate::protocol::CommandScope;
    let (entry, effective_scope) = crate::compact_command_catalog::lookup(name, scope)?
        .ok_or_else(|| UnknownCommand(name.to_owned()))?;
    let fields = &entry.fields;
    let mut description = json!({
        "schema_version":1,"command":name,"scope":effective_scope,"detail":"compact",
        "fields":fields,"field_count":entry.field_count,"fields_truncated":entry.field_count>64,
        "field_scope":"Top-level field summary only, not a validation schema. Named type labels require the full description for definitions, constraints, nested fields and alternatives.",
        "full_description":{"command":"describe_command","command_name":name,"scope":effective_scope,"detail":"full"},
        "next_requests":[]
    });
    if name == "describe_command" && effective_scope == CommandScope::TopLevel {
        description["field_rules"] =
            json!(["Supply exactly one of command_name or its name alias."]);
    }
    if name == "capabilities" {
        description["response_detail"] = crate::capabilities::detail_contract();
    }
    if effective_scope == CommandScope::Transaction {
        // Reuse only the small usage/example metadata, never construct its focused schema.
        description["envelope"] =
            json!({"commands":["apply","prepare"],"payload_field":"commands"});
        description["usage"] = json!(
            "Place this command inside apply.commands or prepare.commands; it is not a top-level JSONL request."
        );
        description["requires_ordinary_session"] = json!(true);
        description["next_requests"] = json!([
            {"command":"describe_command","command_name":"prepare","detail":"compact"},
            {"command":"describe_command","command_name":"apply","detail":"compact"}
        ]);
        if matches!(name, "set_parameters" | "check_goals") {
            description["example_route"] =
                json!({"command":"describe_task","task":"editable_program"});
            description["example_guidance"] = json!(
                "Full description includes a runnable box setup followed by prepare with set_parameters and a topology check_goals fixture."
            );
        }
    } else if effective_scope == CommandScope::AssetTransaction {
        asset_transaction_guidance(&mut description, name);
    } else {
        let next: &[&str] = match name {
            "prepare" => &[
                "inspect_face",
                "inspect_section",
                "inspect_preview",
                "commit",
                "discard",
                "check_goals",
            ],
            "commit" => &["inspect_program", "prepare"],
            "load" | "inspect" => &["inspect_program", "inspect_document_path"],
            "inspect_program" => &["inspect_document_path", "set_parameters"],
            "inspect_face" => &["prepare", "inspect_region"],
            "inspect_section" => &["prepare", "define_program"],
            _ => &[],
        };
        description["next_requests"] = json!(next.iter().map(|name| json!({"command":"describe_command","command_name":name,"detail":"compact"})).collect::<Vec<_>>());
    }
    if matches!(name, "inspect_document_path" | "inspect_program_path") {
        description["parameterization"] = path_parameterization_contract();
    }
    if matches!(name, "asset_load" | "asset_inspect") {
        description["response_detail"] = crate::local_parts_session::inspection_detail_contract();
        description["part_program_lookup"] = json!({"command":"describe_command","command_name":"asset_inspect_part_program","detail":"compact"});
    }
    if name == "asset_inspect_part_program" {
        description["source"] = json!({"scope":"published part in the identified asset revision","default":"compact","compact":"parameter values and bounds, ordered step names and resource kinds","full":"complete authored program definition","baked":"source.program is null","identity":"source contains the part document identity and revision"});
    }
    asset_part_path_guidance(&mut description, name);
    if name == "inspect_lod_feasibility" {
        description["max_error"] = lod_feasibility_max_error_contract();
        description["example"] = json!({"command":"inspect_lod_feasibility","targets":[60,40],"method":"qem","max_error":0.01});
    }
    if matches!(
        name,
        "asset_inspect_path_pattern" | "asset_apply" | "asset_preview"
    ) {
        description["analytic_clothoid_patterns"] = analytic_clothoid_pattern_contract();
    }
    if effective_scope == CommandScope::TopLevel && name == "asset_apply" {
        asset_apply_followups(&mut description);
    }
    asset_checkpoint_guidance(&mut description, name);
    Ok(description)
}

fn asset_part_path_guidance(description: &mut Value, name: &str) {
    if name == "asset_inspect_part_program" {
        description["coordinate_space"] = json!(
            "Resource geometry is authored in part_local coordinates; no instance/resource transform is applied."
        );
        description["next_requests"] = json!([{"command":"describe_command","command_name":"asset_inspect_part_path","scope":"top_level","detail":"compact"}]);
    }
    if name == "asset_inspect_part_path" {
        description["source"] = json!({"scope":"actual published local part at expected_asset_id/expected_revision; pending candidates and prospective programs are not read","coordinate_space":"part_local; no instance/resource transform or overlay","identity":"document_id and part_revision identify the ordinary part source","report":"unchanged ordinary PathReport with authored f64 coordinates; sampled chord-distance default and optional ideal_clothoid_arclength or ideal_arc_arclength for their direct authored source","bounds":"at most 513 distances; sampled queries preserve caller order and duplicates; ideal queries retain their ordinary domain checks"});
        description["parameterization"] = path_parameterization_contract();
        description["next_requests"] = json!([{"command":"describe_command","command_name":"asset_inspect_part_program","scope":"top_level","detail":"compact"}]);
    }
}

fn asset_checkpoint_contract(name: &str) -> Value {
    json!({"encoding":if name=="asset_save_compact" {"compact_json"} else {"pretty_json"},
        "history_policy":"full","historical_replay_retained":true,"checkpoint_bytes":67108864,
        "load_command":"asset_load","live_asset_unchanged":true,
        "schema_and_checksum":"same mesh_local_parts schema and payload checksum as asset_save; no new native capability",
        "embedded_documents":"unchanged ordinary document validation and pretty encoded-size guard",
        "scope":"checkpoint encoding only, independent of compact inspection/status responses"})
}
fn asset_checkpoint_guidance(description: &mut Value, name: &str) {
    if matches!(name, "asset_save" | "asset_save_compact") {
        description["checkpoint"] = asset_checkpoint_contract(name);
        description["next_requests"] = json!([{"command":"describe_command","command_name":if name=="asset_save" {"asset_save_compact"} else {"asset_save"},"scope":"top_level","detail":"compact"}]);
    }
}

fn analytic_clothoid_pattern_contract() -> Value {
    json!({"resource_kind":"clothoid","source":"direct top-level define_clothoid in explicit ordinary part","distance_domain":"ideal_clothoid_arclength","orientation":"fixed_up only; normalized target_up cross transformed plane normal <=1e-6 (parallel or antiparallel)","scope":"open Path pattern only; transported/derived/wrong-kind sources reject even count zero","inspection":"parameterization=ideal_clothoid_arclength; legacy path/curve omit this field and retain chord semantics","native_capability":"analytic_clothoid_asset_patterns_v1","guide":"docs/curve-asset-patterns.md"})
}

fn lod_feasibility_max_error_contract() -> Value {
    json!({"optional":true,"default":"omitted preserves the existing report and protected-feature bounds","domain":"finite nonnegative f32 in source coordinate units; zero is valid","meaning":"original-cluster displacement bound, not sampled surface distance or QEM cost","result":"optional displacement_packing lower-bound evidence for verified closed sphere-topology QEM/quad-aware sources; unsupported domains report nonapplicability","scope":"necessary bound only, not target reachability or quality assurance; generate_lods is unchanged"})
}

pub fn describe_command(name: &str) -> Result<Value> {
    describe_command_scoped(name, None)
}

pub fn describe_command_scoped(
    name: &str,
    scope: Option<crate::protocol::CommandScope>,
) -> Result<Value> {
    use crate::protocol::CommandScope;
    if scope == Some(CommandScope::Transaction) {
        return describe_transaction_command(name);
    }
    if scope == Some(CommandScope::AssetTransaction) {
        return describe_asset_transaction_command(name);
    }
    let schema = full_command_schema(CommandScope::TopLevel)?;
    let request = match mesh_document::schema::focused_schema(schema, "command", name) {
        Some(request) => request,
        None if scope.is_none() => {
            return match describe_transaction_command(name) {
                Ok(description) => Ok(description),
                Err(error) if error.downcast_ref::<UnknownCommand>().is_some() => {
                    describe_asset_transaction_command(name)
                }
                Err(error) => Err(error),
            };
        }
        None => return Err(UnknownCommand(name.to_owned()).into()),
    };
    let response = match name {
        name if name.starts_with("asset_") => {
            crate::local_parts_session::result_schema(name).unwrap_or(Value::Null)
        }
        "assess_uv_quality" => serde_json::to_value(schemars::schema_for!(UvQualityResponse))?,
        "verify_quality_lod_export" => {
            serde_json::to_value(schemars::schema_for!(QualityLodExportVerificationResponse))?
        }
        "export_quality_lod" => {
            serde_json::to_value(schemars::schema_for!(QualityLodExportResponse))?
        }
        "derive_quality_lod" => {
            serde_json::to_value(schemars::schema_for!(QualityLodPipelineResponse))?
        }
        "repair_triangle_quality" => {
            serde_json::to_value(schemars::schema_for!(TriangleQualityRepairResponse))?
        }
        "repair_mesh_quality" => {
            serde_json::to_value(schemars::schema_for!(QualityRepairResponse))?
        }
        "generate_lods" => serde_json::to_value(schemars::schema_for!(Vec<DerivedLodReport>))?,
        "inspect_lod_feasibility" => serde_json::to_value(schemars::schema_for!(
            mesh_model::game::derived::LodFeasibility
        ))?,
        "inspect_attribute_preservation" => serde_json::to_value(schemars::schema_for!(
            mesh_model::attribute_preservation::Report
        ))?,
        "inspect_mesh_quality" => {
            serde_json::to_value(schemars::schema_for!(mesh_model::quality::Report))?
        }
        "precise_inspect_section" => {
            serde_json::to_value(schemars::schema_for!(mesh_document::precise::SectionReport))?
        }
        "precise_inspect_features" => serde_json::to_value(schemars::schema_for!(
            crate::precise_session::FeatureStackReport
        ))?,
        "precise_start_surface_fit" | "precise_poll_surface_fit" | "precise_cancel_surface_fit" => {
            let mut response = serde_json::to_value(schemars::schema_for!(SurfaceFitJobResponse))?;
            for (field, value) in [
                ("executor", json!("cpu_planning_reference")),
                ("published", json!(false)),
                ("diagnostics_only", json!(true)),
                ("reusable_for_prepare", json!(false)),
            ] {
                response["properties"][field]["const"] = value;
            }
            response
        }
        "precise_inspect_surface_fit_conflicts" => serde_json::to_value(schemars::schema_for!(
            mesh_document::precise::SurfaceFitConflictReport
        ))?,
        "precise_inspect_influence" => serde_json::to_value(schemars::schema_for!(
            mesh_model::precise::influence::Report
        ))?,
        "precise_inspect_surface_fit" => serde_json::to_value(schemars::schema_for!(
            mesh_model::precise::reconstruction::Report
        ))?,
        "resolve_target" => serde_json::to_value(schemars::schema_for!(
            mesh_document::targets::TargetResolution
        ))?,
        "preflight" => serde_json::to_value(schemars::schema_for!(
            mesh_model::diagnostics::PreflightReport
        ))?,
        "inspect_program_profile" => serde_json::to_value(schemars::schema_for!(
            mesh_document::program_surface_resources::ProfileReport
        ))?,
        "inspect_program_open_section" => {
            serde_json::to_value(schemars::schema_for!(Vec<[f64; 2]>))?
        }
        "inspect_face" => {
            serde_json::to_value(schemars::schema_for!(crate::face_inspection::Response))?
        }
        "inspect_section" => {
            serde_json::to_value(schemars::schema_for!(crate::section_inspection::Response))?
        }
        "inspect_program" => serde_json::to_value(schemars::schema_for!(
            crate::compact_response::ProgramInspection<'static>
        ))?,
        "inspect_program_path" | "inspect_document_path" => serde_json::to_value(
            schemars::schema_for!(mesh_document::program_paths::PathReport),
        )?,
        "inspect_program_curve" => {
            serde_json::to_value(schemars::schema_for!(mesh_model::authored_curve::Report))?
        }
        "inspect_assembly_clearance" => serde_json::to_value(schemars::schema_for!(
            mesh_model::assembly_clearance::Report
        ))?,
        "inspect_surface_support" => serde_json::to_value(schemars::schema_for!(
            mesh_model::surface_support::SurfaceSupportReport
        ))?,
        "precise_export_glb" => {
            serde_json::to_value(schemars::schema_for!(mesh_model::precise::export::ReportV1))?
        }
        "save_current" => serde_json::to_value(schemars::schema_for!(
            mesh_document::CurrentCheckpointReport
        ))?,
        "save_binary" => serde_json::to_value(schemars::schema_for!(BinaryCheckpointResult))?,
        "save_compact" | "save_with_dimension_target" => {
            serde_json::to_value(schemars::schema_for!(CompactCheckpointResult))?
        }
        "read_dimension_target" => {
            serde_json::to_value(schemars::schema_for!(DimensionTargetResult))?
        }
        "inspect_preview" => serde_json::to_value(schemars::schema_for!(
            mesh_document::guards::DifferenceReport
        ))?,
        "apply" | "commit" => {
            serde_json::to_value(schemars::schema_for!(mesh_document::CommitReceipt))?
        }
        _ => Value::Null,
    };
    let mut description = json!({"schema_version":1,"command":name,"request_schema":request,"result_payload_schema":response,"payload_field":match name {"precise_inspect_section"|"precise_inspect_features"|"inspect_program_profile"|"inspect_program_open_section"|"inspect_program_path"|"inspect_document_path"|"inspect_program_curve"|"save_current"|"inspect_surface_support"|"inspect_assembly_clearance"|"precise_export_glb"|"precise_inspect_influence"|"precise_inspect_surface_fit"|"precise_inspect_surface_fit_conflicts"|"preflight"=>Some("report"),"inspect_preview"=>Some("difference"),"apply"|"commit"=>Some("receipt"),_=>None},"response_envelope":"ok:true,result or ok:false,error,diagnostic,revision; null payload schema means not yet published"});
    if name == "capabilities" {
        description["response_detail"] = crate::capabilities::detail_contract();
    }
    if name == "inspect_projection" {
        description["normal_policies"] = json!({"values":["hit_triangle","interpolated_smooth","logical_face"],"logical_face":"normalized oriented entire represented polygon boundary including holes; independent of shading, and aggregate orientation for accepted warped faces","ambiguity":"existing selected-policy disagreement and Reject/Canonical behavior","witnesses":"unchanged hit face/triangle/barycentric and normal face/triangle attribution; logical normals are not defined by only the witness triangle","native_capability_required":false});
    }
    if name == "inspect_section" {
        description["result_payload_scope"] =
            json!("complete result object; report contains the SectionReport");
        description["execution"] = json!({"read_only":true,"document_changed":false,"requires_ordinary_session":true,"executor":"cpu_diagnostic","guards":["expected_revision","optional live session-scoped token with current base revision"],"source":"published content when token is omitted; requested private candidate when supplied; resolve target only against that source","native_capability_required":false});
        description["limits"] = json!({"target":"face with 1 <= min_count <= max_count <= 2048; complete closed components, <=2048 physical triangles","whole_source":"<=4096 faces, <=16384 vertices, <=32768 edges, <=8192 actual physical triangles including holes; ordinary validated oriented manifold with connected vertex fans; only selected components must be simple tri/quads","section":"selected complete closed simple triangle/quad components only; every selected component strictly split; selected vertex/plane contact, coplanar facets and ambiguous sections reject; unrelated ordinary ngons/holes stay unchanged and contribute no ancestry","corners":"3..64 simplified corners per rim; <=64 outer+hole corners per region","exact_solver":"4096-bit rationals, 4M work steps, 8192 polygons, 32768 input corners"});
        description["semantics"] = json!({"plane":"finite authored f64 origin and nonzero normal; no f32 narrowing","physical_surface":"actual ordinary quad diagonals, including undeclared diagonals; only exact-collinear section stations simplify","coordinates":"f64 world outer/holes plus deterministic plane-only orthonormal frame and local profile; existing source-feature-relative 1e-12 conversion/roundtrip guards","profile":"geometry only; default material/shading, no source UV/color transfer; normal ordinary profile/constructor limits still apply","ancestry":"source_faces are scoped to the selected published or private content; candidate IDs are not publication references","mutation":"no bake, history entry, receipt, token consumption, ID allocation or native capability change"});
        description["example"] = json!({"command":"inspect_section","expected_revision":1,"target":{"source":{"kind":"output","step":"housing","role":"faces"},"entity_kind":"face","min_count":37,"max_count":37},"plane":{"origin":[0,0,1],"normal":[-0.125,-0.0625,1]}});
        description["example_requirements"] = json!(
            "First apply docs/examples/inspect-section/program.json in an ordinary session. Keep the returned revision. Add token to query a prepared candidate without publishing or baking its program. Guide: docs/inspect-section.md."
        );
    }
    if name == "inspect_face" {
        description["result_payload_scope"] = json!("complete result object");
        description["execution"] = json!({"read_only":true,"published":false,"requires_ordinary_session":true,"executor":"stored_candidate_or_document_readback","guards":["expected_document_id","expected_revision","optional live session-scoped token with current base revision"],"source":"published document when token is omitted; requested private candidate when token is supplied; target resolves only against that source","native_capability_required":false});
        description["limits"] = json!({"target":"face with min_count=max_count=1","max_corners_default":256,"max_corners_upper_bound":256,"whole_face":"outer and all named holes must fit; oversize rejects instead of truncating"});
        description["semantics"] = json!({"rings":"first outer ring has hole_name:null; later rings retain stored hole names, order, winding and cyclic start","channels":"one position and UV0 per stored corner; UV1/RGBA always have keys and are null when absent, with explicit presence flags","ids":"numeric u64, lossless clients required; candidate-scoped IDs are not publication references","revision":"published revision, or guarded transaction base revision for private content","excludes":["derived normals","tangents","textures","quad diagonal parity","surface interpolation"]});
        description["example"] = json!({"command":"inspect_face","expected_document_id":"current document_id","expected_revision":1,"target":{"source":{"kind":"output","step":"panel","role":"floor"},"entity_kind":"face","min_count":1,"max_count":1},"max_corners":256});
        description["example_requirements"] = json!(
            "Use an existing named exactly-one-face output at the guarded identity/revision. Add token for a prepared candidate; newly created candidate-only outputs need not exist in the base. No mutation or geometry execution occurs."
        );
    }
    if name == "inspect_program" {
        description["result_payload_scope"] = json!("complete result object");
        description["execution"] = json!({"read_only":true,"published":false,"requires_ordinary_session":true,"source":"published active program; prepared candidates excluded","guards":["expected_document_id","expected_revision"],"mesh_inspection":false});
        description["response_detail"] = json!({"default":"compact","compact":"identity/revision and null or version, parameters, step_count, authored-order steps with name and resource_kind only","full":"identity/revision and exact native program definition; no mesh","resource_kind":"path, curve, profile, open_section for top-level resource definitions; null for other actions; body-local resources are not flattened"});
        description["example"] = json!({"command":"inspect_program","expected_document_id":"current document_id","expected_revision":1});
        description["path_inspection"] =
            json!({"command":"describe_command","command_name":"inspect_document_path"});
    }
    if name == "inspect_document_path" {
        description["execution"] = json!({"read_only":true,"published":false,"executor":"cpu_diagnostic","requires_ordinary_session":true,"source":"published active program; prepared candidates are excluded","guards":["expected_document_id","expected_revision"]});
        description["example"] = json!({"command":"inspect_document_path","expected_document_id":"current document_id","expected_revision":1,"name":"path","distances":[0.0]});
        description["example_requirements"] = json!(
            "Use the identity and revision returned by load or inspect and a path step name in the active ordinary program. For prospective programs use inspect_program_path with an explicit program. This is authored f64 sampled-path inspection, not consumer mesh fidelity verification."
        );
    }
    if name == "assess_uv_quality" {
        description["result_payload_scope"] = json!("complete result object");
        description["execution"] = crate::capabilities::uv_quality();
    }
    if name == "verify_export" {
        description["checkers"] = crate::export_checks::contracts();
        description["example"] = json!({"command":"verify_export","request":{"checker":"obj","path":"model.obj","options":{"expected":{"topology":{"closed":true}}}}});
        description["result_contract"] = json!({"report":"checker-specific evidence; inspect report.ok where present","executor":"cpu_export_diagnostic","read_only":true,"published":false});
    }
    if matches!(name, "verify_export" | "measure_geometry") {
        description["execution"] = json!({"read_only":true,"published":false,"executor":"cpu_geometry_diagnostic","requires_ordinary_session":name == "measure_geometry","guide":"docs/rust-geometry-checks.md"});
        description["payload_field"] = if name == "verify_export" {
            json!("report")
        } else {
            Value::Null
        };
    }
    if name == "apply" {
        description["response_detail"] = json!({"default":"full","full":"unchanged complete commit receipt","compact":{"shape":"same bounded receipt summary as compact commit","receipt_fields":["request_id","revision","backend","replayed","outputs","provenance_count","goals"],"difference":null,"difference_policy":"no private comparison retained for immediate apply; no source snapshots are taken solely for reporting","detail_limit":64},"replay":"detail is outside retained document commands and request identity; an old replay receipt keeps its original revision while top-level current_revision is authoritative"});
        description["example"] = json!({"command":"apply","detail":"compact","request_id":"box-example","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}}]});
    }
    if name == "search_operations" {
        description["execution"] = json!({"read_only":true,"published":false,"scope":"ordinary direct operations, documented program forms, typed nested profile-shape alternatives","matching":"deterministic canonical token search; never alias resolution, request rewriting or execution"});
        description["limits"] = json!({"query_bytes":64,"query_characters":"ASCII words/digits/space/_/-","default_results":6,"maximum_results":8,"maximum_response_bytes":8192});
        description["example"] = json!({"command":"search_operations","query":"circle","limit":6});
        description["result_contract"] = json!({"results":"canonical operation, scope, matched_field/matched_value and compact describe_operation next_request","ordering":"deterministic relevance then canonical operation/scope/field/value","nested_shapes":"for example circle is a ProfileShape kind inside define_profile.outer, not a global operation; variant_required_fields lists the actual shape's required fields excluding kind; field summaries are not executable syntax"});
    }
    if name == "inspect" {
        description["response_detail"] = json!({"default":"full","full":"unchanged ordinary document and mesh inspection","compact":"exact compact-load status shape: identity/revision, stored mesh counts, bounded program controls and step_count, history flags and named-object counts; no geometry or action payload arrays"});
        description["execution"] = json!({"read_only":true,"published":false,"requires_ordinary_session":true,"compact":"stored metadata only; no triangulation or file I/O"});
        description["example"] = json!({"command":"inspect","detail":"compact"});
        description["next_requests"] = json!([{"command":"describe_command","command_name":"inspect_program","detail":"compact"},{"command":"describe_command","command_name":"inspect_face","detail":"compact"}]);
    }
    if name == "load" {
        description["response_detail"] = json!({
            "default":"full","full":"ordinary document inspection",
            "compact":{
                "fields":["detail","document_id","revision","can_undo","can_redo","history_base_revision","retired_request_count","mesh","program","selection_count","output_role_count","component_count"],
                "mesh":"stored vertex, edge and face counts",
                "component_count":"number of named document components",
                "program":"null when no program is active, otherwise version, parameters keyed by name with current value/min/max, and step_count",
                "parameter_limit":mesh_document::program::MAX_PARAMETERS
            },
            "inspection_command":"inspect",
            "status_request":{"command":"inspect","detail":"compact"},
            "program_inspection":{"command":"inspect_program","describe":{"command":"describe_command","command_name":"inspect_program"},"default":"compact","guards":["expected_document_id","expected_revision"]},
            "validation":"both details use identical native checksum, capability, replay and state validation before replacement",
            "revision":"expected_revision guards the current session before file I/O; result revision belongs to the loaded document",
            "recovery":"retained checkpoint history and replay semantics are unchanged; successful load invalidates pending previews"
        });
    }
    if matches!(name, "save_compact" | "save_with_dimension_target") {
        description["checkpoint"] = json!({"history_policy":"full","historical_replay_retained":true,"encoding":"compact_json","checkpoint_bytes":67108864,"load_command":"load","live_document_unchanged":true,"schema_and_checksum":"identical to save; no new native capability"});
        description["result_payload_scope"] = json!("complete result object");
    }
    if matches!(name, "save_with_dimension_target" | "read_dimension_target") {
        description["dimension_target"] = crate::capabilities::dimension_target();
        description["result_payload_scope"] = json!("complete result object");
    }
    if name.starts_with("asset_") {
        description["execution"] = crate::local_parts_session::metadata(false);
        description["result_payload_scope"] = json!("complete result object");
        description["payload_field"] = Value::Null;
    }
    if matches!(
        name,
        "asset_inspect_path_pattern" | "asset_apply" | "asset_preview"
    ) {
        description["analytic_clothoid_patterns"] = analytic_clothoid_pattern_contract();
    }
    if name == "asset_prepare" {
        description["execution"]["published"] = json!(false);
        description["execution"]["request_ledger"] = json!("unchanged");
        description["execution"]["commit_token"] =
            json!("session-scoped token; one pending candidate");
    }
    if name == "asset_commit" {
        description["execution"]["executor"] =
            json!("retained validated candidate publication; no geometry execution");
    }
    if name == "asset_preview" {
        description["execution"]["read_only"] = json!(true);
        description["execution"]["published"] = json!(false);
        description["execution"]["request_ledger"] = json!("unchanged");
        description["execution"]["commit_token"] = Value::Null;
    }
    if matches!(
        name,
        "asset_inspect_clearance"
            | "asset_inspect_subassemblies"
            | "asset_inspect_path_pattern"
            | "asset_inspect_closed_path_pattern"
            | "asset_inspect_surface_pattern"
            | "asset_inspect_surface_sockets"
    ) {
        description["execution"]["read_only"] = json!(true);
        description["execution"]["published"] = json!(false);
        description["execution"]["executor"] = json!("cpu_diagnostic");
        description["execution"]["request_ledger"] = json!("unchanged");
    }
    if name == "generate_lods" {
        description["payload_field"] = json!("lods");
        description["result_schema_with_assessment"] =
            serde_json::to_value(schemars::schema_for!(AssessedLodResult))?;
        description["execution"] = json!({"read_only":true,"executor":"cpu_asset_derivation","requires_ordinary_session":true,"options_and_assessment_omitted":"legacy midpoint behavior and payload","options_method":"midpoint, qem, or quad_aware","max_error":"original cluster vertex displacement, not surface Hausdorff error","assessment":"optional source preflight before reduction, then sampled source/LOD measurement; returns feasibility and assessments alongside lods; omitted options use midpoint QualityLod reports","feasibility":"conservative diagnostic; does not short circuit reduction","quality_measurement":"explicit optional thresholds; absent thresholds are not_evaluated; sampled_not_certified","independent_outcomes":["target_reached","geometry_valid","sampled_quality"],"guide":"docs/lod-diagnostics.md"});
        description["execution"]["collapse_fidelity"] = json!({
            "methods": ["qem", "quad_aware"],
            "ranking": ["normal_weight", "uv_weight"],
            "limits": ["max_normal_deviation_degrees", "max_uv_stretch"],
            "report_only_option": "report_fidelity",
            "scope": "affected surviving represented triangles against their immutable source triangles",
            "guide": "docs/lod-fidelity.md"
        });
        description["execution"]["quality_guard"] = json!({
            "option": "quality_limits",
            "methods": ["qem", "quad_aware"],
            "scope": "whole represented triangle shape and bidirectional finite surface samples against the immutable original source, including deleted triangles",
            "source_policy": "reject source or prepared baseline failing explicit limits",
            "candidate_policy": "check after existing guards; retain the last passing mesh",
            "evaluation_budget": "max_evaluations defaults to 128, range 1..4096; exhaustion stops with quality_work_budget",
            "measurement": "sampled_not_certified; target attainment and quality pass are independent",
            "guide": "docs/lod-fidelity.md"
        });
    }
    if name == "verify_quality_lod_export" {
        description["payload_field"] = Value::Null;
        description["result_payload_scope"] = json!("complete result object");
        description["execution"] = json!({"requires_ordinary_session":true,"document_changed":false,"read_only":true,"writes_file":false,"executor":"cpu_asset_derivation","revision_guard":"expected_revision checked before any file I/O","request_ledger":"unchanged","input":"existing regular GLB, bounded to 64 MiB; no implicit URI fetch","uv_quality":"optional options.uv_quality checks all faces of the final LOD before saved-byte fidelity checks","acceptance":"pipeline accepted, requested UV limits passed and saved GLB geometry/count and owned attribute/material/texture/layout fidelity checks passed","quality_scope":"sampled_not_certified","guide":"docs/quality-lod-export.md"});
    }
    if name == "export_quality_lod" {
        description["payload_field"] = Value::Null;
        description["result_payload_scope"] = json!("complete result object");
        description["execution"] = json!({"requires_ordinary_session":true,"document_changed":false,"writes_file":true,"executor":"cpu_asset_derivation","revision_guard":"expected_revision must equal current ordinary revision","request_ledger":"unchanged","quality_scope":"sampled_not_certified","publication":"single complete GLB, atomic no-clobber; existing paths including symlinks reject","uv_quality":"optional options.uv_quality checks all faces of the final LOD before encoding","acceptance":"pipeline accepted, requested UV limits passed, Rust GLB geometry/count check and owned GLB attribute/tangent/PBR/texture-reference/material/layout fidelity check passed","evaluation_budget":"limits.max_evaluations per stage; excludes preflights and final original-source inspection","guide":"docs/quality-lod-export.md"});
    }
    if matches!(name, "export_quality_lod" | "verify_quality_lod_export") {
        description["execution"]["texture_files"] = json!({"mapping":"exact authored TextureReference.uri to explicit local PNG path, resolved from CLI working directory", "limits":"16 inputs, 8 MiB each, 32 MiB total, 4096 pixels per side, 33554432 decoded pixels total", "validation":"static PNG; exact used URI set; exact embedded bytes checked, not visual correctness", "io":"revision checked before bounded regular-file reads; read errors precede derivation; no automatic URI fetch or network"});
    }
    if name == "derive_quality_lod" {
        description["payload_field"] = Value::Null;
        description["result_payload_scope"] = json!("complete result object");
        description["execution"] = json!({"requires_ordinary_session":true,"read_only":true,"published":false,"executor":"cpu_asset_derivation","revision_guard":"expected_revision must equal current ordinary revision","request_ledger":"unchanged","quality_scope":"sampled_not_certified","immutable_reference":"original current document mesh for final quality and protected-attribute checks","stage_boundary":"optional triangle flips precede repair and reduction; each uses fresh stage-local references and clusters","evaluation_budget":"limits.max_evaluations per stage, default 128, range 1..4096; excludes preflights and final original-source inspection","acceptance":"repair success, target attainment, original-source quality and protected attributes must all pass","guide":"docs/quality-lod-pipeline.md"});
    }
    if matches!(
        name,
        "derive_quality_lod" | "export_quality_lod" | "verify_quality_lod_export"
    ) {
        description["execution"]["triangle_repair"] = json!({
            "option": if name != "derive_quality_lod" { "options.pipeline.triangle_repair" } else { "options.triangle_repair" },
            "default": "omitted preserves legacy repair then reduction",
            "order": "optional triangle flips, source repair, reduction",
            "budgets": "max_flips defaults to 32, range 0..256; max_attempts defaults to 256, range 0..4096",
            "limits": "inherits exact pipeline limits; nested limits are rejected",
            "continuation": "best-effort triangle mesh feeds source repair even when triangle repair success is false",
            "result": "optional full triangle_repair report and mesh",
            "acceptance": "final quality and protected attributes compare against the original source; triangle-stage success is not independently required"
        });
    }
    if name == "repair_triangle_quality" {
        description["payload_field"] = Value::Null;
        description["result_payload_scope"] = json!("complete result object");
        description["execution"] = json!({"requires_ordinary_session":true,"read_only":true,"published":false,"executor":"cpu_asset_derivation","revision_guard":"expected_revision must equal current ordinary revision","request_ledger":"unchanged","quality_scope":"sampled_not_certified","scope":"count-preserving edge rotations on exact planar two-triangle charts with exact affine UV/color fields","immutable_reference":"original current document mesh","budgets":"max_flips defaults to 32, cap 256; max_attempts defaults to 256, cap 4096; limits.max_evaluations bounds quality evaluations","guide":"docs/triangle-quality-repair.md"});
    }
    if name == "repair_mesh_quality" {
        description["payload_field"] = Value::Null;
        description["result_payload_scope"] = json!("complete result object");
        description["execution"] = json!({"requires_ordinary_session":true,"read_only":true,"published":false,"executor":"cpu_asset_derivation","revision_guard":"expected_revision must equal current ordinary revision","request_ledger":"unchanged","quality_scope":"sampled_not_certified","minimum_triangles":"hard floor; stop at first quality pass","independent_outcomes":["report.success","report.reduction.floor_reached","report.reduction.termination"],"immutable_reference":"original current document mesh","stage_boundary":"later LOD uses the repaired reference and fresh clusters; independently assess final geometry against the original source; no composite original displacement guarantee","guide":"docs/quality-repair.md"});
    }
    if matches!(name, "inspect_document_path" | "inspect_program_path") {
        description["parameterization"] = path_parameterization_contract();
    }
    if matches!(name, "asset_load" | "asset_inspect") {
        description["response_detail"] = crate::local_parts_session::inspection_detail_contract();
        description["part_program_lookup"] = json!({"command":"describe_command","command_name":"asset_inspect_part_program","detail":"compact"});
    }
    if name == "asset_inspect_part_program" {
        description["source"] = json!({"scope":"published part in the identified asset revision","default":"compact","compact":"parameter values and bounds, ordered step names and resource kinds","full":"complete authored program definition","baked":"source.program is null","identity":"source contains the part document identity and revision"});
    }
    asset_part_path_guidance(&mut description, name);
    if name == "inspect_lod_feasibility" {
        description["payload_field"] = json!("report");
        description["max_error"] = lod_feasibility_max_error_contract();
        description["example"] = json!({"command":"inspect_lod_feasibility","targets":[60,40],"method":"qem","max_error":0.01});
        description["execution"] = json!({"read_only":true,"executor":"cpu_asset_derivation","requires_ordinary_session":true,"published":false,"default_method":"midpoint","scope":"necessary triangle floor from protected features and optional original-cluster displacement bounds","guide":"docs/lod-diagnostics.md"});
    }
    if name == "inspect_attribute_preservation" {
        description["payload_field"] = json!("report");
        description["execution"] = json!({"requires_ordinary_session":true,"read_only":true,"executor":"cpu_diagnostic","published":false,"revision_guard":"expected_revision must equal current ordinary revision, including supplied candidates","reference":"explicit immutable ordinary PolyMesh; exact numeric-ID correspondence required, no spatial registration","candidate":"optional immutable PolyMesh; omitted uses current document","candidate_scope":["prepared","provided","current_document"],"token":"optional exact retained prepared candidate token; mutually exclusive with candidate; current and token base revisions must match expected_revision; echoed in response","scope":"exact authored attribute preservation on surviving identity domains, not geometric fidelity or visual acceptance","guide":"docs/attribute-preservation.md"});
    }
    if name == "inspect_mesh_quality" {
        description["payload_field"] = json!("report");
        description["execution"] = json!({"requires_ordinary_session":true,"read_only":true,"executor":"cpu_diagnostic","published":false,"revision_guard":"expected_revision must equal current ordinary revision","reference":"explicit immutable represented PolyMesh; no registration or implicit baseline","reference_scope":"sampled_not_certified","geometric_validation":"topology, attributes and triangulation only; no intersection audit","guide":"docs/mesh-quality.md"});
    }
    if name == "precise_inspect_section" {
        description["execution"] = json!({"requires_precise_session":true,"read_only":true,"executor":"cpu_inspection","published":false,"revision_guard":"expected_revision must equal current precise revision","target":"count-checked complete closed oriented face components","result":"frame, ordered world-space outer/hole loops, constructor-usable local f64 ProfileSource and source face ancestry","reuse_domain":"exact-collinear construction stations removed; each region has at most 64 total outer and hole physical corners and at most 16 holes","profile_attributes":"geometry-only resource: material 0, flat shading, no colors or UV1; semantic hole names are section_hole_I in ordered loop correspondence"});
    }
    if matches!(
        name,
        "precise_apply" | "precise_prepare" | "precise_inspect_features"
    ) {
        description["feature_stack"] = crate::precise_session::feature_stack_metadata();
    }
    if name == "asset_apply" {
        asset_apply_followups(&mut description);
    }
    asset_checkpoint_guidance(&mut description, name);
    Ok(description)
}

#[cfg(test)]
mod precise_reconstruction_discovery_tests {
    use super::*;
    #[test]
    fn fit_job_schema_resolves_every_local_reference_and_types_observations() {
        fn check_refs(value: &Value, root: &Value) {
            match value {
                Value::Object(map) => {
                    if let Some(reference) = map.get("$ref").and_then(Value::as_str) {
                        assert!(
                            reference.starts_with('#'),
                            "unexpected external reference {reference}"
                        );
                        assert!(
                            root.pointer(&reference[1..]).is_some(),
                            "unresolved {reference}"
                        );
                    }
                    for value in map.values() {
                        check_refs(value, root);
                    }
                }
                Value::Array(values) => {
                    for value in values {
                        check_refs(value, root);
                    }
                }
                _ => (),
            }
        }
        for command in [
            "precise_start_surface_fit",
            "precise_poll_surface_fit",
            "precise_cancel_surface_fit",
        ] {
            let response = describe_command(command).unwrap();
            let schema = &response["result_payload_schema"];
            check_refs(schema, schema);
            let definitions = schema["$defs"].as_object().unwrap();
            let observation = definitions
                .values()
                .find(|v| {
                    v["properties"]["projected_residual"].is_object()
                        && v["properties"]["phase"].is_object()
                })
                .unwrap();
            for field in [
                "phase",
                "work",
                "rejection",
                "iteration",
                "block",
                "attempt",
            ] {
                assert!(
                    observation["properties"][field].is_object(),
                    "missing observation {field}"
                );
            }
            let state = definitions
                .values()
                .find(|v| v["properties"]["last_rejection"].is_object())
                .unwrap();
            for field in ["progress", "last_rejection", "report"] {
                assert!(
                    state["properties"][field].to_string().contains("$ref"),
                    "untyped {field}"
                );
            }
            assert!(schema["properties"]["target"].to_string().contains("$ref"));
            assert!(
                schema["properties"]["operation"]
                    .to_string()
                    .contains("$ref")
            );
        }
    }
    #[test]
    fn precise_fit_discovery_keeps_typed_inspections_and_no_legacy_preflight() {
        let description = describe_operation("subdivision_surface_fit").unwrap();
        assert_eq!(description["requires_precise_session"], true);
        assert_eq!(description["preflight_supported"], false);
        assert!(description["schemas"]["operation"].is_object());
        assert!(description["schemas"]["selection_operation"].is_object());
        assert!(description["schemas"]["program_edit"].is_null());
        for command in [
            "precise_inspect_surface_fit",
            "precise_inspect_surface_fit_conflicts",
            "precise_start_surface_fit",
            "precise_poll_surface_fit",
            "precise_cancel_surface_fit",
            "precise_inspect_influence",
        ] {
            let response = describe_command(command).unwrap();
            assert!(response["request_schema"].is_object());
            assert!(response["result_payload_schema"].is_object());
            if command.starts_with("precise_inspect_") {
                assert_eq!(response["payload_field"], "report");
            } else {
                assert!(response["payload_field"].is_null());
            }
        }
        let influence = describe_command("precise_inspect_influence").unwrap();
        assert!(influence["result_payload_schema"]["properties"]["samples"].is_object());
    }
}

#[cfg(test)]
mod task_discovery_tests {
    use super::*;

    #[test]
    fn unknown_command_task_hints_are_bounded_and_conservative() {
        for name in ["set_program", "update_program_parameters"] {
            let error = describe_command(name).unwrap_err();
            let diagnostic = crate::protocol::diagnostic(error.as_ref());
            assert_eq!(diagnostic["code"], "unknown_command");
            assert_eq!(
                diagnostic["next_request"],
                json!({"command":"describe_task","task":"editable_program"})
            );
            assert_eq!(diagnostic["task_discovery"], task_catalog());
            assert!(diagnostic.to_string().len() < 2500);
            if name == "set_program" {
                assert!(diagnostic.get("task_suggestion").is_none());
                assert!(diagnostic["example_request"].is_object());
            } else {
                assert_eq!(diagnostic["task_suggestion"]["read_only"], true);
                assert_eq!(
                    diagnostic["task_suggestion"]["matched_tokens"],
                    json!(["program"])
                );
                assert!(diagnostic.get("example_request").is_none());
            }
        }
        for name in [
            "made_up_xyz",
            "program_box",
            "with",
            "precise_update_program",
            "asset_update_program",
        ] {
            let error = describe_command(name).unwrap_err();
            let diagnostic = crate::protocol::diagnostic(error.as_ref());
            assert!(
                diagnostic.get("next_request").is_none(),
                "{name}: {diagnostic}"
            );
            assert!(diagnostic.get("task_suggestion").is_none());
        }
        assert!(unique_task_token_match(&"program_".repeat(20)).is_none());
        assert!(unique_task_token_match("program_é").is_none());
    }

    #[test]
    fn editable_program_compact_followups_execute_and_tag_sessions() {
        let task = describe_task("editable_program").unwrap();
        let requests = task["next_requests"].as_array().unwrap();
        assert!(requests.iter().any(|r| r == &json!({"command":"describe_command","command_name":"define_program","scope":"transaction","detail":"compact"})));
        assert!(requests.iter().any(|r| r == &json!({"command":"describe_command","command_name":"set_parameters","scope":"transaction","detail":"compact"})));
        for mode in ["ordinary", "precise", "asset"] {
            let mut session = crate::Session::new(true).unwrap();
            if mode != "ordinary" {
                session
                    .execute(
                        serde_json::from_value(
                            json!({"command":format!("{mode}_begin"),"expected_revision":0}),
                        )
                        .unwrap(),
                    )
                    .unwrap();
            }
            let routed = session
                .execute(
                    serde_json::from_value(
                        json!({"command":"describe_task","task":"editable_program"}),
                    )
                    .unwrap(),
                )
                .unwrap();
            assert_eq!(routed["session_mode"], mode);
            assert_eq!(routed["applicable"], mode == "ordinary");
            for request in requests {
                assert_eq!(request["detail"], "compact");
                let response = session
                    .execute(serde_json::from_value(request.clone()).unwrap())
                    .unwrap();
                assert_eq!(response["detail"], "compact");
                if request["scope"] == "transaction" {
                    assert_eq!(response["scope"], "transaction");
                    assert_eq!(response["applicable"], mode == "ordinary");
                }
            }
            assert_eq!(session.document.revision(), 0);
            assert!(session.document.mesh().faces.is_empty());
            assert!(session.pending.is_empty());
        }
        let mut session = crate::Session::new(true).unwrap();
        session
            .execute(serde_json::from_value(task["example_request"].clone()).unwrap())
            .unwrap();
        session.execute(serde_json::from_value(json!({"command":"apply","expected_revision":1,"request_id":"task-parameter-edit","commands":[task["example_document_commands"][1].clone()]})).unwrap()).unwrap();
        assert_eq!(session.document.revision(), 2);
        assert_eq!(
            session
                .document
                .mesh()
                .vertices
                .values()
                .map(|v| v[0])
                .fold(f32::NEG_INFINITY, f32::max),
            2.5
        );
    }

    #[test]
    fn reduction_recovery_eight_rejected_names_and_ambiguity_stay_read_only() {
        let mut cases = Vec::new();
        for name in ["decimate", "reduce", "simplify"] {
            cases.push((
                name,
                describe_operation(name).unwrap_err(),
                "unknown_operation",
            ));
        }
        for name in [
            "reduce",
            "derive_lod",
            "inspect_lod",
            "derive_lod_level",
            "lod",
        ] {
            cases.push((name, describe_command(name).unwrap_err(), "unknown_command"));
        }
        for (name, error, code) in cases {
            let diagnostic = crate::protocol::diagnostic(error.as_ref());
            assert_eq!(diagnostic["code"], code);
            let hints = diagnostic["recovery_hints"].as_array().unwrap();
            assert_eq!(hints.len(), if name == "simplify" { 2 } else { 1 });
            assert!(
                hints.iter().any(|h| h["next_request"]
                    == json!({"command":"describe_task","task":"reduce_mesh"}))
            );
            assert!(hints.iter().all(|h| h["read_only"] == true));
            assert!(diagnostic.to_string().len() < 8192);
            if name == "simplify" {
                assert!(diagnostic.get("next_request").is_none());
                assert!(diagnostic["ambiguity"].is_string());
                assert!(hints.iter().any(|h|h["next_request"]==json!({"command":"describe_operation","operation":"derive_path","detail":"compact"})));
            }
        }
        for name in [
            "mesh",
            "reduce_shader",
            "decimate_texture",
            "simplify_texture",
            "reduce_path",
            "precise_lod",
            "asset_reduce",
        ] {
            let error = describe_command(name).unwrap_err();
            let diagnostic = crate::protocol::diagnostic(error.as_ref());
            assert!(
                diagnostic.get("recovery_hints").is_none(),
                "{name}: {diagnostic}"
            );
        }
        for name in ["simplify_path", "derive_path"] {
            let error = describe_command(name).unwrap_err();
            let diagnostic = crate::protocol::diagnostic(error.as_ref());
            assert_eq!(
                diagnostic["recovery_hints"][0]["scope"],
                "ordinary_program_action"
            );
            assert_eq!(diagnostic["recovery_hints"].as_array().unwrap().len(), 1);
        }
        let mut existing = json!({"suggestions":[{"operation":"existing"}],"next_request":{"command":"search_operations","query":"existing"}});
        add_reduction_lookup_guidance(&mut existing, "reduce");
        assert_eq!(existing["suggestions"], json!([{"operation":"existing"}]));
        assert_eq!(
            existing["next_request"],
            json!({"command":"search_operations","query":"existing"})
        );
        let mut preferred = json!({"suggestions":[{"operation":"existing"}]});
        add_reduction_lookup_guidance(&mut preferred, "reduce");
        assert!(preferred.get("next_request").is_none());
        assert!(describe_task("decimate").is_err());
        assert!(describe_task("reduce").is_err());
    }

    #[test]
    fn reduce_mesh_task_compact_scoped_followups_and_session_applicability() {
        let task = describe_task("reduce_mesh").unwrap();
        assert!(task.to_string().len() < 4000);
        let requests = task["next_requests"].as_array().unwrap();
        assert_eq!(requests.len(), 2);
        for mode in ["ordinary", "precise", "asset"] {
            let mut session = crate::Session::new(true).unwrap();
            if mode != "ordinary" {
                session
                    .execute(
                        serde_json::from_value(
                            json!({"command":format!("{mode}_begin"),"expected_revision":0}),
                        )
                        .unwrap(),
                    )
                    .unwrap();
            }
            let discovery = session
                .execute(
                    serde_json::from_value(json!({"command":"describe_task","task":"reduce_mesh"}))
                        .unwrap(),
                )
                .unwrap();
            assert_eq!(discovery["read_only"], true);
            assert_eq!(discovery["session_mode"], mode);
            assert_eq!(discovery["applicable"], mode == "ordinary");
            for request in requests {
                assert_eq!(request["scope"], "top_level");
                assert_eq!(request["detail"], "compact");
                let response = session
                    .execute(serde_json::from_value(request.clone()).unwrap())
                    .unwrap();
                assert_eq!(response["detail"], "compact");
                assert_eq!(response["scope"], "top_level");
                if mode == "asset" {
                    assert_eq!(response["asset_scope"]["permitted"], false);
                }
            }
            assert_eq!(session.document.revision(), 0);
            assert!(session.document.mesh().faces.is_empty());
            assert!(session.pending.is_empty());
        }
        let mut session = crate::Session::new(true).unwrap();
        session
            .execute(
                serde_json::from_value(describe_task("box").unwrap()["example_request"].clone())
                    .unwrap(),
            )
            .unwrap();
        let source = session.document.content().clone();
        let revision = session.document.revision();
        for request in [
            json!({"command":"inspect_lod_feasibility","targets":[1],"method":"qem","max_error":10}),
            json!({"command":"generate_lods","targets":[1],"max_error":10,"options":{"method":"qem"}}),
        ] {
            session
                .execute(serde_json::from_value(request).unwrap())
                .unwrap();
        }
        assert_eq!(session.document.content(), &source);
        assert_eq!(session.document.revision(), revision);
        assert!(session.pending.is_empty());
    }

    #[test]
    fn routes_are_compact_exact_and_read_only() {
        let mut session = crate::Session::new(true).unwrap();
        for task in task_catalog()["tasks"].as_array().unwrap() {
            let description = session
                .execute(
                    serde_json::from_value(json!({"command":"describe_task","task":task})).unwrap(),
                )
                .unwrap();
            assert_eq!(description["read_only"], true);
            assert_eq!(description["applicable"], true);
            assert!(description.to_string().len() < 5000);
            for request in description["next_requests"].as_array().unwrap() {
                let request: Request = serde_json::from_value(request.clone()).unwrap();
                session.execute(request).unwrap();
            }
        }
        assert_eq!(session.document.revision(), 0);
        assert!(session.document.mesh().faces.is_empty());
        assert!(session.pending.is_empty());
        assert!(describe_task("invented").is_err());
        for (alias, expected) in [
            ("cube", "box"),
            ("shell", "shell_cavity"),
            ("program", "editable_program"),
            ("obj", "triangulated_obj_export"),
        ] {
            assert_eq!(describe_task(alias).unwrap()["task"], expected);
        }
        let error = describe_operation("box").unwrap_err();
        assert_eq!(
            crate::protocol::diagnostic(error.as_ref())["next_request"],
            json!({"command":"describe_task","task":"box"})
        );
    }

    #[test]
    fn task_reflection_and_nonordinary_sessions_are_explicit() {
        let schema = describe_command("describe_task").unwrap();
        assert!(!schema["request_schema"].is_null());
        for mode in ["asset_begin", "precise_begin"] {
            let mut session = crate::Session::new(true).unwrap();
            session
                .execute(
                    serde_json::from_value(json!({"command":mode,"expected_revision":0})).unwrap(),
                )
                .unwrap();
            let response = session
                .execute(
                    serde_json::from_value(json!({"command":"describe_task","task":"box"}))
                        .unwrap(),
                )
                .unwrap();
            assert_eq!(response["applicable"], false);
            assert_ne!(response["session_mode"], "ordinary");
        }
        for alias in ["set_program", "profile_solid", "export"] {
            let error = describe_command(alias).unwrap_err();
            assert_eq!(
                crate::protocol::diagnostic(error.as_ref())["next_request"]["command"],
                "describe_task"
            );
        }
    }

    #[test]
    fn typed_lookup_construction_examples_execute_in_fresh_ordinary_sessions() {
        for aliases in [
            &["box", "cube", "create_box"][..],
            &["profile_solid", "profile_with_holes", "holes"][..],
            &[
                "program",
                "set_program",
                "define_program",
                "editable_program",
            ][..],
        ] {
            for alias in aliases {
                let task = task_for_alias(alias).unwrap();
                let mut errors =
                    vec![(describe_operation(alias).unwrap_err(), "unknown_operation")];
                if *alias == "define_program" {
                    assert_eq!(describe_command(alias).unwrap()["scope"], "transaction");
                } else {
                    errors.push((describe_command(alias).unwrap_err(), "unknown_command"));
                }
                for (error, code) in errors {
                    let diagnostic = crate::protocol::diagnostic(error.as_ref());
                    assert_eq!(diagnostic["code"], code);
                    assert_eq!(
                        diagnostic["next_request"],
                        json!({"command":"describe_task","task":task})
                    );
                    assert_eq!(
                        diagnostic["example_request"],
                        describe_task(task).unwrap()["example_request"]
                    );
                    let usage = diagnostic["example_request_usage"].as_str().unwrap();
                    assert!(usage.contains("fresh ordinary session"));
                    assert!(usage.contains("not an automatic retry"));
                    let mut session = crate::Session::new(true).unwrap();
                    let request: Request =
                        serde_json::from_value(diagnostic["example_request"].clone()).unwrap();
                    session.execute(request).unwrap();
                    assert_eq!(session.document.revision(), 1);
                    assert!(!session.document.mesh().faces.is_empty());
                    if task == "profile_with_holes" {
                        assert!(
                            session
                                .document
                                .mesh()
                                .faces
                                .values()
                                .any(|face| !face.hole_names.is_empty())
                        );
                    }
                }
            }
        }
        // "profile" has a real program-action description in operation discovery.
        // Only its command lookup should route through the construction diagnostic.
        assert!(describe_operation("profile").unwrap()["schemas"]["program_action"].is_object());
        let error = describe_command("profile").unwrap_err();
        assert_eq!(
            crate::protocol::diagnostic(error.as_ref())["example_request"],
            describe_task("profile_with_holes").unwrap()["example_request"]
        );
        for alias in ["shell", "through_hole", "obj"] {
            for error in [
                describe_operation(alias).unwrap_err(),
                describe_command(alias).unwrap_err(),
            ] {
                let diagnostic = crate::protocol::diagnostic(error.as_ref());
                assert!(diagnostic["next_request"].is_object());
                assert!(diagnostic.get("example_request").is_none());
            }
        }
        for error in [
            describe_operation("invented").unwrap_err(),
            describe_command("invented").unwrap_err(),
        ] {
            let diagnostic = crate::protocol::diagnostic(error.as_ref());
            assert!(diagnostic.get("next_request").is_none());
            assert!(diagnostic.get("example_request").is_none());
        }
    }

    #[test]
    fn published_program_examples_execute_and_regenerate() {
        let mut session = crate::Session::new(true).unwrap();
        let discovery = describe_task("editable_program").unwrap();
        for (revision, command) in discovery["example_document_commands"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            let request: Request = serde_json::from_value(json!({"command":"apply","expected_revision":revision,"request_id":format!("example-{revision}"),"commands":[command]})).unwrap();
            session.execute(request).unwrap();
        }
        assert_eq!(session.document.revision(), 2);
        let mut direct_box = crate::Session::new(true).unwrap();
        direct_box
            .execute(
                serde_json::from_value(describe_task("box").unwrap()["example_request"].clone())
                    .unwrap(),
            )
            .unwrap();
        assert_eq!(direct_box.document.mesh().faces.len(), 6);
        let mut plate = crate::Session::new(true).unwrap();
        let steps = describe_task("profile_with_holes").unwrap()["example_program_steps"].clone();
        let request = serde_json::from_value(json!({"command":"apply","request_id":"plate","expected_revision":0,"commands":[{"command":"define_program","program":{"version":1,"parameters":{},"steps":steps}}]})).unwrap();
        plate.execute(request).unwrap();
        assert_eq!(plate.document.revision(), 1);
        assert!(
            plate
                .document
                .mesh()
                .faces
                .values()
                .any(|face| !face.hole_names.is_empty())
        );
        let _: Request = serde_json::from_value(
            describe_task("triangulated_obj_export").unwrap()["example_request"].clone(),
        )
        .unwrap();
    }
}

#[cfg(test)]
mod compact_discovery_tests {
    use super::*;

    #[test]
    fn compact_arc_has_bounded_fields_contract_and_inspection_route() {
        let description = describe_operation_compact("define_arc").unwrap();
        assert_eq!(description["detail"], "compact");
        assert!(description.get("schemas").is_none());
        assert_eq!(description["fields"]["radius"]["units"], "model units");
        assert_eq!(
            description["fields"]["segments_per_quarter"]["maximum"],
            128
        );
        assert_eq!(description["inspection"]["command"], "inspect_program_path");
        assert_eq!(description["contract"]["example"]["kind"], "define_arc");
        assert_eq!(description["full_description"]["detail"], "full");
    }

    #[test]
    fn compact_geometry_preserves_roles_limits_and_unknown_rejection() {
        let description = describe_operation_compact("extrude").unwrap();
        assert_eq!(
            description["contract"],
            mesh_document::schema::contracts()["extrude"]
        );
        assert_eq!(
            description["example_fields"]["parameters"]["offset"]["example_length"],
            3
        );
        assert!(describe_operation_compact("invented").is_err());
    }

    #[test]
    fn discovery_detail_is_opt_in_and_strict() {
        let request: Request =
            serde_json::from_value(json!({"command":"describe_operation","operation":"extrude"}))
                .unwrap();
        assert!(matches!(
            request,
            Request::DescribeOperation {
                detail: crate::protocol::ResponseDetail::Full,
                ..
            }
        ));
        let request: Request = serde_json::from_value(
            json!({"command":"describe_operation","operation":"extrude","detail":"compact"}),
        )
        .unwrap();
        assert!(matches!(
            request,
            Request::DescribeOperation {
                detail: crate::protocol::ResponseDetail::Compact,
                ..
            }
        ));
        assert!(
            serde_json::from_value::<Request>(
                json!({"command":"describe_operation","operation":"extrude","detail":"unknown"})
            )
            .is_err()
        );
    }
}

fn path_parameterization_contract() -> Value {
    json!({
        "default":"sampled polyline chord distances; omitted request and result remain unchanged",
        "opt_in":["ideal_clothoid_arclength", "ideal_arc_arclength"],
        "source":"direct same-scope define_clothoid or define_arc respectively; derived, joined, sampled and other sources reject",
        "result":"original authored f64 points, ideal length (input clothoid length or radius * abs(sweep_degrees).to_radians()) and analytic samples; report.parameterization appears only on opt-in",
        "distances":"0..=ideal length, at most513 finite values; arbitrary caller order and duplicates preserved",
        "scope":"read-only CPU diagnostic; no publication or implied consumer mesh fidelity"
    })
}

#[cfg(test)]
mod borrowed_operation_contract_tests {
    use super::*;
    #[test]
    fn borrowed_operation_contracts_compact_full_current_names_and_unknown_wire_match() {
        for name in [
            "extrude",
            "copy_face_region",
            "attributed_boolean_solid",
            "inset_perforated_surface_region",
            "define_arc",
            "attributed_boolean_body",
        ] {
            let compact = describe_operation_compact(name).unwrap();
            let full = describe_operation(name).unwrap();
            assert_eq!(compact["contract"], full["contract"]);
            assert_eq!(
                compact["example_fields"],
                compact_example_fields(&full["contract"]["example"])
            );
            assert!(compact.get("schemas").is_none());
            let expected = compact.clone();
            let mut private = compact;
            private["contract"]["example"] = Value::Null;
            assert_ne!(private, expected);
            assert_eq!(describe_operation_compact(name).unwrap(), expected);
        }
        assert_eq!(
            describe_operation_compact("not_an_operation")
                .unwrap_err()
                .to_string(),
            r#"unknown operation "not_an_operation""#
        );
    }
}
