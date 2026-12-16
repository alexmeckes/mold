//! Native Rust MCP stdio JSON-RPC 2.0 server (`mold mcp [--reference] [--live-preview PATH] [--live-port PORT]`).
pub(crate) mod live_server;
pub(crate) mod modeling;
pub(crate) mod render;
pub(crate) mod resources;
pub(crate) mod tools;
pub(crate) mod variants;

use crate::{
    Result, Session, inspect,
    protocol::{diagnostic, read_request_into},
};
use mesh_document::Executor;
use mesh_model::PolyMesh;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};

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

fn recovery_hint(diag: &Value, err_msg: &str, session: &Session) -> String {
    if err_msg.contains("Boolean exact clipping work budget exceeded")
        || diag
            .get("condition")
            .and_then(Value::as_str)
            .is_some_and(|c| c.contains("Boolean exact clipping work budget exceeded"))
    {
        return "Exact Boolean clipping exceeded the work budget. Reduce cylinder/arc segment counts (e.g. segments=12..24 on bores, segments=4..6 on corner arcs) and pass all disjoint tool primitives together in one batched boolean_op(tools=[...]) call instead of sequential booleans.".to_owned();
    }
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

const LIVE_REFRESH_SNIPPET: &str = r#"<style>#live-refresh-toggle{position:fixed;right:16px;bottom:16px;z-index:9999;display:inline-flex;align-items:center;gap:8px;padding:7px 12px;border-radius:999px;border:1px solid #465566;background:rgba(20,24,30,.92);color:#e6edf5;font:600 12px/1 system-ui,-apple-system,sans-serif;cursor:pointer;box-shadow:0 4px 16px rgba(0,0,0,.45);backdrop-filter:blur(6px)}#live-refresh-toggle:hover{border-color:#7896b2;background:rgba(32,40,50,.96)}#live-refresh-dot{width:8px;height:8px;border-radius:50%;background:#46d984;display:inline-block}#live-refresh-toggle[data-paused="true"] #live-refresh-dot{background:#f0a848}</style><button type="button" id="live-refresh-toggle" data-paused="false" title="Toggle live viewport auto-refresh"><span id="live-refresh-dot"></span><span id="live-refresh-label">Auto-refresh: ON</span></button><script>(function(){const KEY='mesh_cli_live_preview_paused';function readPaused(){try{return sessionStorage.getItem(KEY)==='1'}catch(_){return window.name===KEY}}function writePaused(v){try{sessionStorage.setItem(KEY,v?'1':'0')}catch(_){window.name=v?KEY:''}}let paused=readPaused(),dragging=false,timer=null,lastStamp=null;const btn=document.getElementById('live-refresh-toggle'),lbl=document.getElementById('live-refresh-label');function sync(){btn.dataset.paused=String(paused);lbl.textContent=paused?'Auto-refresh: PAUSED':'Auto-refresh: ON'}window.addEventListener('pointerdown',()=>{dragging=true},true);window.addEventListener('pointerup',()=>{dragging=false},true);window.addEventListener('pointercancel',()=>{dragging=false},true);function schedule(){if(timer)clearTimeout(timer);if(paused)return;if(location.protocol==='file:'){timer=setTimeout(()=>{if(!paused&&!dragging)location.reload();else schedule()},2000)}else{timer=setTimeout(async()=>{if(paused||dragging){schedule();return}try{const r=await fetch(location.href,{method:'HEAD',cache:'no-store'});const stamp=(r.headers.get('etag')||'')+'|'+(r.headers.get('last-modified')||'')+'|'+(r.headers.get('content-length')||'');if(lastStamp===null)lastStamp=stamp;else if(stamp!==lastStamp){location.reload();return}}catch(_){}schedule()},1000)}}btn.addEventListener('click',()=>{paused=!paused;writePaused(paused);sync();schedule()});sync();schedule()})();</script>"#;

fn inject_live_refresh(html: &str) -> String {
    if let Some(pos) = html.rfind("</body>") {
        let mut out = String::with_capacity(html.len() + LIVE_REFRESH_SNIPPET.len());
        out.push_str(&html[..pos]);
        out.push_str(LIVE_REFRESH_SNIPPET);
        out.push_str(&html[pos..]);
        out
    } else if let Some(pos) = html.rfind("</html>") {
        let mut out = String::with_capacity(html.len() + LIVE_REFRESH_SNIPPET.len());
        out.push_str(&html[..pos]);
        out.push_str(LIVE_REFRESH_SNIPPET);
        out.push_str(&html[pos..]);
        out
    } else {
        let mut out = String::with_capacity(html.len() + LIVE_REFRESH_SNIPPET.len());
        out.push_str(html);
        out.push_str(LIVE_REFRESH_SNIPPET);
        out
    }
}

fn live_preview_mesh(session: &Session) -> Result<Option<PolyMesh>> {
    match session.session_mode() {
        "ordinary" => {
            let mesh = session.document.mesh();
            if mesh.vertices.is_empty() || mesh.faces.is_empty() {
                Ok(None)
            } else {
                Ok(Some(mesh.clone()))
            }
        }
        "asset" => {
            let Some(asset) = &session.asset else {
                return Ok(None);
            };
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
            if combined.vertices.is_empty() || combined.faces.is_empty() {
                Ok(None)
            } else {
                Ok(Some(combined))
            }
        }
        "precise" => {
            let Some(precise) = &session.precise else {
                return Ok(None);
            };
            let precise_mesh = &precise.content().mesh;
            if precise_mesh.vertices.is_empty() || precise_mesh.faces.is_empty() {
                return Ok(None);
            }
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
            Ok(Some(poly))
        }
        _ => Ok(None),
    }
}

fn temp_sibling_path(target: &Path, seq: u64) -> PathBuf {
    let file_name = target
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("live_preview.html");
    let tmp_name = format!(".{file_name}.{}.{seq}.tmp", std::process::id());
    match target.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

struct McpServer {
    session: Session,
    live_preview: Option<PathBuf>,
    live_server: Option<live_server::LiveServer>,
    last_published_rev: Option<(String, u64)>,
    live_write_seq: u64,
}

impl McpServer {
    fn new(reference: bool, live_preview: Option<PathBuf>, live_port: Option<u16>) -> Result<Self> {
        let session = Session::new(reference)?;
        let live_server = match live_port {
            Some(port) => {
                let server = live_server::LiveServer::start(port)?;
                let doc_id = session.active_document_id();
                let rev = session.active_revision();
                let backend = session.backend.backend_name();
                let init_json = live_server::empty_snapshot_json(&doc_id, rev, backend);
                server.set_initial(init_json, doc_id, rev, 0, 0);
                eprintln!("mold mcp live viewport listening on {}", server.url());
                Some(server)
            }
            None => None,
        };
        Ok(Self {
            session,
            live_preview,
            live_server,
            last_published_rev: None,
            live_write_seq: 0,
        })
    }

    fn live_url(&self) -> Option<String> {
        self.live_server.as_ref().map(live_server::LiveServer::url)
    }

    fn write_live_preview_atomic(&mut self, mesh: &PolyMesh, target: &Path) -> Result<()> {
        if let Some(parent) = target.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        self.live_write_seq = self.live_write_seq.wrapping_add(1);
        let tmp_path = temp_sibling_path(target, self.live_write_seq);
        let doc_id = self.session.active_document_id();
        let rev = self.session.active_revision();
        let backend = self.session.backend.backend_name();
        let materials = BTreeMap::new();

        let write_result: Result<()> = (|| {
            inspect::write_mesh_view(
                mesh,
                &doc_id,
                rev,
                backend,
                &tmp_path,
                None,
                inspect::ViewOptions {
                    materials: &materials,
                    compact_normals: false,
                },
            )?;
            let raw_html = std::fs::read_to_string(&tmp_path)?;
            let live_html = inject_live_refresh(&raw_html);
            std::fs::write(&tmp_path, live_html)?;
            std::fs::rename(&tmp_path, target)?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(err);
        }
        Ok(())
    }

    fn maybe_publish_live_preview(&mut self) {
        if self.live_preview.is_none() && self.live_server.is_none() {
            return;
        }
        let rev_key = (
            self.session.active_document_id(),
            self.session.active_revision(),
        );
        if self.last_published_rev.as_ref() == Some(&rev_key) {
            return;
        }
        let mesh_opt = match live_preview_mesh(&self.session) {
            Ok(mesh) => mesh,
            Err(err) => {
                eprintln!("mesh-cli live viewport warning: {err}");
                return;
            }
        };

        let mut published = false;
        if let Some(live_server) = &self.live_server {
            let (doc_id, rev) = (&rev_key.0, rev_key.1);
            let backend = self.session.backend.backend_name();
            let snapshot_result = match mesh_opt.as_ref() {
                Some(mesh) => live_server::build_snapshot_json(mesh, doc_id, rev, backend)
                    .map(|json| (json, mesh.vertices.len(), mesh.faces.len())),
                None => Ok((live_server::empty_snapshot_json(doc_id, rev, backend), 0, 0)),
            };
            match snapshot_result {
                Ok((snapshot_json, vertices, faces)) => {
                    live_server.publish(snapshot_json, doc_id.clone(), rev, vertices, faces);
                    published = true;
                }
                Err(err) => {
                    eprintln!("mesh-cli live viewport snapshot warning: {err}");
                }
            }
        }

        if let (Some(target), Some(mesh)) = (self.live_preview.clone(), mesh_opt.as_ref()) {
            match self.write_live_preview_atomic(mesh, &target) {
                Ok(()) => {
                    published = true;
                }
                Err(err) => {
                    eprintln!(
                        "mesh-cli live preview warning ({}): {err}",
                        target.display()
                    );
                }
            }
        }

        if published {
            self.last_published_rev = Some(rev_key);
        }
    }

    fn handle_request(&mut self, req: JsonRpcRequest, raw_line: Option<&str>) -> Option<Value> {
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
                let mut server_info = json!({
                    "name": "mold",
                    "version": env!("CARGO_PKG_VERSION")
                });
                let mut instructions = String::from(
                    "Mold — stateful 3D exact geometry modeling kernel. Start with build_primitive or sketch_extrude, edit directly with flat verbs (select_geometry, extrude_faces, inset_faces, bevel_edges, boolean_op, transform_or_pattern, subdivide_or_smooth, revolve_profile, loft_sections, sweep_profile, shell_solid, plane_cut, deform_mesh), prepare game-ready assets (assign_material, unwrap_and_pack_uvs, generate_lods, build_collision_hull), visually verify with render_preview or explore_variants, and publish staged edits with commit_edit.",
                );
                if let Some(url) = self.live_url() {
                    server_info["live_url"] = json!(url);
                    instructions.push_str(&format!(
                        " Live camera-preserving WebGL viewport active at {url}."
                    ));
                }
                Some(rpc_result(
                    id,
                    json!({
                        "protocolVersion": version,
                        "capabilities": {
                            "tools": { "listChanged": false },
                            "resources": { "subscribe": false, "listChanged": false }
                        },
                        "serverInfo": server_info,
                        "instructions": instructions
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

                let (tool_result, is_error) =
                    match tools::call(&mut self.session, tool_name, arguments, raw_line) {
                        Ok(tools::ToolSuccess::Json(value)) => {
                            let text =
                                serde_json::to_string(&value).unwrap_or_else(|_| "{}".to_owned());
                            (
                                json!({
                                    "content": [
                                        { "type": "text", "text": text }
                                    ],
                                    "isError": false
                                }),
                                false,
                            )
                        }
                        Ok(tools::ToolSuccess::ImageAndText {
                            png_base64,
                            metadata,
                        }) => {
                            let text = serde_json::to_string(&metadata)
                                .unwrap_or_else(|_| "{}".to_owned());
                            (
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
                                }),
                                false,
                            )
                        }
                        Err(err) => {
                            let err_msg = err.to_string();
                            let diag = diagnostic(err.as_ref());
                            let hint = recovery_hint(&diag, &err_msg, &self.session);
                            let error_payload = json!({
                                "error": err_msg,
                                "diagnostic": diag,
                                "recovery_hint": hint,
                                "session_mode": self.session.session_mode(),
                                "document_id": self.session.active_document_id(),
                                "revision": self.session.active_revision(),
                                "pending_tokens": self.session.pending_tokens(),
                            });
                            let text = serde_json::to_string(&error_payload)
                                .unwrap_or_else(|_| format!("{{\"error\":{:?}}}", err.to_string()));
                            (
                                json!({
                                    "content": [
                                        { "type": "text", "text": text }
                                    ],
                                    "isError": true
                                }),
                                true,
                            )
                        }
                    };
                if !is_error {
                    self.maybe_publish_live_preview();
                }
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
                let live_url = self.live_url();
                match resources::read(&mut self.session, uri, live_url.as_deref()) {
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
}

pub(crate) fn run(
    reference: bool,
    live_preview: Option<PathBuf>,
    live_port: Option<u16>,
) -> Result<()> {
    let mut server = Box::new(McpServer::new(reference, live_preview, live_port)?);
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
                Ok(req) => server.handle_request(req, raw_str),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_preview_writes_html_with_auto_refresh_toggle_on_box_creation() {
        let path = std::env::temp_dir().join(format!(
            "mesh-cli-live-preview-test-{}.html",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);

        let mut server = McpServer::new(true, Some(path.clone()), None).expect("mcp server");
        let req = JsonRpcRequest {
            jsonrpc: Some("2.0".into()),
            id: Some(json!(1)),
            method: "tools/call".into(),
            params: json!({
                "name": "build_primitive",
                "arguments": {
                    "kind": "box",
                    "size": [2.0, 2.0, 2.0]
                }
            }),
        };
        let resp = server.handle_request(req, None).expect("json-rpc response");
        assert_eq!(resp["result"]["isError"], json!(false));
        assert!(
            path.exists(),
            "expected live preview HTML file to be written"
        );

        let html = std::fs::read_to_string(&path).expect("read live preview HTML");
        let _ = std::fs::remove_file(&path);

        assert!(html.contains(r#"id="mesh-data">"#));
        assert!(html.contains("Auto-refresh: ON"));
        assert!(html.contains(r#"id="live-refresh-toggle""#));
        assert!(html.contains("location.reload()"));
        assert_eq!(
            server.last_published_rev,
            Some((
                server.session.active_document_id(),
                server.session.active_revision()
            ))
        );
    }
}
