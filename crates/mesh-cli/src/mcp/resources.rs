//! Read-only MCP resources exposing session state, capabilities, and workflow guidance.
use crate::{
    Result, Session,
    protocol::{CapabilitiesDetail, Request, ResponseDetail},
};
use serde_json::{Value, json};

pub(crate) struct ResourceContent {
    pub uri: String,
    pub mime_type: &'static str,
    pub text: String,
}

const WORKFLOW_DOCS: &str = "\
# Geometry Kernel MCP Workflow Guide

## Standard Agent Modeling Loop
1. **Discover** (`discover_operations`): Query canonical operations or inspect the compact `core_v2` catalog and domain packs.
2. **Describe** (`describe_tool_contract`): Fetch the compact or full schema & example for any operation or command before authoring.
3. **Inspect** (`inspect_scene`): Read `status` (compact counts, revision, document_id), `region`, `face`, `section`, `program`, `path`, `history`, `preview`, or `resolve_target`.
4. **Build or Prepare** (`build_primitive`, `prepare_edit`, `define_or_edit_program`): Author edits privately into a session-scoped preview token (with optional `goals` assertions) before publishing.
5. **Visual Verify** (`render_preview`): Render an orthographic PNG (`three_quarter`, `front`, `back`, `left`, `right`, `top`, `bottom`, or 2x2 `quad_sheet`, optional `wireframe`, `annotate`, `labels`, `shading: clay|normals|material`) of either the published scene or a prepared `token`.
6. **Explore Variants in Parallel** (`explore_variants`): Evaluate 2..=8 parameter or command variants in one call, get a labeled PASS/FAIL visual comparison grid PNG, and commit the winning `token` atomically with zero recomputation.
7. **Commit or Discard** (`commit_edit`, `discard_edit`): Publish verified candidates or discard rejected trials. Use `undo_redo` to step history.
8. **Measure & Quality Check** (`measure_geometry`, `check_quality`): Run exact intersections, ray casts, nearest queries, lossless measurement specs, preflight, mesh/UV quality, LOD feasibility, or export verification.
9. **Export / Checkpoint** (`export_mesh`): Save/load native JSON or deduplicated binary checkpoints (`save_binary`/`load_binary`) or export OBJ / GLB.
10. **Precision Bridge** (`manage_asset_or_precise`): Enter `precise` f64 mode (with optional `auto_bake: true`) and return to ordinary f32 mode via `action: 'quantize_to_standard'`.

## Revision Safety & Error Recovery
- Mutating commands are guarded by `expected_revision` and atomic: rejected edits never modify published state.
- On tool error (`isError: true`), inspect the structured JSON payload containing `diagnostic`, `recovery_hint`, `session_mode`, `document_id`, `revision`, and `pending_tokens`.
- For multi-part assemblies or f64 precise geometry, switch namespaces via `manage_asset_or_precise`.
- For any specialized JSONL request not directly exposed, use `kernel_raw`.
";

pub(crate) fn definitions() -> Value {
    json!([
        {
            "uri": "geometry://session/status",
            "name": "Session Status",
            "description": "Compact active session state (ordinary, asset, or precise), document_id, revision, mesh counts, and pending preview tokens.",
            "mimeType": "application/json"
        },
        {
            "uri": "geometry://session/capabilities",
            "name": "Core v2 Capabilities",
            "description": "Compact Agent Kernel v2 catalog of canonical core_v2 operations, domain packs, and discovery entry points.",
            "mimeType": "application/json"
        },
        {
            "uri": "geometry://session/program",
            "name": "Active Program",
            "description": "Compact summary of the active parametric program, parameters, and step list.",
            "mimeType": "application/json"
        },
        {
            "uri": "geometry://session/history",
            "name": "Session History",
            "description": "Document revision history, undo/redo cursor, and availability flags.",
            "mimeType": "application/json"
        },
        {
            "uri": "geometry://docs/workflow",
            "name": "Modeling Workflow Guide",
            "description": "Concise reference for discover -> prepare -> render_preview -> commit -> verify workflows.",
            "mimeType": "text/markdown"
        }
    ])
}

pub(crate) fn read(session: &mut Session, uri: &str) -> Result<ResourceContent> {
    match uri {
        "geometry://session/status" => {
            let status = match session.session_mode() {
                "asset" => session.execute(Request::AssetInspect {
                    detail: ResponseDetail::Compact,
                })?,
                "precise" => session.execute(Request::PreciseInspect {})?,
                _ => session.execute(Request::Inspect {
                    detail: ResponseDetail::Compact,
                })?,
            };
            let payload = json!({
                "session_mode": session.session_mode(),
                "document_id": session.active_document_id(),
                "revision": session.active_revision(),
                "pending_tokens": session.pending_tokens(),
                "status": status,
            });
            Ok(ResourceContent {
                uri: uri.to_owned(),
                mime_type: "application/json",
                text: serde_json::to_string_pretty(&payload)?,
            })
        }
        "geometry://session/capabilities" => {
            let caps = session.execute(Request::Capabilities {
                detail: CapabilitiesDetail::CoreV2,
            })?;
            Ok(ResourceContent {
                uri: uri.to_owned(),
                mime_type: "application/json",
                text: serde_json::to_string_pretty(&caps)?,
            })
        }
        "geometry://session/program" => {
            let payload = if session.session_mode() == "ordinary" {
                session.execute(Request::InspectProgram {
                    expected_document_id: session.active_document_id(),
                    expected_revision: session.active_revision(),
                    detail: ResponseDetail::Compact,
                })?
            } else {
                json!({
                    "session_mode": session.session_mode(),
                    "document_id": session.active_document_id(),
                    "revision": session.active_revision(),
                    "program": Value::Null,
                    "note": "In asset mode use inspect_scene(view='program', part=...) to inspect a part program; precise mode does not use ordinary programs."
                })
            };
            Ok(ResourceContent {
                uri: uri.to_owned(),
                mime_type: "application/json",
                text: serde_json::to_string_pretty(&payload)?,
            })
        }
        "geometry://session/history" => {
            let payload = if session.session_mode() == "ordinary" {
                session.execute(Request::History {})?
            } else {
                let status = match session.session_mode() {
                    "asset" => session.execute(Request::AssetInspect {
                        detail: ResponseDetail::Compact,
                    })?,
                    _ => session.execute(Request::PreciseInspect {})?,
                };
                json!({
                    "session_mode": session.session_mode(),
                    "document_id": session.active_document_id(),
                    "revision": session.active_revision(),
                    "can_undo": status.get("can_undo").cloned().unwrap_or(Value::Null),
                    "can_redo": status.get("can_redo").cloned().unwrap_or(Value::Null),
                })
            };
            Ok(ResourceContent {
                uri: uri.to_owned(),
                mime_type: "application/json",
                text: serde_json::to_string_pretty(&payload)?,
            })
        }
        "geometry://docs/workflow" => Ok(ResourceContent {
            uri: uri.to_owned(),
            mime_type: "text/markdown",
            text: WORKFLOW_DOCS.to_owned(),
        }),
        _ => Err(format!("unknown resource URI: {uri}").into()),
    }
}
