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
    Ok(result)
}
pub fn describe_command(name: &str) -> Result<Value> {
    let schema = serde_json::to_value(schemars::schema_for!(Request))?;
    let request = mesh_document::schema::focused_schema(&schema, "command", name)
        .ok_or("unknown command name")?;
    let response = match name {
        "resolve_target" => serde_json::to_value(schemars::schema_for!(
            mesh_document::targets::TargetResolution
        ))?,
        "preflight" => serde_json::to_value(schemars::schema_for!(
            mesh_model::diagnostics::PreflightReport
        ))?,
        "inspect_preview" => serde_json::to_value(schemars::schema_for!(
            mesh_document::guards::DifferenceReport
        ))?,
        "apply" | "commit" => {
            serde_json::to_value(schemars::schema_for!(mesh_document::CommitReceipt))?
        }
        _ => Value::Null,
    };
    Ok(
        json!({"schema_version":1,"command":name,"request_schema":request,"result_payload_schema":response,"payload_field":match name {"preflight"=>Some("report"),"inspect_preview"=>Some("difference"),"apply"|"commit"=>Some("receipt"),_=>None},"response_envelope":"ok:true,result or ok:false,error,diagnostic,revision; null payload schema means not yet published"}),
    )
}
