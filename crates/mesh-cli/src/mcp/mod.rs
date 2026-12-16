//! Native Rust MCP stdio JSON-RPC 2.0 server (`mesh-cli mcp [--reference]`).
pub(crate) mod modeling;
pub(crate) mod render;
pub(crate) mod resources;
pub(crate) mod tools;
pub(crate) mod variants;

use crate::{
    Result, Session,
    protocol::{diagnostic, read_request_into},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, BufWriter, Write};

const PROTOCOL_LATEST: &str = "2025-03-26";
const PROTOCOL_LEGACY: &str = "2024-11-05";

#[derive(Deserialize)]
struct JsonRpcRequest {
    #[serde(default)]
    jsonrpc: Option<String>,
    #[serde(default)]
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

fn rpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn rpc_error(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    })
}

fn recovery_hint(diag: &Value, session: &Session) -> String {
    let rev = session.active_revision();
    match diag.get("code").and_then(Value::as_str) {
        Some("stale_revision") => format!(
            "Document revision is now {rev}. Call inspect_scene(view='status') or pass expected_revision={rev} and retry."
        ),
        Some("unknown_operation") => {
            "Use discover_operations(query=...) to find canonical operation names, then describe_tool_contract(kind='operation', name=...) before authoring.".to_owned()
        }
        Some("unknown_command") => {
            "Use describe_tool_contract(kind='command', name=...) or discover_operations(include_capabilities=true) to inspect valid command envelopes.".to_owned()
        }
        Some("goal_failed") => {
            "One or more check_goals failed on the candidate; inspect diagnostic.report, adjust parameters, and prepare again. Published state is unchanged.".to_owned()
        }
        Some("geometric_intersection") => {
            "Candidate geometry intersects outside shared topology. Inspect diagnostic.intersections and revise the edit; published state is unchanged.".to_owned()
        }
        Some("program_failed") => {
            "Program evaluation failed; inspect diagnostic.step and diagnostic.condition, then revise parameters or step definition. Published state is unchanged.".to_owned()
        }
        Some("request_conflict") => {
            "request_id was already bound to different commands; supply a fresh request_id.".to_owned()
        }
        Some("request_retired") => {
            "request_id predates a current-state checkpoint; supply a fresh request_id for a genuinely new edit.".to_owned()
        }
        _ => {
            if let Some(remedy) = diag.get("remedy").and_then(Value::as_str) {
                remedy.to_owned()
            } else {
                format!(
                    "Check active session state (mode={}, revision={rev}) with inspect_scene(view='status') or inspect contracts with describe_tool_contract.",
                    session.session_mode()
                )
            }
        }
    }
}

fn negotiate_protocol_version(params: &Value) -> &'static str {
    match params.get("protocolVersion").and_then(Value::as_str) {
        Some(PROTOCOL_LEGACY) => PROTOCOL_LEGACY,
        _ => PROTOCOL_LATEST,
    }
}

fn handle_request(
    session: &mut Session,
    req: JsonRpcRequest,
    raw_line: Option<&str>,
) -> Option<Value> {
    // JSON-RPC 2.0 notifications omit `id` and MUST NOT produce a response.
    let id = req.id?;

    if req.jsonrpc.as_deref() != Some("2.0") {
        return Some(rpc_error(
            id,
            -32600,
            "Invalid Request: expected jsonrpc \"2.0\"",
        ));
    }

    match req.method.as_str() {
        "initialize" => {
            let version = negotiate_protocol_version(&req.params);
            Some(rpc_result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "mesh-cli",
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "instructions": "Stateful 3D geometry modeling kernel. Start with build_primitive or sketch_extrude, edit directly with flat verbs (select_geometry, extrude_faces, inset_faces, bevel_edges, boolean_op, transform_or_pattern, subdivide_or_smooth), visually verify with render_preview or explore_variants, and publish staged edits with commit_edit."
                }),
            ))
        }
        "ping" => Some(rpc_result(id, json!({}))),
        "tools/list" => Some(rpc_result(
            id,
            json!({
                "tools": tools::definitions()
            }),
        )),
        "tools/call" => {
            let Some(tool_name) = req.params.get("name").and_then(Value::as_str) else {
                return Some(rpc_error(
                    id,
                    -32602,
                    "Invalid params: tools/call requires string 'name'",
                ));
            };
            if !tools::is_known_tool(tool_name) {
                return Some(rpc_error(id, -32602, format!("Unknown tool: {tool_name}")));
            }
            let arguments = req
                .params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));

            let tool_result = match tools::call(session, tool_name, arguments, raw_line) {
                Ok(tools::ToolSuccess::Json(value)) => {
                    let text = serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_owned());
                    json!({
                        "content": [
                            { "type": "text", "text": text }
                        ],
                        "isError": false
                    })
                }
                Ok(tools::ToolSuccess::ImageAndText {
                    png_base64,
                    metadata,
                }) => {
                    let text = serde_json::to_string(&metadata).unwrap_or_else(|_| "{}".to_owned());
                    json!({
                        "content": [
                            {
                                "type": "image",
                                "data": png_base64,
                                "mimeType": "image/png"
                            },
                            {
                                "type": "text",
                                "text": text
                            }
                        ],
                        "isError": false
                    })
                }
                Err(err) => {
                    let diag = diagnostic(err.as_ref());
                    let hint = recovery_hint(&diag, session);
                    let error_payload = json!({
                        "error": err.to_string(),
                        "diagnostic": diag,
                        "recovery_hint": hint,
                        "session_mode": session.session_mode(),
                        "document_id": session.active_document_id(),
                        "revision": session.active_revision(),
                        "pending_tokens": session.pending_tokens(),
                    });
                    let text = serde_json::to_string(&error_payload)
                        .unwrap_or_else(|_| format!("{{\"error\":{:?}}}", err.to_string()));
                    json!({
                        "content": [
                            { "type": "text", "text": text }
                        ],
                        "isError": true
                    })
                }
            };
            Some(rpc_result(id, tool_result))
        }
        "resources/list" => Some(rpc_result(
            id,
            json!({
                "resources": resources::definitions()
            }),
        )),
        "resources/read" => {
            let Some(uri) = req.params.get("uri").and_then(Value::as_str) else {
                return Some(rpc_error(
                    id,
                    -32602,
                    "Invalid params: resources/read requires string 'uri'",
                ));
            };
            match resources::read(session, uri) {
                Ok(content) => Some(rpc_result(
                    id,
                    json!({
                        "contents": [
                            {
                                "uri": content.uri,
                                "mimeType": content.mime_type,
                                "text": content.text
                            }
                        ]
                    }),
                )),
                Err(err) => Some(rpc_error(id, -32002, err.to_string())),
            }
        }
        other => Some(rpc_error(id, -32601, format!("Method not found: {other}"))),
    }
}

pub(crate) fn run(reference: bool) -> Result<()> {
    let mut session = Box::new(Session::new(reference)?);
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let stdout = io::stdout();
    let mut output = BufWriter::with_capacity(64 * 1024, stdout.lock());
    let mut line = Vec::with_capacity(4096);

    while let Some(oversized) = read_request_into(&mut input, &mut line)? {
        if !oversized && line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let response = if oversized {
            Some(rpc_error(
                Value::Null,
                -32600,
                "Invalid Request: request exceeds 1 MiB; line drained",
            ))
        } else {
            let raw_str = std::str::from_utf8(&line).ok();
            match serde_json::from_slice::<JsonRpcRequest>(&line) {
                Ok(req) => handle_request(&mut session, req, raw_str),
                Err(err) => Some(rpc_error(
                    Value::Null,
                    -32700,
                    format!("Parse error: {err}"),
                )),
            }
        };
        if let Some(value) = response {
            serde_json::to_writer(&mut output, &value)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}
