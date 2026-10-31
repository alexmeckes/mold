//! Bounded discovery and observation for controllers; no implicit mutation or retry.
use crate::{Result, character, protocol::Request};
use mesh_document::{Content, Document, EntityRef, SelectionOperation, program::Target};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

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
pub fn describe_operation(operation: &str) -> Result<Value> {
    let mut result = mesh_document::schema::describe_operation(operation)?;
    if mesh_document::schema::program_resource_contracts()
        .get(operation)
        .is_some()
    {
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
            "define_path" | "sample_curve_path" | "derive_path" | "join_paths"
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
    let surface = serde_json::to_value(schemars::schema_for!(character::SurfaceRequest))?;
    let inspector = format!("inspect_{operation}");
    result["schemas"]["inspection_request"] =
        mesh_document::schema::focused_schema(&surface, "kind", &inspector).unwrap_or(Value::Null);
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
    result["schemas"]["commit_receipt"] =
        serde_json::to_value(schemars::schema_for!(mesh_document::CommitReceipt))?;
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
pub fn describe_command(name: &str) -> Result<Value> {
    let schema = serde_json::to_value(schemars::schema_for!(Request))?;
    let request = mesh_document::schema::focused_schema(&schema, "command", name)
        .ok_or("unknown command name")?;
    let response = match name {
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
        "inspect_program_path" => serde_json::to_value(schemars::schema_for!(
            mesh_document::program_paths::PathReport
        ))?,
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
        "inspect_preview" => serde_json::to_value(schemars::schema_for!(
            mesh_document::guards::DifferenceReport
        ))?,
        "apply" | "commit" => {
            serde_json::to_value(schemars::schema_for!(mesh_document::CommitReceipt))?
        }
        _ => Value::Null,
    };
    let mut description = json!({"schema_version":1,"command":name,"request_schema":request,"result_payload_schema":response,"payload_field":match name {"precise_inspect_section"|"precise_inspect_features"|"inspect_program_profile"|"inspect_program_open_section"|"inspect_program_path"|"inspect_program_curve"|"save_current"|"inspect_surface_support"|"inspect_assembly_clearance"|"precise_export_glb"|"precise_inspect_influence"|"precise_inspect_surface_fit"|"precise_inspect_surface_fit_conflicts"|"preflight"=>Some("report"),"inspect_preview"=>Some("difference"),"apply"|"commit"=>Some("receipt"),_=>None},"response_envelope":"ok:true,result or ok:false,error,diagnostic,revision; null payload schema means not yet published"});
    if name == "precise_inspect_section" {
        description["execution"] = json!({"requires_precise_session":true,"read_only":true,"executor":"cpu_inspection","published":false,"revision_guard":"expected_revision must equal current precise revision","target":"count-checked complete closed oriented face components","result":"frame, ordered world-space outer/hole loops, constructor-usable local f64 ProfileSource and source face ancestry","reuse_domain":"exact-collinear construction stations removed; each region has at most 64 total outer and hole physical corners and at most 16 holes","profile_attributes":"geometry-only resource: material 0, flat shading, no colors or UV1; semantic hole names are section_hole_I in ordered loop correspondence"});
    }
    if matches!(
        name,
        "precise_apply" | "precise_prepare" | "precise_inspect_features"
    ) {
        description["feature_stack"] = crate::precise_session::feature_stack_metadata();
    }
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
