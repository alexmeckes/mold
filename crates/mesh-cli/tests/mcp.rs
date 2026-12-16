//! Integration tests for the native Rust MCP stdio JSON-RPC 2.0 server (`mesh-cli mcp`).
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    fn spawn() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
            .args(["mcp", "--reference"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn mesh-cli mcp --reference");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        }
    }

    fn send_notification(&mut self, method: &str, params: Value) {
        let msg = json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        });
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        let n = self.stdout.read_line(&mut line).unwrap();
        if n == 0 {
            use std::io::Read;
            let mut err = String::new();
            if let Some(mut stderr) = self.child.stderr.take() {
                let _ = stderr.read_to_string(&mut err);
            }
            let status = self.child.wait().ok();
            panic!(
                "MCP server closed stdout unexpectedly on method={method} id={id}; status={status:?}; stderr={err}"
            );
        }
        let resp: Value = serde_json::from_str(&line).expect("valid JSON-RPC response");
        assert_eq!(resp["jsonrpc"], "2.0");
        assert_eq!(resp["id"], id, "mismatched response id: {resp}");
        resp
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let resp = self.request(
            "tools/call",
            json!({
                "name": name,
                "arguments": arguments,
            }),
        );
        assert!(
            resp.get("error").is_none(),
            "unexpected JSON-RPC error for {name}: {resp}"
        );
        resp["result"].clone()
    }

    fn call_tool_json(&mut self, name: &str, arguments: Value) -> Value {
        let res = self.call_tool(name, arguments);
        assert_ne!(res["isError"], true, "tool {name} failed: {res}");
        let text = res["content"][0]["text"]
            .as_str()
            .expect("text content block");
        serde_json::from_str(text).expect("tool JSON text payload")
    }
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "mesh-cli-mcp-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn mcp_lifecycle_discovery_modeling_preview_history_and_export() {
    let mut client = McpClient::spawn();

    // 1. Initialize handshake (2025-03-26) + notification (must emit NO output) + ping.
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "mcp-test", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(init["result"]["serverInfo"]["name"], "mesh-cli");

    client.send_notification("notifications/initialized", json!({}));
    // If notification emitted anything, this ping's id check would fail!
    let ping = client.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    // 2. tools/list — verify all 17 tools with valid inputSchema and readOnlyHint annotations.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 17, "expected 17 MCP tools");
    for tool in tools {
        assert!(tool["name"].is_string());
        assert!(tool["description"].is_string());
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert!(tool["annotations"]["readOnlyHint"].is_boolean());
    }

    // 3. resources/list & resources/read — verify all 5 resources.
    let res_list = client.request("resources/list", json!({}));
    let resources = res_list["result"]["resources"].as_array().unwrap();
    assert_eq!(resources.len(), 5, "expected 5 MCP resources");
    for uri in [
        "geometry://session/status",
        "geometry://session/capabilities",
        "geometry://session/program",
        "geometry://session/history",
        "geometry://docs/workflow",
    ] {
        let read = client.request("resources/read", json!({ "uri": uri }));
        let contents = read["result"]["contents"].as_array().unwrap();
        assert_eq!(contents.len(), 1);
        assert_eq!(contents[0]["uri"], uri);
        assert!(!contents[0]["text"].as_str().unwrap().is_empty());
    }

    // 4. Discovery & contract inspection.
    let disc = client.call_tool_json(
        "discover_operations",
        json!({ "query": "extrude", "include_capabilities": true, "detail": "core_v2" }),
    );
    assert_eq!(disc["session_mode"], "ordinary");
    assert_eq!(disc["search"]["results"][0]["operation"], "extrude");
    assert_eq!(disc["capabilities"]["detail"], "core_v2");

    let contract = client.call_tool_json(
        "describe_tool_contract",
        json!({ "kind": "operation", "name": "extrude", "detail": "compact" }),
    );
    assert_eq!(contract["operation"], "extrude");

    // 5. build_primitive -> prepare_edit -> render_preview(png, token) -> commit_edit -> undo_redo -> export_mesh.
    let built = client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [2.0, 2.0, 2.0], "output_prefix": "base" }),
    );
    assert_eq!(built["current_revision"], 1);

    let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
    assert_eq!(status["revision"], 1);
    assert_eq!(status["mesh"]["faces"], 6);

    let prepared = client.call_tool_json(
        "prepare_edit",
        json!({
            "commands": [
                {
                    "command": "select_normal",
                    "name": "top",
                    "normal": [0.0, 0.0, 1.0],
                    "min_dot": 0.99
                },
                {
                    "command": "apply_to_selection",
                    "name": "$top",
                    "operation": { "kind": "extrude", "offset": [0.0, 0.0, 1.0] },
                    "output_prefix": "ext"
                }
            ]
        }),
    );
    let token = prepared["token"]
        .as_str()
        .expect("preview token")
        .to_owned();
    assert_eq!(prepared["base_revision"], 1);

    // Render PNG preview of the prepared candidate token with wireframe enabled.
    let out_dir = temp_dir("workflow");
    let png_path = out_dir.join("preview.png");
    let preview_res = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "view": "three_quarter",
            "size": 128,
            "wireframe": true,
            "token": token,
            "path": png_path.to_str().unwrap()
        }),
    );
    assert_ne!(preview_res["isError"], true);
    let content = preview_res["content"].as_array().unwrap();
    assert_eq!(content.len(), 2);
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    let png_b64 = content[0]["data"].as_str().unwrap();
    let png_bytes = STANDARD.decode(png_b64).expect("valid base64 PNG");
    assert_eq!(
        &png_bytes[..8],
        &[137, 80, 78, 71, 13, 10, 26, 10],
        "valid PNG magic header"
    );
    assert_eq!(std::fs::read(&png_path).unwrap(), png_bytes);
    let meta: Value = serde_json::from_str(content[1]["text"].as_str().unwrap()).unwrap();
    assert_eq!(meta["entity_scope"], "unpublished_candidate");
    assert_eq!(meta["width"], 128);
    assert_eq!(meta["height"], 128);
    assert!(meta["triangle_count"].as_u64().unwrap() >= 12);

    // Also verify quad_sheet rendering succeeds with valid PNG header.
    let quad_res = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "view": "quad_sheet",
            "size": 128,
            "token": token
        }),
    );
    assert_ne!(quad_res["isError"], true);
    let quad_bytes = STANDARD
        .decode(quad_res["content"][0]["data"].as_str().unwrap())
        .unwrap();
    assert_eq!(&quad_bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

    // Commit the prepared edit.
    let committed = client.call_tool_json("commit_edit", json!({ "token": token }));
    assert_eq!(committed["current_revision"], 2);

    // Undo and redo.
    let undone = client.call_tool_json("undo_redo", json!({ "action": "undo" }));
    assert_eq!(undone["mesh"]["faces"], 6);
    let redone = client.call_tool_json("undo_redo", json!({ "action": "redo" }));
    assert!(redone["mesh"]["faces"].as_u64().unwrap() > 6);

    // Export OBJ and save compact checkpoint.
    let obj_path = out_dir.join("model.obj");
    let exp = client.call_tool_json(
        "export_mesh",
        json!({ "action": "export_obj", "path": obj_path.to_str().unwrap() }),
    );
    assert!(exp.get("exported").is_some());
    assert!(std::fs::metadata(&obj_path).unwrap().len() > 0);

    let save_path = out_dir.join("doc.json");
    let saved = client.call_tool_json(
        "export_mesh",
        json!({ "action": "save_compact", "path": save_path.to_str().unwrap() }),
    );
    assert_eq!(saved["encoding"], "compact_json");
    assert!(std::fs::metadata(&save_path).unwrap().len() > 0);

    // 6. Stale revision error returns MCP isError: true with diagnostic & recovery_hint.
    let stale_res = client.call_tool(
        "apply_operations",
        json!({
            "expected_revision": 0,
            "commands": [
                {
                    "command": "select_normal",
                    "name": "stale_test",
                    "normal": [0.0, 0.0, 1.0],
                    "min_dot": 0.99
                }
            ]
        }),
    );
    assert_eq!(stale_res["isError"], true);
    let err_payload: Value =
        serde_json::from_str(stale_res["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(err_payload["diagnostic"]["code"], "stale_revision");
    assert_eq!(err_payload["session_mode"], "ordinary");
    assert!(err_payload["document_id"].is_string());
    assert!(err_payload["revision"].as_u64().unwrap() > 0);
    assert!(err_payload["pending_tokens"].is_array());
    assert!(
        err_payload["recovery_hint"]
            .as_str()
            .unwrap()
            .contains(&err_payload["revision"].to_string()),
        "recovery_hint should reference current revision: {err_payload}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_legacy_protocol_and_asset_mode_routing() {
    let mut client = McpClient::spawn();

    // Negotiate 2024-11-05 protocol version.
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "legacy-client", "version": "1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2024-11-05");
    client.send_notification("notifications/initialized", json!({}));

    // Enter multi-part asset mode via manage_asset_or_precise.
    let begun = client.call_tool_json(
        "manage_asset_or_precise",
        json!({
            "namespace": "asset",
            "action": "begin"
        }),
    );
    assert_eq!(begun["geometry"], "local_parts_v1");

    // inspect_scene(view="status") auto-routes to asset_inspect.
    let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
    assert_eq!(status["geometry"], "local_parts_v1");
    assert_eq!(status["revision"], 0);

    // Session status resource reflects asset mode.
    let res_read = client.request(
        "resources/read",
        json!({ "uri": "geometry://session/status" }),
    );
    let status_res: Value =
        serde_json::from_str(res_read["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(status_res["session_mode"], "asset");
}

#[test]
fn mcp_annotated_preview_parallel_variants_precise_bridge_and_binary_checkpoint() {
    let mut client = McpClient::spawn();

    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase2-test", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    client.send_notification("notifications/initialized", json!({}));

    let out_dir = temp_dir("phase2");

    // 1. Build a parametric program with named outputs and test annotated render_preview.
    let prog = json!({
        "version": 1,
        "parameters": {
            "width": { "value": 4.0, "min": 1.0, "max": 20.0 },
            "depth": { "value": 3.0, "min": 1.0, "max": 20.0 },
            "height": { "value": 2.0, "min": 0.5, "max": 10.0 },
            "inset_amt": { "value": 0.4, "min": 0.05, "max": 5.0 },
            "cavity_depth": { "value": 1.0, "min": 0.1, "max": 5.0 }
        },
        "steps": [
            {
                "name": "body",
                "action": {
                    "kind": "box",
                    "size": [
                        { "parameter": "width" },
                        { "parameter": "depth" },
                        { "parameter": "height" }
                    ]
                }
            },
            {
                "name": "ins",
                "action": {
                    "kind": "edit",
                    "target": {
                        "source": {
                            "kind": "query",
                            "query": {
                                "kind": "normal",
                                "direction": [0.0, 0.0, 1.0],
                                "min_dot": 0.99
                            }
                        },
                        "entity_kind": "face",
                        "min_count": 1,
                        "max_count": 1
                    },
                    "operation": {
                        "kind": "inset",
                        "distance": { "parameter": "inset_amt" }
                    }
                }
            },
            {
                "name": "cav",
                "action": {
                    "kind": "edit",
                    "target": {
                        "source": { "kind": "output", "step": "ins", "role": "inset" },
                        "entity_kind": "face",
                        "min_count": 1,
                        "max_count": 1
                    },
                    "operation": {
                        "kind": "extrude",
                        "offset": [
                            0.0,
                            0.0,
                            { "parameter": "cavity_depth", "scale": -1.0 }
                        ]
                    }
                }
            }
        ]
    });

    let defined = client.call_tool_json(
        "define_or_edit_program",
        json!({ "action": "define", "program": prog }),
    );
    assert_eq!(defined["current_revision"], 1);

    // Render annotated preview with labels + normals shading.
    let norm_res = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "view": "three_quarter",
            "size": 256,
            "wireframe": true,
            "annotate": true,
            "labels": true,
            "shading": "normals"
        }),
    );
    assert_ne!(
        norm_res["isError"], true,
        "normals preview failed: {norm_res}"
    );
    let norm_content = norm_res["content"].as_array().unwrap();
    assert_eq!(norm_content.len(), 2);
    assert_eq!(norm_content[0]["type"], "image");
    assert_eq!(norm_content[0]["mimeType"], "image/png");
    let norm_bytes = STANDARD
        .decode(norm_content[0]["data"].as_str().unwrap())
        .expect("valid base64 PNG");
    assert_eq!(&norm_bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let norm_meta: Value = serde_json::from_str(norm_content[1]["text"].as_str().unwrap()).unwrap();
    assert_eq!(norm_meta["annotate"], true);
    assert_eq!(norm_meta["labels"], true);
    assert_eq!(norm_meta["shading"], "normals");
    assert!(
        !norm_meta["labeled_roles"].as_array().unwrap().is_empty(),
        "expected labeled output roles: {norm_meta}"
    );

    // 2. Parallel explore_variants with 4 variants (3 valid + 1 intentionally invalid).
    let variants_res = client.call_tool(
        "explore_variants",
        json!({
            "view": "three_quarter",
            "tile_size": 192,
            "wireframe": true,
            "variants": [
                {
                    "name": "thin_wall",
                    "set_parameters": { "inset_amt": 0.25, "cavity_depth": 1.2 }
                },
                {
                    "name": "medium_wall",
                    "set_parameters": { "inset_amt": 0.5, "cavity_depth": 1.0 }
                },
                {
                    "name": "thick_wall",
                    "set_parameters": { "inset_amt": 0.75, "cavity_depth": 0.8 }
                },
                {
                    "name": "too_deep_fail",
                    "set_parameters": { "inset_amt": 0.4, "cavity_depth": 3.5 }
                }
            ]
        }),
    );
    assert_ne!(
        variants_res["isError"], true,
        "explore_variants failed: {variants_res}"
    );
    let v_content = variants_res["content"].as_array().unwrap();
    assert_eq!(v_content.len(), 2);
    assert_eq!(v_content[0]["type"], "image");
    assert_eq!(v_content[0]["mimeType"], "image/png");
    let grid_bytes = STANDARD
        .decode(v_content[0]["data"].as_str().unwrap())
        .expect("valid grid PNG");
    assert_eq!(&grid_bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    let v_meta: Value = serde_json::from_str(v_content[1]["text"].as_str().unwrap()).unwrap();
    assert_eq!(v_meta["parallel"], true);
    assert_eq!(v_meta["valid_count"], 3);
    assert_eq!(v_meta["invalid_count"], 1);
    assert_eq!(v_meta["width"], 384);
    assert_eq!(v_meta["height"], 384);

    let v_rows = v_meta["variants"].as_array().unwrap();
    assert_eq!(v_rows.len(), 4);
    assert_eq!(v_rows[0]["valid"], true);
    assert_eq!(v_rows[1]["valid"], true);
    assert_eq!(v_rows[2]["valid"], true);
    assert_eq!(v_rows[3]["valid"], false);
    assert!(v_rows[3]["token"].is_null());
    assert!(v_rows[3]["error"].is_string());

    // Commit winning variant token directly with zero recomputation!
    let winner_token = v_rows[1]["token"].as_str().unwrap().to_owned();
    let committed = client.call_tool_json("commit_edit", json!({ "token": winner_token }));
    assert_eq!(committed["current_revision"], 2);

    // 3. Binary checkpoint save_binary -> load_binary roundtrip via export_mesh.
    let bin_path = out_dir.join("housing.gbin");
    let saved_bin = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "save_binary",
            "path": bin_path.to_str().unwrap()
        }),
    );
    assert_eq!(saved_bin["encoding"], "binary_v1");
    assert!(saved_bin["bytes"].as_u64().unwrap() > 0);
    assert!(saved_bin["unique_meshes"].as_u64().unwrap() >= 1);
    assert!(std::fs::metadata(&bin_path).unwrap().len() > 0);

    let loaded_bin = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "load_binary",
            "path": bin_path.to_str().unwrap(),
            "detail": "compact"
        }),
    );
    assert_eq!(loaded_bin["revision"], 2);
    assert!(loaded_bin["mesh"]["faces"].as_u64().unwrap() > 6);

    // 4. Precise mode (with auto_bake: true on active Program) -> quantize_to_standard roundtrip.
    let precise_begun = client.call_tool_json(
        "manage_asset_or_precise",
        json!({
            "namespace": "precise",
            "action": "begin",
            "params": { "auto_bake": true }
        }),
    );
    assert_eq!(precise_begun["geometry"], "precise_polygon_mesh_v1");
    assert_eq!(precise_begun["auto_baked"], true);

    let quantized = client.call_tool_json(
        "manage_asset_or_precise",
        json!({
            "namespace": "precise",
            "action": "quantize_to_standard",
            "params": { "max_world_error": 1e-4 }
        }),
    );
    assert_eq!(quantized["session_mode"], "ordinary");
    assert_eq!(quantized["revision"], 0);
    assert!(quantized["document_id"].is_string());
    assert!(quantized["max_world_error"].as_f64().unwrap() <= 1e-4);
    assert!(quantized["vertices"].as_u64().unwrap() >= 16);
    assert!(quantized["faces"].as_u64().unwrap() > 6);

    // Confirm we are cleanly back in ordinary mode and can export OBJ.
    let status_after = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
    assert_eq!(status_after["revision"], 0);
    assert_eq!(status_after["mesh"]["faces"], quantized["faces"]);

    let _ = std::fs::remove_dir_all(&out_dir);
}
