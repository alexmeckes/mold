//! Integration tests for the native Rust MCP stdio JSON-RPC 2.0 server (`mesh-cli mcp`).
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct McpClient {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl McpClient {
    fn spawn() -> Self {
        Self::spawn_with_args(&["mcp", "--reference"])
    }

    fn spawn_with_args(args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|e| panic!("spawn mesh-cli {args:?}: {e}"));
        let stdin = Some(child.stdin.take().unwrap());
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
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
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
        let stdin = self.stdin.as_mut().expect("stdin open");
        writeln!(stdin, "{msg}").unwrap();
        stdin.flush().unwrap();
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

    fn close_and_wait(
        mut self,
        timeout: std::time::Duration,
    ) -> (std::process::ExitStatus, String) {
        use std::io::Read;
        self.stdin.take();
        let deadline = std::time::Instant::now() + timeout;
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                break status;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "MCP server did not exit cleanly within {timeout:?}"
            );
            std::thread::sleep(std::time::Duration::from_millis(15));
        };
        let mut stderr_text = String::new();
        if let Some(mut stderr) = self.child.stderr.take() {
            let _ = stderr.read_to_string(&mut stderr_text);
        }
        (status, stderr_text)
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
    assert_eq!(init["result"]["serverInfo"]["name"], "mold");

    client.send_notification("notifications/initialized", json!({}));
    // If notification emitted anything, this ping's id check would fail!
    let ping = client.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));

    // 2. tools/list — verify all 53 tools with valid inputSchema and readOnlyHint annotations.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 53, "expected 53 MCP tools");
    let tool_names: std::collections::BTreeSet<&str> =
        tools.iter().filter_map(|t| t["name"].as_str()).collect();
    for split_tool in [
        "character_sculpt",
        "rig_and_skin",
        "animate_character",
        "morph_character",
    ] {
        assert!(
            tool_names.contains(split_tool),
            "expected split character tool {split_tool:?} in tools/list"
        );
    }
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
    assert_eq!(saved_bin["encoding"], "binary_v3");
    assert_eq!(saved_bin["format_version"], 3);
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

#[test]
fn mcp_high_level_modeling_verbs_and_variant_steps() {
    // 1. select_geometry + extrude_faces (distance & offset) + inset_faces (with depth) + bevel_edges.
    {
        let mut client = McpClient::spawn();
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase3-verbs", "version": "0.1.0" }
            }),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        client.send_notification("notifications/initialized", json!({}));

        // Verify workflow resource highlights the 8 flat modeling verbs.
        let docs = client.request(
            "resources/read",
            json!({ "uri": "geometry://docs/workflow" }),
        );
        let docs_text = docs["result"]["contents"][0]["text"].as_str().unwrap();
        for verb in [
            "select_geometry",
            "extrude_faces",
            "inset_faces",
            "bevel_edges",
            "boolean_op",
            "sketch_extrude",
            "transform_or_pattern",
            "subdivide_or_smooth",
        ] {
            assert!(
                docs_text.contains(verb),
                "workflow docs missing verb {verb}"
            );
        }

        // Start with a 4x4x2 box.
        let built = client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [4.0, 4.0, 2.0], "output_prefix": "body" }),
        );
        assert_eq!(built["current_revision"], 1);

        // select_geometry (+Z top face).
        let sel = client.call_tool_json(
            "select_geometry",
            json!({ "name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99 }),
        );
        assert_eq!(sel["name"], "top");
        assert_eq!(sel["matched_count"], 1);
        assert_eq!(sel["entity_kind"], "face");
        assert_eq!(sel["revision"], 2);
        assert!(sel["document_id"].is_string());

        // extrude_faces with distance (auto-prefixes '$' on bare 'top' and computes outward normal).
        let ext_dist = client.call_tool_json(
            "extrude_faces",
            json!({
                "target": "top",
                "distance": 1.0,
                "output_prefix": "rise"
            }),
        );
        assert_eq!(ext_dist["current_revision"], 3);
        assert_eq!(ext_dist["offset"], json!([0.0, 0.0, 1.0]));

        // extrude_faces with explicit offset + prepare_only -> commit_edit.
        let ext_prep = client.call_tool_json(
            "extrude_faces",
            json!({
                "target": "$rise.cap",
                "offset": [0.0, 0.0, 0.5],
                "output_prefix": "rise2",
                "prepare_only": true
            }),
        );
        let tok = ext_prep["token"]
            .as_str()
            .expect("preview token")
            .to_owned();
        let committed = client.call_tool_json("commit_edit", json!({ "token": tok }));
        assert_eq!(committed["current_revision"], 4);

        // inset_faces with negative depth (atomic pocket in ONE transaction).
        let pocket = client.call_tool_json(
            "inset_faces",
            json!({
                "target": "rise2.cap",
                "distance": 0.6,
                "depth": -0.8,
                "output_prefix": "pock"
            }),
        );
        assert_eq!(pocket["current_revision"], 5);
        let roles = pocket["output_roles"].as_array().unwrap();
        assert!(roles.contains(&json!("pock.inset")));
        assert!(roles.contains(&json!("pock.rim")));
        assert!(roles.contains(&json!("pock_extrude.cap")));

        // Verify zero self-intersections.
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 2. bevel_edges (chamfer segments=1 on all box edges + rounded bevel segments=3 on $top).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase3-bevel", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [4.0, 4.0, 4.0], "output_prefix": "cube" }),
        );
        client.call_tool_json(
            "select_geometry",
            json!({ "name": "top", "normal": [0.0, 0.0, 1.0] }),
        );

        // Rounded bevel (segments=3) on $top face edges.
        let rounded = client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "$top",
                "width": 0.3,
                "segments": 3,
                "output_prefix": "top_fillet",
                "prepare_only": true
            }),
        );
        assert_eq!(rounded["kernel_op"], "rounded_bevel");
        assert_eq!(rounded["beveled_edge_count"], 4);
        assert!(rounded["preview"]["faces"].as_u64().unwrap() > 14);
        client.call_tool_json("discard_edit", json!({ "token": rounded["token"] }));

        // Flat chamfer (segments=1) on all sharp edges of the box.
        let chamfer = client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "all",
                "width": 0.25,
                "segments": 1,
                "output_prefix": "all_chamfer"
            }),
        );
        assert_eq!(chamfer["kernel_op"], "connected_bevel");
        assert_eq!(chamfer["beveled_edge_count"], 12);
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        // ConnectedBevel on all 12 box edges creates chamfer strips, corner patches, and corner transitions (50 faces).
        assert_eq!(status["mesh"]["faces"], 50);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 3. boolean_op subtracting an offset rotated cylinder from a box.
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase3-boolean", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [4.0, 4.0, 2.0] }),
        );

        let diff = client.call_tool_json(
            "boolean_op",
            json!({
                "operation": "difference",
                "tool": {
                    "kind": "cylinder",
                    "radius": 0.6,
                    "height": 5.0,
                    "segments": 16,
                    "center": [0.5, 0.0, 0.0],
                    "rotation_deg": [90.0, 0.0, 0.0]
                },
                "output_prefix": "bore_cut"
            }),
        );
        assert_eq!(diff["operation"], "difference");
        assert_eq!(diff["tool_kind"], "cylinder");
        assert_eq!(diff["current_revision"], 2);
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(status["mesh"]["faces"].as_u64().unwrap() > 16);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 4. sketch_extrude with a circular hole (and non-default plane_origin / plane_normal).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase3-sketch", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        let sk = client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": {
                    "kind": "rounded_rectangle",
                    "center": [0.0, 0.0],
                    "size": [6.0, 4.0],
                    "radius": 0.5,
                    "segments": 4
                },
                "holes": [
                    {
                        "name": "center_bore",
                        "kind": "circle",
                        "center": [0.0, 0.0],
                        "radius": 0.75,
                        "segments": 16
                    }
                ],
                "height": 1.2,
                "plane_origin": [1.0, 2.0, 0.5],
                "plane_normal": [0.0, 0.0, 1.0],
                "output_prefix": "plate"
            }),
        );
        assert_eq!(sk["current_revision"], 1);
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        // Top + bottom + outer walls + 16 hole walls.
        assert!(status["mesh"]["faces"].as_u64().unwrap() >= 34);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 5. transform_or_pattern (translate + linear_array) and subdivide_or_smooth (levels=2).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase3-xform-subdiv", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [1.0, 1.0, 1.0] }),
        );

        // Translate by [2, 0, 0].
        let translated = client.call_tool_json(
            "transform_or_pattern",
            json!({
                "mode": "translate",
                "offset": [2.0, 0.0, 0.0]
            }),
        );
        assert_eq!(translated["mode"], "translate");
        assert_eq!(translated["current_revision"], 2);

        // Linear array of 3 instances spaced by [2.5, 0, 0].
        let arrayed = client.call_tool_json(
            "transform_or_pattern",
            json!({
                "mode": "linear_array",
                "count": 3,
                "spacing": [2.5, 0.0, 0.0],
                "output_prefix": "row"
            }),
        );
        assert_eq!(arrayed["mode"], "linear_array");
        assert_eq!(arrayed["current_revision"], 3);
        let status_arr = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        // 3 boxes * 6 faces = 18 faces.
        assert_eq!(status_arr["mesh"]["faces"], 18);

        // Subdivide 2 levels atomically: 18 * 4^2 = 288 quad faces!
        let sub = client.call_tool_json(
            "subdivide_or_smooth",
            json!({
                "levels": 2,
                "output_prefix": "smooth"
            }),
        );
        assert_eq!(sub["levels"], 2);
        assert_eq!(sub["current_revision"], 4);
        let status_sub = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert_eq!(status_sub["mesh"]["faces"], 288);
    }

    // 6. explore_variants using flat `steps` (multi-step + single-step + invalid tile + commit).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase3-variant-steps", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [4.0, 4.0, 2.0] }),
        );
        client.call_tool_json(
            "select_geometry",
            json!({ "name": "top", "normal": [0.0, 0.0, 1.0] }),
        );

        let variants_res = client.call_tool(
            "explore_variants",
            json!({
                "view": "three_quarter",
                "tile_size": 160,
                "wireframe": true,
                "variants": [
                    {
                        "name": "chamfer_all",
                        "steps": [
                            { "op": "bevel_edges", "target": "all", "width": 0.25, "segments": 1 }
                        ]
                    },
                    {
                        "name": "pocket_then_subdiv",
                        "steps": [
                            { "op": "inset_faces", "target": "top", "distance": 0.5, "depth": -0.6, "output_prefix": "cav" },
                            { "op": "subdivide_or_smooth", "levels": 1 }
                        ]
                    },
                    {
                        "name": "boolean_hole",
                        "steps": [
                            {
                                "op": "boolean_op",
                                "operation": "difference",
                                "tool": { "kind": "cylinder", "radius": 0.7, "height": 4.0, "segments": 16 }
                            }
                        ]
                    },
                    {
                        "name": "bad_inset_fail",
                        "steps": [
                            { "op": "inset_faces", "target": "top", "distance": 5.0 }
                        ]
                    }
                ]
            }),
        );
        assert_ne!(
            variants_res["isError"], true,
            "explore_variants with flat steps failed: {variants_res}"
        );
        let content = variants_res["content"].as_array().unwrap();
        assert_eq!(content.len(), 2);
        assert_eq!(content[0]["type"], "image");
        let grid_bytes = STANDARD
            .decode(content[0]["data"].as_str().unwrap())
            .expect("valid PNG");
        assert_eq!(&grid_bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

        let meta: Value = serde_json::from_str(content[1]["text"].as_str().unwrap()).unwrap();
        assert_eq!(meta["valid_count"], 3);
        assert_eq!(meta["invalid_count"], 1);
        let rows = meta["variants"].as_array().unwrap();
        assert_eq!(rows[0]["valid"], true);
        assert_eq!(rows[1]["valid"], true);
        assert_eq!(rows[2]["valid"], true);
        assert_eq!(rows[3]["valid"], false);

        // Commit the multi-step variant token directly!
        let winner_token = rows[1]["token"].as_str().unwrap().to_owned();
        let committed = client.call_tool_json("commit_edit", json!({ "token": winner_token }));
        assert_eq!(committed["current_revision"], 3);
        let final_status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(final_status["mesh"]["faces"].as_u64().unwrap() >= 40);
    }
}

#[test]
fn mcp_holed_faces_and_drilled_flange_bevel_regressions() {
    // 1. Holed face inset_faces (negative pocket + positive boss) and extrude_faces.
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase3-holed-regression", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": {
                    "kind": "rounded_rectangle",
                    "size": [8.0, 5.0],
                    "radius": 0.6,
                    "center": [0.0, 0.0],
                    "segments": 4
                },
                "holes": [
                    { "name": "m1", "kind": "circle", "radius": 0.25, "center": [-3.0, -1.5], "segments": 12 },
                    { "name": "m2", "kind": "circle", "radius": 0.25, "center": [3.0, -1.5], "segments": 12 },
                    { "name": "m3", "kind": "circle", "radius": 0.25, "center": [3.0, 1.5], "segments": 12 },
                    { "name": "m4", "kind": "circle", "radius": 0.25, "center": [-3.0, 1.5], "segments": 12 }
                ],
                "height": 2.0,
                "output_prefix": "enclosure"
            }),
        );
        let sel = client.call_tool_json(
            "select_geometry",
            json!({ "name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99 }),
        );
        assert_eq!(sel["matched_count"], 1);

        // Holed face inset + negative depth pocket in one atomic transaction.
        let pocket = client.call_tool_json(
            "inset_faces",
            json!({
                "target": "$top",
                "distance": 0.15,
                "depth": -0.4,
                "output_prefix": "pocket"
            }),
        );
        assert_eq!(pocket["kernel_op"], "inset_region");
        let roles = pocket["output_roles"].as_array().unwrap();
        assert!(roles.contains(&json!("pocket.inset")));
        assert!(roles.contains(&json!("pocket_extrude.cap")));

        // Follow-up extrude_faces deepening the holed pocket cap face by -0.2 (away from the pocket walls).
        let deepened = client.call_tool_json(
            "extrude_faces",
            json!({
                "target": "$pocket_extrude.cap",
                "distance": -0.2,
                "output_prefix": "deepen"
            }),
        );
        assert_eq!(deepened["kernel_op"], "extrude_region");

        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 2. Stepped collar solid (circle with concentric bore -> positive depth boss).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase3-collar-regression", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": { "kind": "circle", "radius": 2.5, "center": [0.0, 0.0], "segments": 24 },
                "holes": [
                    { "name": "bore", "kind": "circle", "radius": 0.75, "center": [0.0, 0.0], "segments": 24 }
                ],
                "height": 1.0,
                "output_prefix": "collar"
            }),
        );
        client.call_tool_json(
            "select_geometry",
            json!({ "name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99 }),
        );
        let boss = client.call_tool_json(
            "inset_faces",
            json!({
                "target": "$top",
                "distance": 0.35,
                "depth": 0.5,
                "output_prefix": "boss"
            }),
        );
        assert_eq!(boss["kernel_op"], "inset_region");
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(status["mesh"]["faces"].as_u64().unwrap() > 50);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 3. Drilled flange bracket (box - 4 cylinder bolt holes -> bevel_edges(target="all")).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase3-flange-bevel-regression", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [6.0, 4.0, 1.0], "output_prefix": "flange" }),
        );
        for (idx, center) in [
            [-2.0, -1.0, 0.0],
            [2.0, -1.0, 0.0],
            [2.0, 1.0, 0.0],
            [-2.0, 1.0, 0.0],
        ]
        .into_iter()
        .enumerate()
        {
            client.call_tool_json(
                "boolean_op",
                json!({
                    "operation": "difference",
                    "tool": {
                        "kind": "cylinder",
                        "radius": 0.375,
                        "height": 2.0,
                        "segments": 12,
                        "center": center
                    },
                    "output_prefix": format!("hole_{}", idx + 1)
                }),
            );
        }

        let bev = client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "all",
                "width": 0.06,
                "segments": 1,
                "output_prefix": "chamfer"
            }),
        );
        assert!(
            bev["beveled_edge_count"].as_u64().unwrap() >= 4,
            "expected outer flange edges to bevel: {bev}"
        );
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }
}

#[test]
fn mcp_phase4_cad_verbs_and_batched_booleans() {
    // 1. Batched multi-tool boolean_op: disjoint 4-corner bolt holes (single-pass) + overlapping fallback.
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase4-batched-bool", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        // Verify workflow resource documents the 5 new Phase 4 CAD verbs.
        let docs = client.request(
            "resources/read",
            json!({ "uri": "geometry://docs/workflow" }),
        );
        let docs_text = docs["result"]["contents"][0]["text"].as_str().unwrap();
        for verb in [
            "revolve_profile",
            "loft_sections",
            "sweep_profile",
            "shell_solid",
            "plane_cut",
        ] {
            assert!(
                docs_text.contains(verb),
                "workflow docs missing Phase 4 verb {verb}"
            );
        }

        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [6.0, 4.0, 1.0], "output_prefix": "plate" }),
        );

        let batched = client.call_tool_json(
            "boolean_op",
            json!({
                "operation": "difference",
                "tools": [
                    { "kind": "cylinder", "radius": 0.35, "height": 2.0, "segments": 12, "center": [-2.0, -1.0, 0.0] },
                    { "kind": "cylinder", "radius": 0.35, "height": 2.0, "segments": 12, "center": [2.0, -1.0, 0.0] },
                    { "kind": "cylinder", "radius": 0.35, "height": 2.0, "segments": 12, "center": [2.0, 1.0, 0.0] },
                    { "kind": "cylinder", "radius": 0.35, "height": 2.0, "segments": 12, "center": [-2.0, 1.0, 0.0] }
                ],
                "output_prefix": "bolt_holes"
            }),
        );
        assert_eq!(batched["operation"], "difference");
        assert_eq!(batched["tool_count"], 4);
        assert_eq!(batched["batched_single_pass"], true);
        assert_eq!(batched["current_revision"], 2);
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(status["mesh"]["faces"].as_u64().unwrap() > 48);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);

        // Overlapping tools gracefully fall back to sequential atomic passes in the same transaction.
        let overlap = client.call_tool_json(
            "boolean_op",
            json!({
                "operation": "difference",
                "tools": [
                    { "kind": "box", "size": [1.0, 0.6, 2.0], "center": [-0.25, 0.0, 0.0] },
                    { "kind": "box", "size": [1.0, 0.6, 2.0], "center": [0.25, 0.0, 0.0] }
                ],
                "output_prefix": "slot_cut"
            }),
        );
        assert_eq!(overlap["tool_count"], 2);
        assert_eq!(overlap["batched_single_pass"], false);
        assert_eq!(overlap["current_revision"], 3);
        let inter2 = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter2["intersections"].as_array().unwrap().len(), 0);
    }

    // 2. revolve_profile: lathed stepped vase (closed solid touching axis r=0).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase4-revolve", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        let rev = client.call_tool_json(
            "revolve_profile",
            json!({
                "points": [
                    [0.0, 0.0],
                    [1.2, 0.0],
                    [1.2, 0.4],
                    [0.7, 0.8],
                    [0.9, 1.8],
                    [0.6, 2.4],
                    [0.0, 2.4]
                ],
                "segments": 24,
                "angle_deg": 360.0,
                "axis_origin": [0.0, 0.0, 0.0],
                "output_prefix": "vase"
            }),
        );
        assert_eq!(rev["segments"], 24);
        assert_eq!(rev["angle_deg"], 360.0);
        assert_eq!(rev["current_revision"], 1);
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        // 6 non-axis profile edges * 24 segments = 144 faces.
        assert_eq!(status["mesh"]["faces"], 144);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 3. loft_sections: 3-section tapered transition duct (rectangle -> rounded_rectangle -> circle).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase4-loft", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        let loft = client.call_tool_json(
            "loft_sections",
            json!({
                "sections": [
                    {
                        "outer": { "kind": "rectangle", "size": [3.0, 2.0] },
                        "origin": [0.0, 0.0, 0.0],
                        "normal": [0.0, 0.0, 1.0]
                    },
                    {
                        "outer": { "kind": "rounded_rectangle", "size": [2.4, 1.8], "radius": 0.4, "segments": 3 },
                        "origin": [0.0, 0.0, 1.5],
                        "normal": [0.0, 0.0, 1.0]
                    },
                    {
                        "outer": { "kind": "circle", "radius": 0.9, "segments": 16 },
                        "origin": [0.0, 0.0, 3.0],
                        "normal": [0.0, 0.0, 1.0]
                    }
                ],
                "capped": true,
                "output_prefix": "duct"
            }),
        );
        assert_eq!(loft["section_count"], 3);
        assert_eq!(loft["capped"], true);
        assert_eq!(loft["corner_count"], 16);
        assert_eq!(loft["resampled_sections"], true);
        assert_eq!(loft["current_revision"], 1);
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        // 16 corners * 2 spans + 2 caps = 34 faces.
        assert_eq!(status["mesh"]["faces"], 34);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 4. sweep_profile: 3D bent tube/rail along a multi-point path.
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase4-sweep", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        let swept = client.call_tool_json(
            "sweep_profile",
            json!({
                "profile": { "kind": "circle", "radius": 0.25, "segments": 12 },
                "path": [
                    [0.0, 0.0, 0.0],
                    [2.0, 0.0, 0.0],
                    [3.5, 1.5, 0.0],
                    [3.5, 3.5, 1.5]
                ],
                "closed": false,
                "capped": true,
                "output_prefix": "rail"
            }),
        );
        assert_eq!(swept["path_points"], 4);
        assert_eq!(swept["closed"], false);
        assert_eq!(swept["capped"], true);
        assert_eq!(swept["current_revision"], 1);
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(status["mesh"]["faces"].as_u64().unwrap() >= 74);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 5. shell_solid: hollow open-top box enclosure with open_faces="$top" and thickness=0.15.
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase4-shell", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [4.0, 3.0, 2.0], "output_prefix": "enclosure" }),
        );
        client.call_tool_json(
            "select_geometry",
            json!({ "name": "top", "normal": [0.0, 0.0, 1.0], "min_dot": 0.99 }),
        );

        let shelled = client.call_tool_json(
            "shell_solid",
            json!({
                "thickness": 0.15,
                "open_faces": "$top",
                "direction": "inward",
                "output_prefix": "hollow_box"
            }),
        );
        assert_eq!(shelled["kernel_op"], "quad_shell");
        assert_eq!(shelled["direction"], "inward");
        assert_eq!(shelled["removed_face_count"], 1);
        assert_eq!(shelled["current_revision"], 3);
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        // 5 outer + 5 inner + 4 top rim quads = 14 quad faces.
        assert_eq!(status["mesh"]["faces"], 14);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 6. plane_cut: angled slice with cap=true + explore_variants step compatibility.
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase4-plane-cut", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [4.0, 4.0, 4.0], "output_prefix": "block" }),
        );

        // Explore two angled plane_cut variants via flat steps before committing directly.
        let variants_res = client.call_tool(
            "explore_variants",
            json!({
                "view": "three_quarter",
                "tile_size": 160,
                "variants": [
                    {
                        "name": "keep_neg",
                        "steps": [
                            { "op": "plane_cut", "origin": [0.0, 0.0, 0.5], "normal": [1.0, 0.0, 1.0], "keep": "negative", "cap": true }
                        ]
                    },
                    {
                        "name": "keep_pos",
                        "steps": [
                            { "op": "plane_cut", "origin": [0.0, 0.0, 0.5], "normal": [1.0, 0.0, 1.0], "keep": "positive", "cap": true }
                        ]
                    }
                ]
            }),
        );
        assert_ne!(
            variants_res["isError"], true,
            "explore_variants with plane_cut failed: {variants_res}"
        );
        let v_meta: Value =
            serde_json::from_str(variants_res["content"][1]["text"].as_str().unwrap()).unwrap();
        assert_eq!(v_meta["valid_count"], 2);

        let cut = client.call_tool_json(
            "plane_cut",
            json!({
                "origin": [0.0, 0.0, 0.5],
                "normal": [1.0, 0.0, 1.0],
                "keep": "negative",
                "cap": true,
                "cap_material": 2,
                "output_prefix": "miter"
            }),
        );
        assert_eq!(cut["keep"], "negative");
        assert_eq!(cut["cap"], true);
        assert_eq!(cut["cap_material"], 2);
        assert_eq!(cut["current_revision"], 2);
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(status["mesh"]["faces"].as_u64().unwrap() >= 6);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }
}

#[test]
fn mcp_phase5_blind_trial_friction_fixes() {
    let assert_exact_bounds =
        |client: &mut McpClient, expected_min: [f64; 3], expected_max: [f64; 3]| {
            let preview = client.call_tool(
                "render_preview",
                json!({
                    "view": "three_quarter",
                    "width": 64,
                    "height": 64,
                    "aa": false
                }),
            );
            assert_ne!(preview["isError"], true, "render_preview failed: {preview}");
            let meta: Value =
                serde_json::from_str(preview["content"][1]["text"].as_str().unwrap()).unwrap();
            let min = meta["bounds"]["min"].as_array().unwrap();
            let max = meta["bounds"]["max"].as_array().unwrap();
            for axis in 0..3 {
                let lo = min[axis].as_f64().unwrap();
                let hi = max[axis].as_f64().unwrap();
                assert!(
                    (lo - expected_min[axis]).abs() < 1e-3,
                    "min[{axis}] expected {}, got {lo} (bounds={})",
                    expected_min[axis],
                    meta["bounds"]
                );
                assert!(
                    (hi - expected_max[axis]).abs() < 1e-3,
                    "max[{axis}] expected {}, got {hi} (bounds={})",
                    expected_max[axis],
                    meta["bounds"]
                );
            }
        };

    // 1. Blind trial adapter: 60x40x18 rounded-rectangle prism -> bevel_edges(target="all", width=0.7, segments=1)
    //    -> inset_faces recessed pocket -> batched 5-hole boolean_op(tools=[...]).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase5-rounded-rect-adapter", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        // Verify workflow docs cover Phase 5 improvements.
        let docs = client.request(
            "resources/read",
            json!({ "uri": "geometry://docs/workflow" }),
        );
        let docs_text = docs["result"]["contents"][0]["text"].as_str().unwrap();
        assert!(docs_text.contains("planar_cap_chamfer"));
        assert!(docs_text.contains("declared quad surfaces"));

        client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": {
                    "kind": "rounded_rectangle",
                    "size": [60.0, 40.0],
                    "radius": 4.0,
                    "segments": 6
                },
                "height": 18.0,
                "output_prefix": "body"
            }),
        );

        let chamfer = client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "all",
                "width": 0.7,
                "segments": 1,
                "output_prefix": "chamfer"
            }),
        );
        assert_eq!(chamfer["kernel_op"], "planar_cap_chamfer");
        assert_eq!(chamfer["chamfered_caps"], 2);
        let inset_roles = chamfer["inset_roles"].as_array().unwrap();
        assert_eq!(inset_roles.len(), 2);
        let top_inset_role = inset_roles[0].as_str().unwrap().to_owned();

        let inter1 = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter1["intersections"].as_array().unwrap().len(), 0);
        assert_exact_bounds(&mut client, [-30.0, -20.0, 0.0], [30.0, 20.0, 18.0]);

        // Recessed pocket in the chamfered top cap face.
        let pocket = client.call_tool_json(
            "inset_faces",
            json!({
                "target": format!("${top_inset_role}"),
                "distance": 2.5,
                "depth": -4.0,
                "output_prefix": "pocket"
            }),
        );
        assert_eq!(pocket["current_revision"], 3);
        let inter2 = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter2["intersections"].as_array().unwrap().len(), 0);

        // Batched 5-hole boolean_op (4 corner mounting bores + 1 center through-bore).
        let holes = client.call_tool_json(
            "boolean_op",
            json!({
                "operation": "difference",
                "tools": [
                    { "kind": "cylinder", "radius": 2.5, "height": 24.0, "segments": 12, "center": [-22.0, -12.0, 9.0] },
                    { "kind": "cylinder", "radius": 2.5, "height": 24.0, "segments": 12, "center": [22.0, -12.0, 9.0] },
                    { "kind": "cylinder", "radius": 2.5, "height": 24.0, "segments": 12, "center": [22.0, 12.0, 9.0] },
                    { "kind": "cylinder", "radius": 2.5, "height": 24.0, "segments": 12, "center": [-22.0, 12.0, 9.0] },
                    { "kind": "cylinder", "radius": 6.0, "height": 24.0, "segments": 16, "center": [0.0, 0.0, 9.0] }
                ],
                "output_prefix": "bores"
            }),
        );
        assert_eq!(holes["tool_count"], 5);
        assert_eq!(holes["batched_single_pass"], true);
        assert_eq!(holes["boolean_passes"], 1);
        let inter3 = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter3["intersections"].as_array().unwrap().len(), 0);
        assert_exact_bounds(&mut client, [-30.0, -20.0, 0.0], [30.0, 20.0, 18.0]);
    }

    // 2. Explicit perimeter edge loop target ("$body.edges.top_outer") on 60x40x18 rounded-rectangle prism.
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase5-edge-loop-chamfer", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": {
                    "kind": "rounded_rectangle",
                    "size": [60.0, 40.0],
                    "radius": 4.0,
                    "segments": 6
                },
                "height": 18.0,
                "output_prefix": "body"
            }),
        );

        let chamfer = client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "$body.edges.top_outer",
                "width": 0.7,
                "segments": 1,
                "output_prefix": "top_chamfer"
            }),
        );
        assert_eq!(chamfer["kernel_op"], "planar_cap_chamfer");
        assert_eq!(chamfer["chamfered_caps"], 1);
        assert_eq!(chamfer["inset_roles"], json!(["top_chamfer.inset"]));
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
        assert_exact_bounds(&mut client, [-30.0, -20.0, 0.0], [30.0, 20.0, 18.0]);
    }

    // 3. Seamless loft_sections (3-section transition duct) -> boolean_op(operation="difference", tool=cylinder).
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase5-loft-boolean", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "loft_sections",
            json!({
                "sections": [
                    {
                        "outer": { "kind": "rectangle", "size": [3.0, 2.0] },
                        "origin": [0.0, 0.0, 0.0],
                        "normal": [0.0, 0.0, 1.0]
                    },
                    {
                        "outer": { "kind": "rounded_rectangle", "size": [2.4, 1.8], "radius": 0.4, "segments": 3 },
                        "origin": [0.0, 0.0, 1.5],
                        "normal": [0.0, 0.0, 1.0]
                    },
                    {
                        "outer": { "kind": "circle", "radius": 0.9, "segments": 16 },
                        "origin": [0.0, 0.0, 3.0],
                        "normal": [0.0, 0.0, 1.0]
                    }
                ],
                "capped": true,
                "output_prefix": "duct"
            }),
        );

        let cut = client.call_tool_json(
            "boolean_op",
            json!({
                "operation": "difference",
                "tool": {
                    "kind": "cylinder",
                    "radius": 0.45,
                    "height": 4.0,
                    "segments": 12,
                    "center": [0.0, 0.0, 1.5]
                },
                "output_prefix": "duct_bore"
            }),
        );
        assert_eq!(cut["auto_triangulated_quads"], true);
        assert!(cut["triangulated_quad_count"].as_u64().unwrap() > 0);
        assert_eq!(cut["current_revision"], 2);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }

    // 4. Bounded disjoint chunking fallback when tools contain an overlapping pair alongside disjoint cuts.
    {
        let mut client = McpClient::spawn();
        client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase5-chunked-boolean", "version": "0.1.0" }
            }),
        );
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [12.0, 6.0, 1.0], "output_prefix": "plate" }),
        );

        let chunked = client.call_tool_json(
            "boolean_op",
            json!({
                "operation": "difference",
                "tools": [
                    { "kind": "box", "size": [0.8, 0.8, 2.0], "center": [-4.5, -1.5, 0.0] },
                    { "kind": "box", "size": [0.8, 0.8, 2.0], "center": [-1.5, -1.5, 0.0] },
                    { "kind": "box", "size": [0.8, 0.8, 2.0], "center": [1.5, -1.5, 0.0] },
                    { "kind": "box", "size": [0.8, 0.8, 2.0], "center": [4.5, -1.5, 0.0] },
                    { "kind": "box", "size": [0.8, 0.8, 2.0], "center": [-4.5, 1.5, 0.0] },
                    { "kind": "box", "size": [1.2, 0.8, 2.0], "center": [0.0, 1.5, 0.0] },
                    { "kind": "box", "size": [1.2, 0.8, 2.0], "center": [0.5, 1.5, 0.0] }
                ],
                "output_prefix": "slots"
            }),
        );
        assert_eq!(chunked["tool_count"], 7);
        assert_eq!(chunked["batched_single_pass"], false);
        assert_eq!(chunked["boolean_passes"], 2);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
    }
}

fn http_get(addr: &str, path: &str) -> (String, String, String) {
    use std::{io::Read, net::TcpStream, time::Duration};
    let mut stream = TcpStream::connect(addr).expect("connect to live server");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    stream.flush().unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .expect("HTTP response header/body separator");
    let status_line = head.lines().next().unwrap_or("").to_owned();
    (status_line, head.to_owned(), body.to_owned())
}

fn read_sse_event(reader: &mut BufReader<std::net::TcpStream>) -> (String, Value) {
    let mut event_name = String::new();
    let mut data_lines = Vec::new();
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).expect("read SSE line");
        assert!(n > 0, "unexpected EOF while reading SSE event");
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if !event_name.is_empty() || !data_lines.is_empty() {
                let data_joined = data_lines.join("\n");
                let payload: Value =
                    serde_json::from_str(&data_joined).expect("valid JSON in SSE data");
                return (event_name, payload);
            }
            continue;
        }
        if trimmed.starts_with(':') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("event:") {
            event_name = rest.trim().to_owned();
        } else if let Some(rest) = trimmed.strip_prefix("data:") {
            data_lines.push(rest.trim().to_owned());
        }
    }
}

#[test]
fn mcp_live_http_sse_viewport_streams_revisions_without_disk_io() {
    use std::{net::TcpStream, sync::mpsc, time::Duration};

    // Verify --live-port is rejected on non-mcp subcommands.
    let bad_run = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
        .args(["run", "--reference", "--live-port", "0"])
        .output()
        .expect("run mesh-cli with invalid --live-port");
    assert_eq!(bad_run.status.code(), Some(2));

    let mut client = McpClient::spawn_with_args(&["mcp", "--reference", "--live-port", "0"]);

    // 1. Initialize handshake exposes live_url in serverInfo and instructions.
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "live-viewport-test", "version": "0.1.0" }
        }),
    );
    let init_live_url = init["result"]["serverInfo"]["live_url"]
        .as_str()
        .expect("serverInfo.live_url")
        .to_owned();
    assert!(
        init_live_url.starts_with("http://127.0.0.1:") && init_live_url.ends_with('/'),
        "unexpected live_url: {init_live_url}"
    );
    assert!(
        init["result"]["instructions"]
            .as_str()
            .unwrap()
            .contains(&init_live_url)
    );
    client.send_notification("notifications/initialized", json!({}));

    // 2. Read geometry://session/status to get live_url.
    let status_res = client.request(
        "resources/read",
        json!({ "uri": "geometry://session/status" }),
    );
    let status_json: Value = serde_json::from_str(
        status_res["result"]["contents"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .expect("valid session status JSON");
    let live_url = status_json["live_url"]
        .as_str()
        .expect("session status live_url")
        .to_owned();
    assert_eq!(live_url, init_live_url);

    let addr = live_url
        .strip_prefix("http://")
        .and_then(|s| s.strip_suffix('/'))
        .expect("host:port in live_url")
        .to_owned();

    // 3. GET / serves live-mode HTML viewer with loadSnapshot; unknown path returns 404.
    let (status_line, headers, body) = http_get(&addr, "/");
    assert!(
        status_line.starts_with("HTTP/1.1 200 OK"),
        "GET / status: {status_line}"
    );
    assert!(
        headers.to_ascii_lowercase().contains("text/html"),
        "GET / headers: {headers}"
    );
    assert!(body.contains("__MESH_LIVE_MODE__"));
    assert!(body.contains("loadSnapshot"));

    let (not_found_status, _, _) = http_get(&addr, "/missing");
    assert!(
        not_found_status.starts_with("HTTP/1.1 404"),
        "expected 404, got: {not_found_status}"
    );

    // 4. Open background GET /events SSE stream on a second TcpStream.
    let (tx, rx) = mpsc::channel();
    let sse_addr = addr.clone();
    let sse_thread = std::thread::spawn(move || {
        let mut stream = TcpStream::connect(&sse_addr).expect("connect SSE");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(
            stream,
            "GET /events HTTP/1.1\r\nHost: {sse_addr}\r\nAccept: text/event-stream\r\n\r\n"
        )
        .unwrap();
        stream.flush().unwrap();

        let mut reader = BufReader::new(stream);
        let mut status = String::new();
        reader.read_line(&mut status).unwrap();
        assert!(
            status.starts_with("HTTP/1.1 200 OK"),
            "SSE status: {status}"
        );
        let mut saw_event_stream = false;
        let mut header_line = String::new();
        loop {
            header_line.clear();
            reader.read_line(&mut header_line).unwrap();
            if header_line == "\r\n" || header_line == "\n" {
                break;
            }
            if header_line
                .to_ascii_lowercase()
                .contains("text/event-stream")
            {
                saw_event_stream = true;
            }
        }
        assert!(saw_event_stream, "missing text/event-stream header");

        // Initial revision: 0 event
        let first = read_sse_event(&mut reader);
        tx.send(first).unwrap();

        // Next revision: 1 event after build_primitive
        let second = read_sse_event(&mut reader);
        tx.send(second).unwrap();
    });

    let (ev0, data0) = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("initial SSE event within 2s");
    assert_eq!(ev0, "revision");
    assert_eq!(data0["revision"], 0);
    assert_eq!(data0["vertices"], 0);
    assert_eq!(data0["faces"], 0);

    // 5. Call build_primitive(kind="box", size=[2,2,2]) and verify SSE push within 2s.
    let built = client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [2.0, 2.0, 2.0] }),
    );
    assert_eq!(built["current_revision"], 1);

    let (ev1, data1) = rx
        .recv_timeout(Duration::from_secs(2))
        .expect("revision 1 SSE event within 2s");
    assert_eq!(ev1, "revision");
    assert_eq!(data1["revision"], 1);
    assert_eq!(data1["faces"], 6);
    assert_eq!(data1["vertices"], 8);
    sse_thread.join().expect("SSE reader thread joined cleanly");

    // 6. Fetch GET /snapshot.json and verify 8 vertices / 12 triangles.
    let (snap_status, snap_headers, snap_body) = http_get(&addr, "/snapshot.json");
    assert!(
        snap_status.starts_with("HTTP/1.1 200 OK"),
        "GET /snapshot.json status: {snap_status}"
    );
    assert!(
        snap_headers
            .to_ascii_lowercase()
            .contains("application/json"),
        "GET /snapshot.json headers: {snap_headers}"
    );
    let snapshot: Value = serde_json::from_str(&snap_body).expect("valid snapshot JSON");
    assert_eq!(snapshot["revision"], "1");
    assert_eq!(snapshot["positions"].as_array().unwrap().len(), 8);
    assert_eq!(snapshot["triangles"].as_array().unwrap().len(), 12);
    assert_eq!(snapshot["faces"].as_array().unwrap().len(), 6);

    // 7. Close MCP stdin and verify clean exit code 0 within 5 seconds.
    let (exit_status, stderr_text) = client.close_and_wait(Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    assert!(
        stderr_text.contains(&format!("mold mcp live viewport listening on {live_url}")),
        "expected startup message on stderr, got: {stderr_text}"
    );
}

#[test]
fn mcp_phase9_holed_bevel_chained_boolean_order_subdiv4_and_compact_gbin() {
    let init_client = |name: &str| -> McpClient {
        let mut client = McpClient::spawn();
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": name, "version": "0.1.0" }
            }),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        client.send_notification("notifications/initialized", json!({}));
        client
    };

    let assert_nema23_bounds_and_euler = |client: &mut McpClient, expected_euler: i64| -> u64 {
        let full = client.call_tool_json("inspect_scene", json!({ "view": "full" }));
        let mesh = &full["mesh"];
        assert_eq!(
            mesh["euler_characteristic"].as_i64(),
            Some(expected_euler),
            "unexpected Euler characteristic: {mesh}"
        );
        assert_eq!(
            mesh["boundary_edges"].as_u64(),
            Some(0),
            "expected watertight mesh with 0 boundary edges"
        );
        let min = mesh["bounds"]["min"].as_array().unwrap();
        let max = mesh["bounds"]["max"].as_array().unwrap();
        let expected_min = [-28.2, -28.2, 0.0];
        let expected_max = [28.2, 28.2, 12.0];
        for axis in 0..3 {
            let lo = min[axis].as_f64().unwrap();
            let hi = max[axis].as_f64().unwrap();
            assert!(
                (lo - expected_min[axis]).abs() < 1e-3,
                "min[{axis}] expected {}, got {lo} (bounds={})",
                expected_min[axis],
                mesh["bounds"]
            );
            assert!(
                (hi - expected_max[axis]).abs() < 1e-3,
                "max[{axis}] expected {}, got {hi} (bounds={})",
                expected_max[axis],
                mesh["bounds"]
            );
        }
        mesh["faces"].as_u64().unwrap()
    };

    let assert_corner_hole_radius = |client: &mut McpClient| {
        // 20-segment circle at (23.57, 23.57) with R=2.6: ray through facet 0 midpoint at pi/20.
        let half_step = std::f64::consts::PI / 20.0;
        let dir = [half_step.cos(), half_step.sin(), 0.0];
        for z in [6.0, 11.9] {
            let ray = client.call_tool_json(
                "measure_geometry",
                json!({
                    "mode": "ray_cast",
                    "origin": [23.57, 23.57, z],
                    "direction": dir
                }),
            );
            let dist = ray["hit"]["distance"]
                .as_f64()
                .unwrap_or_else(|| panic!("expected corner hole ray hit at z={z}: {ray}"));
            let measured_radius = dist / half_step.cos();
            assert!(
                (measured_radius - 2.6).abs() < 1e-3,
                "corner hole radius at z={z} expected 2.600 mm, got {measured_radius:.6} mm (hit={ray})"
            );
        }
    };

    let nema23_holes = || {
        json!([
            { "name": "bore", "kind": "circle", "center": [0.0, 0.0], "radius": 11.0, "segments": 32 },
            { "name": "mount_1", "kind": "circle", "center": [-23.57, -23.57], "radius": 2.6, "segments": 20 },
            { "name": "mount_2", "kind": "circle", "center": [23.57, -23.57], "radius": 2.6, "segments": 20 },
            { "name": "mount_3", "kind": "circle", "center": [23.57, 23.57], "radius": 2.6, "segments": 20 },
            { "name": "mount_4", "kind": "circle", "center": [-23.57, 23.57], "radius": 2.6, "segments": 20 }
        ])
    };

    // 1a. Holed-face outer-only bevel_edges via explicit "$body.edges.top_outer" & "$body.edges.bottom_outer".
    {
        let mut client = init_client("phase9-holed-outer-bevel-loops");
        client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": {
                    "kind": "rounded_rectangle",
                    "size": [56.4, 56.4],
                    "radius": 6.0,
                    "segments": 8
                },
                "holes": nema23_holes(),
                "height": 12.0,
                "output_prefix": "body"
            }),
        );

        let top_chamfer = client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "$body.edges.top_outer",
                "width": 0.8,
                "segments": 1,
                "output_prefix": "top_chamfer"
            }),
        );
        assert_eq!(top_chamfer["kernel_op"], "planar_cap_chamfer");
        assert_eq!(top_chamfer["chamfered_caps"], 1);

        let bottom_chamfer = client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "$body.edges.bottom_outer",
                "width": 0.8,
                "segments": 1,
                "output_prefix": "bottom_chamfer"
            }),
        );
        assert_eq!(bottom_chamfer["kernel_op"], "planar_cap_chamfer");
        assert_eq!(bottom_chamfer["chamfered_caps"], 1);

        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
        assert_nema23_bounds_and_euler(&mut client, -8);
        assert_corner_hole_radius(&mut client);
    }

    // 1b. Holed-face outer-only bevel_edges via target="all" on the same 5-hole NEMA-23 solid.
    {
        let mut client = init_client("phase9-holed-outer-bevel-all");
        client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": {
                    "kind": "rounded_rectangle",
                    "size": [56.4, 56.4],
                    "radius": 6.0,
                    "segments": 8
                },
                "holes": nema23_holes(),
                "height": 12.0,
                "output_prefix": "body"
            }),
        );

        let all_chamfer = client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "all",
                "width": 0.8,
                "segments": 1,
                "output_prefix": "chamfer"
            }),
        );
        assert_eq!(all_chamfer["kernel_op"], "planar_cap_chamfer");
        assert_eq!(all_chamfer["chamfered_caps"], 2);

        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
        assert_nema23_bounds_and_euler(&mut client, -8);
        assert_corner_hole_radius(&mut client);
    }

    // 2 & 3. Chained concentric Boolean order-independence (pilot recess FIRST, 5 through-holes SECOND)
    //        + GEOMBIN1 v2 compact checkpoint (< 350 KB) and load_binary roundtrip.
    {
        let mut client = init_client("phase9-chained-boolean-and-gbin");
        client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": {
                    "kind": "rounded_rectangle",
                    "size": [56.4, 56.4],
                    "radius": 6.0,
                    "segments": 8
                },
                "height": 12.0,
                "output_prefix": "body"
            }),
        );

        let chamfer = client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "all",
                "width": 0.8,
                "segments": 1,
                "output_prefix": "chamfer"
            }),
        );
        assert_eq!(chamfer["kernel_op"], "planar_cap_chamfer");
        assert_eq!(chamfer["chamfered_caps"], 2);

        // Cut 36-seg pilot recess (R=19.05, Z=8.5..13.5) FIRST.
        let pilot = client.call_tool_json(
            "boolean_op",
            json!({
                "operation": "difference",
                "tool": {
                    "kind": "cylinder",
                    "radius": 19.05,
                    "height": 5.0,
                    "segments": 36,
                    "center": [0.0, 0.0, 11.0]
                },
                "output_prefix": "pilot_recess"
            }),
        );
        assert_eq!(pilot["operation"], "difference");
        assert_eq!(pilot["current_revision"], 3);

        // Cut 5 through-holes (32-seg R=11 + 4x20-seg R=2.6) SECOND in a single batched pass.
        let holes = client.call_tool_json(
            "boolean_op",
            json!({
                "operation": "difference",
                "tools": [
                    { "kind": "cylinder", "radius": 11.0, "height": 16.0, "segments": 32, "center": [0.0, 0.0, 6.0] },
                    { "kind": "cylinder", "radius": 2.6, "height": 16.0, "segments": 20, "center": [-23.57, -23.57, 6.0] },
                    { "kind": "cylinder", "radius": 2.6, "height": 16.0, "segments": 20, "center": [23.57, -23.57, 6.0] },
                    { "kind": "cylinder", "radius": 2.6, "height": 16.0, "segments": 20, "center": [23.57, 23.57, 6.0] },
                    { "kind": "cylinder", "radius": 2.6, "height": 16.0, "segments": 20, "center": [-23.57, 23.57, 6.0] }
                ],
                "output_prefix": "through_holes"
            }),
        );
        assert_eq!(holes["tool_count"], 5);
        assert_eq!(holes["batched_single_pass"], true);
        assert_eq!(holes["boolean_passes"], 1);
        assert_eq!(holes["current_revision"], 4);

        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);
        let expected_faces = assert_nema23_bounds_and_euler(&mut client, -8);

        // 3. GEOMBIN1 v2 compact checkpoint: save_binary (< 350_000 bytes) + load_binary roundtrip.
        let out_dir = temp_dir("phase9-gbin");
        let bin_path = out_dir.join("nema23_flange.gbin");
        let saved_bin = client.call_tool_json(
            "export_mesh",
            json!({
                "action": "save_binary",
                "path": bin_path.to_str().unwrap()
            }),
        );
        let file_bytes = std::fs::metadata(&bin_path).unwrap().len();
        assert!(
            file_bytes > 0 && file_bytes < 350_000,
            "expected compact GEOMBIN1 v2 checkpoint < 350_000 bytes, got {file_bytes} bytes ({saved_bin})"
        );
        assert_eq!(saved_bin["bytes"].as_u64(), Some(file_bytes));

        let mut reader_client = init_client("phase9-gbin-roundtrip");
        let loaded = reader_client.call_tool_json(
            "export_mesh",
            json!({
                "action": "load_binary",
                "path": bin_path.to_str().unwrap(),
                "detail": "compact"
            }),
        );
        assert_eq!(loaded["revision"], saved_bin["revision"]);
        assert_eq!(loaded["mesh"]["faces"].as_u64(), Some(expected_faces));
        let loaded_inter =
            reader_client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(loaded_inter["intersections"].as_array().unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&out_dir);
    }

    // 4. subdivide_or_smooth(levels=4) in ONE call -> 1,536 faces & 0 self-intersections,
    //    plus actionable check_quality(mode='preflight') UX on missing/empty request.
    {
        let mut client = init_client("phase9-subdiv4-and-preflight-ux");
        client.call_tool_json(
            "build_primitive",
            json!({ "kind": "box", "size": [2.0, 2.0, 2.0], "output_prefix": "cube" }),
        );

        let sub = client.call_tool_json(
            "subdivide_or_smooth",
            json!({
                "levels": 4,
                "output_prefix": "smooth4"
            }),
        );
        assert_eq!(sub["levels"], 4);
        assert_eq!(sub["current_revision"], 2);

        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert_eq!(status["mesh"]["faces"], 1536);
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(inter["intersections"].as_array().unwrap().len(), 0);

        for bad_args in [
            json!({ "mode": "preflight" }),
            json!({ "mode": "preflight", "request": {} }),
        ] {
            let err_res = client.call_tool("check_quality", bad_args);
            assert_eq!(err_res["isError"], true);
            let err_text = err_res["content"][0]["text"].as_str().unwrap();
            assert!(
                err_text.contains("inspect_scene(view='full', detail='compact')"),
                "expected inspect_scene guidance in preflight error: {err_text}"
            );
            assert!(
                err_text.contains("check_quality(mode='mesh_quality')"),
                "expected mesh_quality guidance in preflight error: {err_text}"
            );
        }
    }
}

#[test]
fn mcp_phase10_game_asset_pipeline_pbr_uv_lods_collision_deform_and_glb_bundle() {
    let mut client = McpClient::spawn();
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase10-game-asset-pipeline", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    client.send_notification("notifications/initialized", json!({}));

    let png_magic: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

    // 1. Model & Deform: rounded-rectangle crate -> top bevel -> recessed top pocket -> taper + bend preview.
    client.call_tool_json(
        "sketch_extrude",
        json!({
            "outer": {
                "kind": "rounded_rectangle",
                "size": [2.0, 2.0],
                "radius": 0.25,
                "segments": 4
            },
            "height": 1.6,
            "output_prefix": "crate"
        }),
    );

    client.call_tool_json(
        "bevel_edges",
        json!({
            "target": "$crate.edges.top_outer",
            "width": 0.1,
            "segments": 1,
            "output_prefix": "top_bevel"
        }),
    );

    let pocket = client.call_tool_json(
        "boolean_op",
        json!({
            "operation": "difference",
            "tool": {
                "kind": "box",
                "size": [0.9, 0.9, 0.6],
                "center": [0.0, 0.0, 1.6]
            },
            "output_prefix": "top_pocket"
        }),
    );
    assert_eq!(pocket["operation"], "difference");

    let tapered = client.call_tool_json(
        "deform_mesh",
        json!({
            "mode": "taper",
            "axis": "z",
            "factor": 0.88,
            "auto_triangulate": true
        }),
    );
    assert!(
        tapered["current_revision"].as_u64().is_some(),
        "expected committed revision from deform_mesh(taper): {tapered}"
    );
    let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
    assert_eq!(
        inter["intersections"].as_array().unwrap().len(),
        0,
        "expected 0 self-intersections after taper: {inter}"
    );

    // Non-Z axis bend with prepare_only=true verifies axis bracketing & atomic preview.
    let bend_preview = client.call_tool_json(
        "deform_mesh",
        json!({
            "mode": "bend",
            "axis": "x",
            "angle_deg": 10.0,
            "prepare_only": true
        }),
    );
    let bend_token = bend_preview["token"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("expected preview token from deform_mesh(prepare_only=true): {bend_preview}")
        })
        .to_owned();
    client.call_tool_json("discard_edit", json!({ "token": bend_token }));

    // 2. PBR Materials & Material Preview.
    client.call_tool_json(
        "assign_material",
        json!({
            "name": "painted_steel",
            "target": "all",
            "base_color": [0.22, 0.28, 0.34, 1.0],
            "metallic": 0.85,
            "roughness": 0.35
        }),
    );

    let top_sel = client.call_tool_json(
        "select_geometry",
        json!({
            "name": "top_faces",
            "normal": [0.0, 0.0, 1.0],
            "min_dot": 0.9
        }),
    );
    assert!(
        top_sel["matched_count"].as_u64().unwrap_or(0) >= 1,
        "expected at least 1 top face match: {top_sel}"
    );

    let mat2 = client.call_tool_json(
        "assign_material",
        json!({
            "name": "emissive_core",
            "target": "$top_faces",
            "base_color": [0.1, 0.8, 1.0, 1.0],
            "metallic": 0.0,
            "roughness": 0.2,
            "emissive": [0.2, 0.8, 1.0]
        }),
    );
    assert_eq!(
        mat2["total_materials"].as_u64(),
        Some(2),
        "expected total_materials == 2: {mat2}"
    );

    let mat_preview = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "material",
            "view": "three_quarter",
            "size": 128
        }),
    );
    assert_ne!(
        mat_preview["isError"], true,
        "material preview failed: {mat_preview}"
    );
    let mat_png = STANDARD
        .decode(mat_preview["content"][0]["data"].as_str().unwrap())
        .expect("valid base64 PNG for material preview");
    assert_eq!(
        &mat_png[..8],
        &png_magic,
        "valid PNG magic for material preview"
    );

    // 3. Smart UV Unwrap & Pack.
    let uv = client.call_tool_json(
        "unwrap_and_pack_uvs",
        json!({
            "mode": "smart",
            "angle_limit_deg": 45.0,
            "margin": 0.02,
            "texture_size": 1024
        }),
    );
    let uv_report = &uv["uv_report"];
    assert_eq!(
        uv_report["overlap_count"].as_u64(),
        Some(0),
        "expected 0 UV overlaps: {uv}"
    );
    assert_eq!(
        uv_report["out_of_tile_count"].as_u64(),
        Some(0),
        "expected 0 out-of-tile UVs: {uv}"
    );
    assert!(
        uv_report["chart_count"].as_u64().unwrap_or(0) >= 2,
        "expected chart_count >= 2: {uv}"
    );
    assert!(
        uv_report["utilization"].as_f64().unwrap_or(0.0) > 0.25,
        "expected utilization > 0.25: {uv}"
    );
    assert!(
        uv_report["seam_edge_count"].as_u64().unwrap_or(0) > 0,
        "expected seam_edge_count > 0: {uv}"
    );

    // 4. Multi-Level LODs & LOD Preview.
    let full_before_lod = client.call_tool_json("inspect_scene", json!({ "view": "full" }));
    let lods_resp = client.call_tool_json(
        "generate_lods",
        json!({
            "ratios": [0.6, 0.35],
            "method": "qem"
        }),
    );
    let lods = lods_resp["lods"]
        .as_array()
        .unwrap_or_else(|| panic!("expected lods array: {lods_resp}"));
    assert_eq!(lods.len(), 2, "expected 2 generated LODs: {lods_resp}");
    let lod_tris = |entry: &Value| -> u64 {
        entry["triangles"]
            .as_u64()
            .or_else(|| entry["actual_triangles"].as_u64())
            .or_else(|| entry["triangle_count"].as_u64())
            .unwrap_or_else(|| panic!("missing triangle count in LOD entry: {entry}"))
    };
    let source_tris = lods_resp["source_triangles"]
        .as_u64()
        .or_else(|| lods_resp["source_triangle_count"].as_u64())
        .or_else(|| full_before_lod["mesh"]["triangles"].as_u64())
        .expect("source triangle count");
    let lod1_tris = lod_tris(&lods[0]);
    let lod2_tris = lod_tris(&lods[1]);
    assert!(
        lod1_tris < source_tris,
        "expected lod1 ({lod1_tris}) < source ({source_tris}): {lods_resp}"
    );
    assert!(
        lod2_tris > 0 && lod2_tris < lod1_tris,
        "expected 0 < lod2 ({lod2_tris}) < lod1 ({lod1_tris}): {lods_resp}"
    );

    let lod_preview = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "lod_level": 1,
            "view": "three_quarter",
            "size": 128
        }),
    );
    assert_ne!(
        lod_preview["isError"], true,
        "LOD preview failed: {lod_preview}"
    );
    let lod_png = STANDARD
        .decode(lod_preview["content"][0]["data"].as_str().unwrap())
        .expect("valid base64 PNG for LOD preview");
    assert_eq!(&lod_png[..8], &png_magic, "valid PNG magic for LOD preview");

    // 5. Auto-Fitted Collision Hulls.
    let convex = client.call_tool_json(
        "build_collision_hull",
        json!({
            "mode": "convex_hull",
            "name_prefix": "sci_fi_crate"
        }),
    );
    assert_eq!(
        convex["collider_count"].as_u64(),
        Some(1),
        "expected 1 convex_hull collider: {convex}"
    );
    assert!(
        convex["containment_ratio"].as_f64().unwrap_or(0.0) >= 0.999,
        "expected convex_hull containment_ratio >= 0.999: {convex}"
    );

    let obb = client.call_tool_json(
        "build_collision_hull",
        json!({
            "mode": "obb",
            "name_prefix": "sci_fi_crate"
        }),
    );
    assert_eq!(
        obb["collider_count"].as_u64(),
        Some(1),
        "expected 1 obb collider: {obb}"
    );
    assert!(
        obb["containment_ratio"].as_f64().unwrap_or(0.0) >= 0.999,
        "expected obb containment_ratio >= 0.999: {obb}"
    );

    let compound = client.call_tool_json(
        "build_collision_hull",
        json!({
            "mode": "compound_convex",
            "max_parts": 4,
            "name_prefix": "sci_fi_crate"
        }),
    );
    assert!(
        compound["collider_count"].as_u64().unwrap_or(0) >= 1,
        "expected compound_convex collider_count >= 1: {compound}"
    );
    assert!(
        compound["containment_ratio"].as_f64().unwrap_or(0.0) >= 0.999,
        "expected compound_convex containment_ratio >= 0.999: {compound}"
    );

    // 6. Engine-Ready Bundled .glb Export & glTF 2.0 Verification.
    let out_dir = temp_dir("phase10-glb-bundle");
    let glb_path = out_dir.join("sci_fi_crate.glb");
    let exported = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": glb_path.to_str().unwrap(),
            "asset_name": "sci_fi_crate",
            "include_lods": true,
            "include_colliders": true
        }),
    );
    assert_eq!(
        exported["bundled"], true,
        "expected bundled == true: {exported}"
    );
    assert_eq!(
        exported["lod_count"].as_u64(),
        Some(3),
        "expected lod_count == 3 (LOD0 + LOD1 + LOD2): {exported}"
    );
    assert!(
        exported["collider_count"].as_u64().unwrap_or(0) >= 1,
        "expected collider_count >= 1: {exported}"
    );
    assert_eq!(
        exported["material_count"].as_u64(),
        Some(2),
        "expected material_count == 2: {exported}"
    );
    assert_eq!(
        exported["has_tangents"], true,
        "expected has_tangents == true: {exported}"
    );

    let glb_bytes = std::fs::read(&glb_path).expect("read exported bundled GLB");
    let check_res = mesh_model::export_checks::check_glb_bytes(&glb_bytes);
    assert!(
        check_res.is_ok(),
        "check_glb_bytes failed on bundled GLB: {check_res:?}"
    );

    // Parse glTF 2.0 JSON chunk directly from GLB container.
    assert!(glb_bytes.len() >= 20, "GLB too short");
    assert_eq!(&glb_bytes[0..4], b"glTF", "GLB magic header");
    let glb_version = u32::from_le_bytes(glb_bytes[4..8].try_into().unwrap());
    assert_eq!(glb_version, 2, "expected glTF 2.0");
    let json_chunk_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&glb_bytes[16..20], b"JSON", "expected JSON chunk first");
    let gltf: Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_chunk_len]).expect("valid glTF JSON chunk");

    // Verify deduplicated PBR materials across all 3 LODs.
    let materials = gltf["materials"].as_array().expect("glTF materials array");
    assert_eq!(
        materials.len(),
        2,
        "expected 2 deduplicated glTF materials: {materials:?}"
    );
    let steel = materials
        .iter()
        .find(|m| m["name"].as_str() == Some("painted_steel"))
        .unwrap_or_else(|| panic!("missing painted_steel material in glTF: {materials:?}"));
    let steel_metallic = steel["pbrMetallicRoughness"]["metallicFactor"]
        .as_f64()
        .unwrap_or_else(|| panic!("missing metallicFactor on painted_steel: {steel}"));
    assert!(
        (steel_metallic - 0.85).abs() < 1e-3,
        "expected painted_steel metallicFactor ~ 0.85, got {steel_metallic}"
    );

    let emissive = materials
        .iter()
        .find(|m| m["name"].as_str() == Some("emissive_core"))
        .unwrap_or_else(|| panic!("missing emissive_core material in glTF: {materials:?}"));
    let emissive_factor = emissive["emissiveFactor"]
        .as_array()
        .unwrap_or_else(|| panic!("missing emissiveFactor on emissive_core: {emissive}"));
    assert_eq!(emissive_factor.len(), 3);
    for (idx, expected) in [0.2_f64, 0.8, 1.0].into_iter().enumerate() {
        let actual = emissive_factor[idx].as_f64().unwrap();
        assert!(
            (actual - expected).abs() < 1e-3,
            "emissiveFactor[{idx}] expected {expected}, got {actual}"
        );
    }

    // Verify named scene nodes & visual LOD primitive attributes.
    let nodes = gltf["nodes"].as_array().expect("glTF nodes array");
    let meshes = gltf["meshes"].as_array().expect("glTF meshes array");
    let node_names: Vec<&str> = nodes.iter().filter_map(|n| n["name"].as_str()).collect();
    for expected_node in [
        "sci_fi_crate",
        "sci_fi_crate_LOD0",
        "sci_fi_crate_LOD1",
        "sci_fi_crate_LOD2",
        "UCX_sci_fi_crate_0",
    ] {
        assert!(
            node_names.contains(&expected_node),
            "missing expected glTF node '{expected_node}'; got {node_names:?}"
        );
    }

    for lod_node_name in [
        "sci_fi_crate_LOD0",
        "sci_fi_crate_LOD1",
        "sci_fi_crate_LOD2",
    ] {
        let node = nodes
            .iter()
            .find(|n| n["name"].as_str() == Some(lod_node_name))
            .unwrap();
        let mesh_idx = node["mesh"]
            .as_u64()
            .unwrap_or_else(|| panic!("node {lod_node_name} missing mesh index: {node}"))
            as usize;
        let primitives = meshes[mesh_idx]["primitives"]
            .as_array()
            .expect("mesh primitives array");
        assert!(
            !primitives.is_empty(),
            "expected >= 1 primitive for {lod_node_name}"
        );
        for (p_idx, prim) in primitives.iter().enumerate() {
            let attrs = prim["attributes"]
                .as_object()
                .expect("primitive attributes");
            for attr in ["POSITION", "NORMAL", "TEXCOORD_0", "TANGENT"] {
                assert!(
                    attrs.contains_key(attr),
                    "{lod_node_name} primitive[{p_idx}] missing attribute {attr}: {attrs:?}"
                );
            }
        }
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase11_live_studio_pbr_lods_colliders_roles_and_revision_scrubber() {
    use std::time::Duration;

    let mut client = McpClient::spawn_with_args(&["mcp", "--reference", "--live-port", "0"]);

    // 1. Initialize handshake and extract the live http://127.0.0.1:<port>/ URL.
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase11-live-studio", "version": "0.1.0" }
        }),
    );
    let live_url = init["result"]["serverInfo"]["live_url"]
        .as_str()
        .expect("serverInfo.live_url")
        .to_owned();
    assert!(
        live_url.starts_with("http://127.0.0.1:") && live_url.ends_with('/'),
        "unexpected live_url: {live_url}"
    );
    client.send_notification("notifications/initialized", json!({}));

    let addr = live_url
        .strip_prefix("http://")
        .and_then(|s| s.strip_suffix('/'))
        .expect("host:port in live_url")
        .to_owned();

    // 2. Fetch / HTML and verify live-mode flag + Studio DOM controls.
    let (status_line, headers, body) = http_get(&addr, "/");
    assert!(
        status_line.starts_with("HTTP/1.1 200 OK"),
        "GET / status: {status_line}"
    );
    assert!(
        headers.to_ascii_lowercase().contains("text/html"),
        "GET / headers: {headers}"
    );
    for needle in [
        "window.__MESH_LIVE_MODE__ = true",
        "clip-axis",
        "clip-slider",
        "lod-select",
        "colliders-toggle",
        "revision-scrubber",
        "live-lock",
    ] {
        assert!(
            body.contains(needle),
            "live studio HTML missing expected token '{needle}'"
        );
    }

    // 3. Author a multi-material, UV-unwrapped game asset with LODs & collision hull over MCP stdio.
    client.call_tool_json(
        "sketch_extrude",
        json!({
            "outer": {
                "kind": "rounded_rectangle",
                "size": [1.2, 0.8],
                "radius": 0.08,
                "segments": 4
            },
            "height": 0.7,
            "output_prefix": "crate"
        }),
    );

    client.call_tool_json(
        "bevel_edges",
        json!({
            "target": "$crate.edges.top_outer",
            "width": 0.04,
            "segments": 1
        }),
    );

    client.call_tool_json(
        "assign_material",
        json!({
            "name": "armor_steel",
            "target": "all",
            "base_color": [0.22, 0.26, 0.30, 1.0],
            "metallic": 0.85,
            "roughness": 0.35
        }),
    );

    let top_sel = client.call_tool_json(
        "select_geometry",
        json!({
            "name": "top_faces",
            "normal": [0.0, 0.0, 1.0],
            "min_dot": 0.9
        }),
    );
    assert!(
        top_sel["matched_count"].as_u64().unwrap_or(0) >= 1,
        "expected at least 1 top face match: {top_sel}"
    );

    client.call_tool_json(
        "assign_material",
        json!({
            "name": "beacon_trim",
            "target": "$top_faces",
            "base_color": [0.10, 0.75, 0.95, 1.0],
            "emissive": [0.15, 0.75, 1.0]
        }),
    );

    client.call_tool_json("unwrap_and_pack_uvs", json!({ "mode": "smart" }));

    client.call_tool_json("generate_lods", json!({ "ratios": [0.6, 0.35] }));

    client.call_tool_json(
        "build_collision_hull",
        json!({
            "mode": "convex_hull",
            "name_prefix": "crate"
        }),
    );

    // 4. Fetch /snapshot.json and verify bounds, PBR materials, face_roles/roles, LODs, and colliders.
    let (snap_status, snap_headers, snap_body) = http_get(&addr, "/snapshot.json");
    assert!(
        snap_status.starts_with("HTTP/1.1 200 OK"),
        "GET /snapshot.json status: {snap_status}"
    );
    assert!(
        snap_headers
            .to_ascii_lowercase()
            .contains("application/json"),
        "GET /snapshot.json headers: {snap_headers}"
    );
    let snapshot: Value = serde_json::from_str(&snap_body).expect("valid snapshot JSON");

    let bounds_size = snapshot["bounds"]["size"]
        .as_array()
        .unwrap_or_else(|| panic!("expected bounds.size array: {}", snapshot["bounds"]));
    assert_eq!(
        bounds_size.len(),
        3,
        "expected 3D bounds.size: {bounds_size:?}"
    );
    for (axis, expected) in [1.2_f64, 0.8, 0.7].into_iter().enumerate() {
        let actual = bounds_size[axis]
            .as_f64()
            .unwrap_or_else(|| panic!("non-numeric bounds.size[{axis}]: {bounds_size:?}"));
        assert!(
            (actual - expected).abs() <= 0.02,
            "bounds.size[{axis}] expected {expected} ± 0.02, got {actual} (bounds={})",
            snapshot["bounds"]
        );
    }

    let mat_props = snapshot["viewer"]["material_properties"]
        .as_object()
        .unwrap_or_else(|| {
            panic!(
                "expected viewer.material_properties object: {}",
                snapshot["viewer"]
            )
        });
    let mat0 = mat_props
        .get("0")
        .unwrap_or_else(|| panic!("missing material slot \"0\": {mat_props:?}"));
    assert_eq!(
        mat0["name"].as_str(),
        Some("armor_steel"),
        "expected slot \"0\" to be armor_steel: {mat0}"
    );
    let mat1 = mat_props
        .get("1")
        .unwrap_or_else(|| panic!("missing material slot \"1\": {mat_props:?}"));
    assert_eq!(
        mat1["name"].as_str(),
        Some("beacon_trim"),
        "expected slot \"1\" to be beacon_trim: {mat1}"
    );
    let emissive = mat1["emissive_factor"]
        .as_array()
        .unwrap_or_else(|| panic!("missing emissive_factor on beacon_trim: {mat1}"));
    assert_eq!(
        emissive.len(),
        3,
        "expected RGB emissive_factor on beacon_trim: {emissive:?}"
    );
    assert!(
        emissive.iter().any(|v| v.as_f64().unwrap_or(0.0) > 0.0),
        "expected non-zero emissive_factor on beacon_trim: {emissive:?}"
    );

    let face_roles = snapshot["face_roles"]
        .as_object()
        .unwrap_or_else(|| panic!("expected face_roles object in snapshot: {snapshot}"));
    assert!(
        !face_roles.is_empty(),
        "expected non-empty face_roles object in snapshot"
    );
    let roles = snapshot["roles"]
        .as_array()
        .unwrap_or_else(|| panic!("expected roles array in snapshot: {snapshot}"));
    assert!(
        roles
            .iter()
            .any(|r| r["name"].as_str() == Some("$top_faces")),
        "expected roles to include \"$top_faces\"; got {roles:?}"
    );

    let lods = snapshot["lods"]
        .as_array()
        .unwrap_or_else(|| panic!("expected lods array in snapshot: {snapshot}"));
    assert_eq!(
        lods.len(),
        2,
        "expected 2 LOD entries in snapshot: {lods:?}"
    );
    assert_eq!(
        lods[0]["level"].as_u64(),
        Some(1),
        "expected lods[0].level == 1: {}",
        lods[0]
    );
    assert_eq!(
        lods[1]["level"].as_u64(),
        Some(2),
        "expected lods[1].level == 2: {}",
        lods[1]
    );
    for (idx, lod) in lods.iter().enumerate() {
        assert!(
            !lod["positions"]
                .as_array()
                .unwrap_or_else(|| panic!("expected lods[{idx}].positions array: {lod}"))
                .is_empty(),
            "expected non-empty positions on lods[{idx}]: {lod}"
        );
        assert!(
            !lod["triangles"]
                .as_array()
                .unwrap_or_else(|| panic!("expected lods[{idx}].triangles array: {lod}"))
                .is_empty(),
            "expected non-empty triangles on lods[{idx}]: {lod}"
        );
    }
    let lod1_tris = lods[0]["actual_triangles"]
        .as_u64()
        .unwrap_or_else(|| panic!("missing actual_triangles on lods[0]: {}", lods[0]));
    let lod2_tris = lods[1]["actual_triangles"]
        .as_u64()
        .unwrap_or_else(|| panic!("missing actual_triangles on lods[1]: {}", lods[1]));
    assert!(
        lod2_tris > 0 && lod2_tris < lod1_tris,
        "expected strictly decreasing LOD actual_triangles (0 < lod2={lod2_tris} < lod1={lod1_tris})"
    );

    let colliders = snapshot["colliders"]
        .as_array()
        .unwrap_or_else(|| panic!("expected colliders array in snapshot: {snapshot}"));
    assert_eq!(
        colliders.len(),
        1,
        "expected 1 collider entry in snapshot: {colliders:?}"
    );
    assert_eq!(
        colliders[0]["name"].as_str(),
        Some("UCX_crate_0"),
        "expected collider name UCX_crate_0: {}",
        colliders[0]
    );
    assert!(
        !colliders[0]["positions"]
            .as_array()
            .unwrap_or_else(|| panic!("expected collider positions array: {}", colliders[0]))
            .is_empty(),
        "expected non-empty collider positions: {}",
        colliders[0]
    );
    assert!(
        !colliders[0]["edges"]
            .as_array()
            .unwrap_or_else(|| panic!("expected collider edges array: {}", colliders[0]))
            .is_empty(),
        "expected non-empty collider edges: {}",
        colliders[0]
    );

    // 5. Fetch /revisions.json and verify history metadata.
    let (rev_status, rev_headers, rev_body) = http_get(&addr, "/revisions.json");
    assert!(
        rev_status.starts_with("HTTP/1.1 200 OK"),
        "GET /revisions.json status: {rev_status}"
    );
    assert!(
        rev_headers
            .to_ascii_lowercase()
            .contains("application/json"),
        "GET /revisions.json headers: {rev_headers}"
    );
    let revisions_json: Value = serde_json::from_str(&rev_body).expect("valid revisions JSON");
    let current_seq = revisions_json["current_seq"]
        .as_u64()
        .unwrap_or_else(|| panic!("missing current_seq in /revisions.json: {revisions_json}"));
    let revisions = revisions_json["revisions"]
        .as_array()
        .unwrap_or_else(|| panic!("missing revisions array in /revisions.json: {revisions_json}"));
    assert!(
        revisions.len() >= 5,
        "expected revisions.len() >= 5, got {}: {revisions_json}",
        revisions.len()
    );
    assert!(
        current_seq >= 4,
        "expected current_seq >= 4, got {current_seq}: {revisions_json}"
    );

    // 6. Scrub back to the first non-empty revision (before LODs / colliders) and verify 404 on missing seq.
    let first_nonempty = revisions
        .iter()
        .find(|entry| {
            entry["vertices"].as_u64().unwrap_or(0) > 0 && entry["faces"].as_u64().unwrap_or(0) > 0
        })
        .unwrap_or_else(|| panic!("expected non-empty revision entry: {revisions_json}"));
    let first_nonempty_seq = first_nonempty["seq"]
        .as_u64()
        .unwrap_or_else(|| panic!("missing seq on revision entry: {first_nonempty}"));
    assert!(
        first_nonempty_seq < current_seq,
        "expected first non-empty seq ({first_nonempty_seq}) < current_seq ({current_seq})"
    );
    assert_eq!(
        first_nonempty["lod_count"].as_u64(),
        Some(0),
        "expected lod_count == 0 at first non-empty revision: {first_nonempty}"
    );

    let (hist_status, hist_headers, hist_body) =
        http_get(&addr, &format!("/snapshot/{first_nonempty_seq}.json"));
    assert!(
        hist_status.starts_with("HTTP/1.1 200 OK"),
        "GET /snapshot/{first_nonempty_seq}.json status: {hist_status}"
    );
    assert!(
        hist_headers
            .to_ascii_lowercase()
            .contains("application/json"),
        "GET /snapshot/{first_nonempty_seq}.json headers: {hist_headers}"
    );
    let hist_snapshot: Value =
        serde_json::from_str(&hist_body).expect("valid historical snapshot JSON");
    assert!(
        !hist_snapshot["positions"]
            .as_array()
            .unwrap_or_else(|| panic!("missing positions in historical snapshot: {hist_snapshot}"))
            .is_empty(),
        "expected non-empty positions in historical snapshot"
    );
    let hist_lods = hist_snapshot["lods"].as_array().map_or(0, Vec::len);
    assert_eq!(
        hist_lods, 0,
        "expected 0 LODs at earlier revision seq={first_nonempty_seq}: {}",
        hist_snapshot["lods"]
    );

    let (missing_status, _, _) = http_get(&addr, "/snapshot/999999.json");
    assert!(
        missing_status.starts_with("HTTP/1.1 404"),
        "expected 404 for /snapshot/999999.json, got: {missing_status}"
    );

    // 7. Close MCP stdin and verify clean exit + startup banner on stderr.
    let (exit_status, stderr_text) = client.close_and_wait(Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    assert!(
        stderr_text.contains(&format!("mold mcp live viewport listening on {live_url}")),
        "expected startup message on stderr, got: {stderr_text}"
    );
}

#[test]
fn mcp_phase12_auto_smooth_baked_pbr_maps_and_world_building() {
    let png_magic: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

    let spawn_initialized = |client_name: &str| -> McpClient {
        let mut client = McpClient::spawn();
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": client_name, "version": "0.1.0" }
            }),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        client.send_notification("notifications/initialized", json!({}));
        client
    };

    // -----------------------------------------------------------------------
    // 1. Auto-Smooth + Baked Procedural PBR Maps + Embedded GLB Bundle
    // -----------------------------------------------------------------------
    {
        let mut client = spawn_initialized("phase12-baked-pbr");
        let out_dir = temp_dir("phase12-baked-pbr");

        client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": {
                    "kind": "rounded_rectangle",
                    "size": [1.6, 1.2],
                    "radius": 0.2,
                    "segments": 6
                },
                "height": 1.0,
                "output_prefix": "prop"
            }),
        );

        client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "$prop.edges.top_outer",
                "width": 0.06,
                "segments": 1
            }),
        );

        let pocket = client.call_tool_json(
            "boolean_op",
            json!({
                "operation": "difference",
                "tool": {
                    "kind": "box",
                    "size": [0.8, 0.5, 0.2],
                    "center": [0.0, 0.0, 1.0]
                },
                "output_prefix": "top_pocket"
            }),
        );
        assert_eq!(pocket["operation"], "difference");

        let smooth = client.call_tool_json(
            "set_auto_smooth",
            json!({
                "angle_deg": 35.0
            }),
        );
        assert!(
            smooth["smooth_faces"].as_u64().unwrap_or(0) > 0,
            "expected smooth_faces > 0: {smooth}"
        );
        assert!(
            smooth["sharp_edges"].as_u64().unwrap_or(0) > 0,
            "expected sharp_edges > 0: {smooth}"
        );
        assert!(
            smooth["soft_edges"].as_u64().unwrap_or(0) > 0,
            "expected soft_edges > 0: {smooth}"
        );

        client.call_tool_json(
            "assign_material",
            json!({
                "name": "painted_metal",
                "target": "all",
                "base_color": [0.3, 0.35, 0.4, 1.0],
                "metallic": 0.8,
                "roughness": 0.35
            }),
        );

        let uv = client.call_tool_json(
            "unwrap_and_pack_uvs",
            json!({
                "mode": "smart",
                "angle_limit_deg": 45.0,
                "margin": 0.02
            }),
        );
        assert_eq!(
            uv["uv_report"]["overlap_count"].as_u64(),
            Some(0),
            "expected 0 UV overlaps: {uv}"
        );

        let bake_dir = out_dir.join("baked_maps");
        std::fs::create_dir_all(&bake_dir).unwrap();
        let baked = client.call_tool_json(
            "bake_pbr_maps",
            json!({
                "resolution": 128,
                "ao_samples": 8,
                "output_dir": bake_dir.to_str().unwrap()
            }),
        );
        let coverage = baked["coverage"].as_f64().unwrap_or(0.0);
        assert!(
            coverage > 0.2,
            "expected coverage > 0.2, got {coverage}: {baked}"
        );
        let mean_ao = baked["mean_ao"].as_f64().unwrap_or(0.0);
        assert!(
            mean_ao > 0.1,
            "expected mean_ao > 0.1, got {mean_ao}: {baked}"
        );
        assert!(
            mean_ao < 1.0,
            "expected mean_ao < 1.0, got {mean_ao}: {baked}"
        );
        let maps = &baked["maps"];
        assert!(
            maps["ao_bytes"].as_u64().unwrap_or(0) > 100,
            "expected maps.ao_bytes > 100: {baked}"
        );
        assert!(
            maps["curvature_bytes"].as_u64().unwrap_or(0) > 100,
            "expected maps.curvature_bytes > 100: {baked}"
        );
        assert!(
            maps["normal_bytes"].as_u64().unwrap_or(0) > 100,
            "expected maps.normal_bytes > 100: {baked}"
        );

        let mut baked_pngs: Vec<std::path::PathBuf> = std::fs::read_dir(&bake_dir)
            .expect("read bake_dir")
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
            })
            .collect();
        baked_pngs.sort();
        assert_eq!(
            baked_pngs.len(),
            3,
            "expected 3 baked PNG files on disk in {bake_dir:?}, got {baked_pngs:?}: {baked}"
        );
        for png_path in &baked_pngs {
            let bytes = std::fs::read(png_path)
                .unwrap_or_else(|e| panic!("read baked PNG {png_path:?}: {e}"));
            assert!(
                bytes.len() > 100 && bytes.starts_with(&png_magic),
                "baked PNG {png_path:?} missing PNG header or too small ({} bytes)",
                bytes.len()
            );
        }

        let lods_resp = client.call_tool_json(
            "generate_lods",
            json!({
                "ratios": [0.6, 0.35]
            }),
        );
        assert_eq!(
            lods_resp["lods"].as_array().map(Vec::len),
            Some(2),
            "expected 2 generated LODs: {lods_resp}"
        );

        let collider = client.call_tool_json(
            "build_collision_hull",
            json!({
                "mode": "convex_hull",
                "name_prefix": "baked_prop"
            }),
        );
        assert_eq!(
            collider["collider_count"].as_u64(),
            Some(1),
            "expected 1 convex_hull collider: {collider}"
        );

        let glb_path = out_dir.join("baked_prop.glb");
        let exported = client.call_tool_json(
            "export_mesh",
            json!({
                "action": "export_glb",
                "path": glb_path.to_str().unwrap(),
                "asset_name": "baked_prop",
                "include_lods": true,
                "include_colliders": true
            }),
        );
        assert_eq!(
            exported["bundled"], true,
            "expected bundled == true: {exported}"
        );

        let glb_bytes = std::fs::read(&glb_path).expect("read exported baked_prop.glb");
        let check_res = mesh_model::export_checks::check_glb_bytes(&glb_bytes);
        assert!(
            check_res.is_ok(),
            "check_glb_bytes failed on baked_prop.glb: {check_res:?}"
        );

        assert!(glb_bytes.len() >= 20, "GLB too short");
        assert_eq!(&glb_bytes[0..4], b"glTF", "GLB magic header");
        let glb_version = u32::from_le_bytes(glb_bytes[4..8].try_into().unwrap());
        assert_eq!(glb_version, 2, "expected glTF 2.0");
        let json_chunk_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb_bytes[16..20], b"JSON", "expected JSON chunk first");
        let gltf: Value = serde_json::from_slice(&glb_bytes[20..20 + json_chunk_len])
            .expect("valid glTF JSON chunk");

        let images = gltf["images"]
            .as_array()
            .unwrap_or_else(|| panic!("expected glTF images array: {gltf}"));
        assert!(
            images.len() >= 2,
            "expected images.len() >= 2, got {}: {images:?}",
            images.len()
        );
        let textures = gltf["textures"]
            .as_array()
            .unwrap_or_else(|| panic!("expected glTF textures array: {gltf}"));
        assert!(
            textures.len() >= 2,
            "expected textures.len() >= 2, got {}: {textures:?}",
            textures.len()
        );
        let materials = gltf["materials"]
            .as_array()
            .unwrap_or_else(|| panic!("expected glTF materials array: {gltf}"));
        assert!(!materials.is_empty(), "expected >= 1 glTF material");
        assert!(
            materials[0]["occlusionTexture"]["index"].is_number(),
            "expected materials[0].occlusionTexture.index to be a number: {}",
            materials[0]
        );
        assert!(
            materials[0]["normalTexture"]["index"].is_number(),
            "expected materials[0].normalTexture.index to be a number: {}",
            materials[0]
        );

        let nodes = gltf["nodes"].as_array().expect("glTF nodes array");
        let node_names: Vec<&str> = nodes.iter().filter_map(|n| n["name"].as_str()).collect();
        for expected_node in [
            "baked_prop_LOD0",
            "baked_prop_LOD1",
            "baked_prop_LOD2",
            "UCX_baked_prop_0",
        ] {
            assert!(
                node_names.contains(&expected_node),
                "missing expected glTF node '{expected_node}'; got {node_names:?}"
            );
        }

        let _ = std::fs::remove_dir_all(&out_dir);
    }

    // -----------------------------------------------------------------------
    // 2. World-Building MCP Verbs: build_architecture, build_foliage, build_terrain
    // -----------------------------------------------------------------------

    // 2a. build_architecture: wall (2-node wall with 1 door opening), stairs, and gable roof.
    {
        let mut client = spawn_initialized("phase12-arch-wall");
        let tools_resp = client.request("tools/list", json!({}));
        let arch_props = tools_resp["result"]["tools"]
            .as_array()
            .and_then(|arr| arr.iter().find(|t| t["name"] == "build_architecture"))
            .and_then(|t| t["inputSchema"]["properties"].as_object())
            .expect("build_architecture tool schema");
        let opening_props = arch_props
            .get("openings")
            .and_then(|o| o["items"]["properties"].as_object());
        let door_opening = if opening_props.is_some_and(|p| p.contains_key("fraction")) {
            json!({
                "segment": 0,
                "fraction": 0.5,
                "width": 1.0,
                "sill": 0.0,
                "height": 2.0
            })
        } else if opening_props
            .and_then(|p| p.get("position"))
            .and_then(|pos| pos["type"].as_str())
            == Some("object")
        {
            json!({
                "segment": 0,
                "position": { "kind": "fraction", "value": 0.5 },
                "width": 1.0,
                "sill": 0.0,
                "height": 2.0
            })
        } else {
            json!({
                "segment": 0,
                "position": 0.5,
                "width": 1.0,
                "sill": 0.0,
                "height": 2.0
            })
        };
        let mut wall_args = serde_json::Map::new();
        wall_args.insert("kind".into(), json!("wall"));
        wall_args.insert("nodes".into(), json!([[0.0, 0.0], [4.0, 0.0]]));
        if arch_props.contains_key("segments") {
            wall_args.insert("segments".into(), json!([[0, 1]]));
        }
        wall_args.insert("openings".into(), json!([door_opening]));
        wall_args.insert("output_prefix".into(), json!("wall"));
        client.call_tool_json("build_architecture", Value::Object(wall_args));

        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(
            status["mesh"]["vertices"].as_u64().unwrap_or(0) > 0
                && status["mesh"]["faces"].as_u64().unwrap_or(0) > 0,
            "expected non-empty geometry for build_architecture(wall): {status}"
        );
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(
            inter["intersections"].as_array().unwrap().len(),
            0,
            "expected 0 self-intersections for build_architecture(wall): {inter}"
        );
    }

    {
        let mut client = spawn_initialized("phase12-arch-stairs");
        client.call_tool_json(
            "build_architecture",
            json!({
                "kind": "stairs",
                "output_prefix": "stairs"
            }),
        );
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(
            status["mesh"]["vertices"].as_u64().unwrap_or(0) > 0
                && status["mesh"]["faces"].as_u64().unwrap_or(0) > 0,
            "expected non-empty geometry for build_architecture(stairs): {status}"
        );
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(
            inter["intersections"].as_array().unwrap().len(),
            0,
            "expected 0 self-intersections for build_architecture(stairs): {inter}"
        );
    }

    {
        let mut client = spawn_initialized("phase12-arch-roof");
        client.call_tool_json(
            "build_architecture",
            json!({
                "kind": "roof",
                "style": "gable",
                "output_prefix": "roof"
            }),
        );
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(
            status["mesh"]["vertices"].as_u64().unwrap_or(0) > 0
                && status["mesh"]["faces"].as_u64().unwrap_or(0) > 0,
            "expected non-empty geometry for build_architecture(roof): {status}"
        );
        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(
            inter["intersections"].as_array().unwrap().len(),
            0,
            "expected 0 self-intersections for build_architecture(roof): {inter}"
        );
    }

    // 2b. build_foliage: tree_fork, frond, rosette, and root_flare.
    for kind in ["tree_fork", "frond", "rosette", "root_flare"] {
        let mut client = spawn_initialized(&format!("phase12-foliage-{kind}"));
        client.call_tool_json(
            "build_foliage",
            json!({
                "kind": kind,
                "output_prefix": kind
            }),
        );
        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(
            status["mesh"]["vertices"].as_u64().unwrap_or(0) > 0
                && status["mesh"]["faces"].as_u64().unwrap_or(0) > 0,
            "expected non-empty geometry for build_foliage({kind}): {status}"
        );
    }

    // 2c. build_terrain: heightfield -> grade -> strip in one session.
    {
        let mut client = spawn_initialized("phase12-terrain");
        client.call_tool_json(
            "build_terrain",
            json!({
                "kind": "heightfield",
                "preset": "rolling_hills",
                "size": [12.0, 12.0],
                "divisions": [8, 8],
                "output_prefix": "terrain"
            }),
        );
        let status_hf = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(
            status_hf["mesh"]["vertices"].as_u64().unwrap_or(0) > 0
                && status_hf["mesh"]["faces"].as_u64().unwrap_or(0) > 0,
            "expected non-empty geometry for build_terrain(heightfield): {status_hf}"
        );

        client.call_tool_json(
            "build_terrain",
            json!({
                "kind": "grade",
                "elevation": 0.3,
                "footprint": [
                    [-1.5, -1.5],
                    [1.5, -1.5],
                    [1.5, 1.5],
                    [-1.5, 1.5]
                ],
                "output_prefix": "pad"
            }),
        );
        let status_grade = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(
            status_grade["mesh"]["vertices"].as_u64().unwrap_or(0) > 0
                && status_grade["mesh"]["faces"].as_u64().unwrap_or(0) > 0,
            "expected non-empty geometry for build_terrain(grade): {status_grade}"
        );

        client.call_tool_json(
            "build_terrain",
            json!({
                "kind": "strip",
                "path": [
                    [-4.0, 0.0],
                    [0.0, 0.0],
                    [4.0, 1.0]
                ],
                "width": 0.8,
                "thickness": 0.15,
                "output_prefix": "road"
            }),
        );
        let status_strip = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert!(
            status_strip["mesh"]["vertices"].as_u64().unwrap_or(0) > 0
                && status_strip["mesh"]["faces"].as_u64().unwrap_or(0) > 0,
            "expected non-empty geometry for build_terrain(strip): {status_strip}"
        );
    }
}

#[test]
fn mcp_phase13_agent_sculpting_arap_and_high_to_low_normal_bake() {
    let png_magic: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

    let spawn_initialized = |client_name: &str| -> McpClient {
        let mut client = McpClient::spawn();
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": client_name, "version": "0.1.0" }
            }),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        client.send_notification("notifications/initialized", json!({}));
        client
    };

    // -----------------------------------------------------------------------
    // Part 1: Sculpted High-Poly -> Undo -> Low-Poly High-to-Low Bake -> GLB
    // -----------------------------------------------------------------------
    {
        let mut client = spawn_initialized("phase13-sculpt-bake");
        let out_dir = temp_dir("phase13-sculpt-bake");

        client.call_tool_json(
            "build_primitive",
            json!({
                "kind": "box",
                "size": [1.0, 1.0, 1.0]
            }),
        );

        // Low-poly base mesh.
        client.call_tool_json("subdivide_or_smooth", json!({ "levels": 2 }));
        let low_status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        let low_rev = low_status["revision"].as_u64().expect("low-poly revision");
        let low_verts = low_status["mesh"]["vertices"]
            .as_u64()
            .expect("low-poly vertex count");
        let low_faces = low_status["mesh"]["faces"]
            .as_u64()
            .expect("low-poly face count");

        // High-poly sculpt mesh + rock facets + crease + smooth + auto-smooth (5 mutations).
        client.call_tool_json("subdivide_or_smooth", json!({ "levels": 1 }));

        client.call_tool_json(
            "sculpt_noise",
            json!({
                "kind": "rock_facet",
                "amplitude": 0.07,
                "frequency": 2.4,
                "octaves": 4,
                "seed": 42,
                "symmetry": "x"
            }),
        );

        client.call_tool_json(
            "sculpt_stroke",
            json!({
                "brush": "crease",
                "stroke": [[0.25, -0.2, 0.52], [0.25, 0.2, 0.52]],
                "radius": 0.32,
                "strength": 0.35,
                "symmetry": "x"
            }),
        );

        client.call_tool_json(
            "sculpt_stroke",
            json!({
                "brush": "smooth",
                "stroke": [[0.0, 0.0, 0.5]],
                "radius": 0.25,
                "strength": 0.3
            }),
        );

        client.call_tool_json("set_auto_smooth", json!({ "angle_deg": 45.0 }));

        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(
            inter["intersections"].as_array().unwrap().len(),
            0,
            "expected 0 self-intersections on sculpted high-poly mesh: {inter}"
        );

        let captured =
            client.call_tool_json("bake_pbr_maps", json!({ "action": "capture_high_poly" }));
        assert!(
            captured["captured_revision"]
                .as_u64()
                .is_some_and(|r| r > low_rev),
            "expected captured_revision > {low_rev}: {captured}"
        );
        assert!(
            captured["vertices"].as_u64().unwrap_or(0) > 200,
            "expected captured high-poly vertices > 200: {captured}"
        );

        // Undo 5 times to step back to the low-poly base mesh while retaining high-poly cache.
        // Note: Document::undo restores the history cursor mesh while monotonically advancing revision.
        for _ in 0..5 {
            client.call_tool_json("undo_redo", json!({ "action": "undo" }));
        }
        let status_after_undo = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert_eq!(
            status_after_undo["mesh"]["vertices"].as_u64(),
            Some(low_verts),
            "expected undo to restore low-poly vertex count ({low_verts}): {status_after_undo}"
        );
        assert_eq!(
            status_after_undo["mesh"]["faces"].as_u64(),
            Some(low_faces),
            "expected undo to restore low-poly face count ({low_faces}): {status_after_undo}"
        );
        assert_eq!(
            status_after_undo["can_redo"], true,
            "expected can_redo == true after undo: {status_after_undo}"
        );
        assert_eq!(
            status_after_undo["game_assets"]["has_high_poly"], true,
            "expected game_assets.has_high_poly == true after undo: {status_after_undo}"
        );

        // Prepare low-poly mesh: auto-smooth -> material -> UVs -> high-to-low PBR bake.
        client.call_tool_json("set_auto_smooth", json!({ "angle_deg": 45.0 }));

        client.call_tool_json(
            "assign_material",
            json!({
                "name": "boulder_rock",
                "target": "all",
                "base_color": [0.42, 0.40, 0.37, 1.0],
                "metallic": 0.05,
                "roughness": 0.85
            }),
        );

        let uv = client.call_tool_json(
            "unwrap_and_pack_uvs",
            json!({
                "mode": "smart",
                "angle_limit_deg": 45.0,
                "margin": 0.02
            }),
        );
        assert_eq!(
            uv["uv_report"]["overlap_count"].as_u64(),
            Some(0),
            "expected 0 UV overlaps on low-poly boulder: {uv}"
        );

        let bake_dir = out_dir.join("high_to_low_maps");
        std::fs::create_dir_all(&bake_dir).unwrap();
        let baked = client.call_tool_json(
            "bake_pbr_maps",
            json!({
                "use_high_poly": true,
                "resolution": 128,
                "ao_samples": 8,
                "output_dir": bake_dir.to_str().unwrap()
            }),
        );
        assert_eq!(
            baked["high_to_low"], true,
            "expected high_to_low == true: {baked}"
        );
        let coverage = baked["coverage"].as_f64().unwrap_or(0.0);
        assert!(
            coverage > 0.2,
            "expected coverage > 0.2, got {coverage}: {baked}"
        );
        let maps = &baked["maps"];
        assert!(
            maps["ao_bytes"].as_u64().unwrap_or(0) > 100,
            "expected maps.ao_bytes > 100: {baked}"
        );
        assert!(
            maps["normal_bytes"].as_u64().unwrap_or(0) > 100,
            "expected maps.normal_bytes > 100: {baked}"
        );

        let mut baked_pngs: Vec<std::path::PathBuf> = std::fs::read_dir(&bake_dir)
            .expect("read bake_dir")
            .filter_map(|entry| entry.ok().map(|e| e.path()))
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
            })
            .collect();
        baked_pngs.sort();
        assert!(
            baked_pngs.len() >= 2,
            "expected >= 2 baked PNG files on disk in {bake_dir:?}, got {baked_pngs:?}: {baked}"
        );
        for png_path in &baked_pngs {
            let bytes = std::fs::read(png_path)
                .unwrap_or_else(|e| panic!("read baked PNG {png_path:?}: {e}"));
            assert!(
                bytes.len() > 100 && bytes.starts_with(&png_magic),
                "baked PNG {png_path:?} missing PNG header or too small ({} bytes)",
                bytes.len()
            );
        }

        let collider = client.call_tool_json(
            "build_collision_hull",
            json!({
                "mode": "convex_hull",
                "name_prefix": "boulder"
            }),
        );
        assert_eq!(
            collider["collider_count"].as_u64(),
            Some(1),
            "expected 1 convex_hull collider: {collider}"
        );
        assert!(
            collider["containment_ratio"].as_f64().unwrap_or(0.0) >= 0.999,
            "expected containment_ratio >= 0.999: {collider}"
        );

        let glb_path = out_dir.join("boulder.glb");
        let exported = client.call_tool_json(
            "export_mesh",
            json!({
                "action": "export_glb",
                "path": glb_path.to_str().unwrap(),
                "asset_name": "boulder",
                "include_colliders": true
            }),
        );
        assert_eq!(
            exported["bundled"], true,
            "expected bundled == true: {exported}"
        );

        let glb_bytes = std::fs::read(&glb_path).expect("read exported boulder.glb");
        let check_res = mesh_model::export_checks::check_glb_bytes(&glb_bytes);
        assert!(
            check_res.is_ok(),
            "check_glb_bytes failed on boulder.glb: {check_res:?}"
        );

        assert!(glb_bytes.len() >= 20, "GLB too short");
        assert_eq!(&glb_bytes[0..4], b"glTF", "GLB magic header");
        let glb_version = u32::from_le_bytes(glb_bytes[4..8].try_into().unwrap());
        assert_eq!(glb_version, 2, "expected glTF 2.0");
        let json_chunk_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
        assert_eq!(&glb_bytes[16..20], b"JSON", "expected JSON chunk first");
        let gltf: Value = serde_json::from_slice(&glb_bytes[20..20 + json_chunk_len])
            .expect("valid glTF JSON chunk");

        let images = gltf["images"]
            .as_array()
            .unwrap_or_else(|| panic!("expected glTF images array: {gltf}"));
        assert_eq!(
            images.len(),
            2,
            "expected images.len() == 2 (AO + normal), got {}: {images:?}",
            images.len()
        );
        let materials = gltf["materials"]
            .as_array()
            .unwrap_or_else(|| panic!("expected glTF materials array: {gltf}"));
        assert!(!materials.is_empty(), "expected >= 1 glTF material");
        assert!(
            materials[0]["occlusionTexture"]["index"].is_number(),
            "expected materials[0].occlusionTexture.index to be a number: {}",
            materials[0]
        );
        assert!(
            materials[0]["normalTexture"]["index"].is_number(),
            "expected materials[0].normalTexture.index to be a number: {}",
            materials[0]
        );

        let nodes = gltf["nodes"].as_array().expect("glTF nodes array");
        let node_names: Vec<&str> = nodes.iter().filter_map(|n| n["name"].as_str()).collect();
        assert!(
            node_names.contains(&"UCX_boulder_0"),
            "missing expected glTF node 'UCX_boulder_0'; got {node_names:?}"
        );

        let _ = std::fs::remove_dir_all(&out_dir);
    }

    // -----------------------------------------------------------------------
    // Part 2: Elastic ARAP Reshaping (reshape_arap)
    // -----------------------------------------------------------------------
    {
        let mut client = spawn_initialized("phase13-reshape-arap");

        client.call_tool_json(
            "build_primitive",
            json!({
                "kind": "box",
                "size": [1.0, 1.0, 2.0]
            }),
        );
        client.call_tool_json("subdivide_or_smooth", json!({ "levels": 2 }));

        let arap = client.call_tool_json(
            "reshape_arap",
            json!({
                "pin_region": {
                    "kind": "half_space",
                    "origin": [0.0, 0.0, -0.65],
                    "normal": [0.0, 0.0, -1.0]
                },
                "handle_region": {
                    "kind": "half_space",
                    "origin": [0.0, 0.0, 0.65],
                    "normal": [0.0, 0.0, 1.0]
                },
                "offset": [0.25, 0.0, 0.0],
                "rotation_deg": [0.0, 12.0, 0.0]
            }),
        );
        assert!(
            arap["pin_vertices"].as_u64().unwrap_or(0) > 0,
            "expected pin_vertices > 0: {arap}"
        );
        assert!(
            arap["handle_vertices"].as_u64().unwrap_or(0) > 0,
            "expected handle_vertices > 0: {arap}"
        );

        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(
            inter["intersections"].as_array().unwrap().len(),
            0,
            "expected 0 self-intersections after reshape_arap: {inter}"
        );

        let full = client.call_tool_json("inspect_scene", json!({ "view": "full" }));
        let max_x = full["mesh"]["bounds"]["max"][0]
            .as_f64()
            .unwrap_or_else(|| panic!("expected mesh.bounds.max[0] in inspect_scene: {full}"));
        let max_y = full["mesh"]["bounds"]["max"][1]
            .as_f64()
            .unwrap_or_else(|| panic!("expected mesh.bounds.max[1] in inspect_scene: {full}"));
        assert!(
            max_x > max_y + 0.10,
            "expected max_x ({max_x}) > max_y + 0.10 ({}) after +X ARAP shift (bounds={})",
            max_y + 0.10,
            full["mesh"]["bounds"]
        );
    }
}

#[test]
fn mcp_phase14_stl_3mf_fast_subdiv4_and_assemble_parts() {
    let spawn_initialized = |client_name: &str| -> McpClient {
        let mut client = McpClient::spawn();
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": client_name, "version": "0.1.0" }
            }),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        client.send_notification("notifications/initialized", json!({}));
        client
    };

    let out_dir = temp_dir("phase14");

    // -----------------------------------------------------------------------
    // Part 1: Fast 4-pass Catmull-Clark + Binary/ASCII STL + 3MF export
    // -----------------------------------------------------------------------
    {
        let mut client = spawn_initialized("phase14-stl-3mf-subdiv4");

        client.call_tool_json(
            "build_primitive",
            json!({
                "kind": "box",
                "size": [2.0, 2.0, 2.0]
            }),
        );
        client.call_tool_json("subdivide_or_smooth", json!({ "levels": 4 }));

        let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
        assert_eq!(
            status["mesh"]["faces"].as_u64(),
            Some(1536),
            "expected 1,536 faces after 4-level box subdivision: {status}"
        );

        let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(
            inter["intersections"].as_array().unwrap().len(),
            0,
            "expected 0 self-intersections after subdivide_or_smooth(levels=4): {inter}"
        );

        // Binary STL export & verification.
        let bin_stl_path = out_dir.join("subdiv4_binary.stl");
        client.call_tool_json(
            "export_mesh",
            json!({
                "action": "export_stl",
                "path": bin_stl_path.to_str().unwrap()
            }),
        );
        let bin_stl_bytes = std::fs::read(&bin_stl_path).expect("read binary STL");
        let bin_stl_report = mesh_model::stl::verify_binary_stl(&bin_stl_bytes)
            .expect("verify_binary_stl must succeed");
        assert_eq!(
            bin_stl_report.triangle_count, 3072,
            "expected 3,072 triangles in binary STL"
        );

        // ASCII STL export & verification.
        let ascii_stl_path = out_dir.join("subdiv4_ascii.stl");
        client.call_tool_json(
            "export_mesh",
            json!({
                "action": "export_stl",
                "path": ascii_stl_path.to_str().unwrap(),
                "ascii": true
            }),
        );
        let ascii_stl = std::fs::read_to_string(&ascii_stl_path).expect("read ASCII STL");
        assert!(
            ascii_stl.starts_with("solid "),
            "expected ASCII STL to start with 'solid ', got prefix: {:?}",
            &ascii_stl[..ascii_stl.len().min(64)]
        );
        let last_line = ascii_stl
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("");
        assert!(
            last_line.starts_with("endsolid "),
            "expected ASCII STL to end with 'endsolid ...', got last line: {last_line:?}"
        );
        assert_eq!(
            ascii_stl.matches("facet normal ").count(),
            3072,
            "expected 3,072 facets in ASCII STL"
        );

        // 3MF export & verification.
        let threemf_path = out_dir.join("subdiv4.3mf");
        client.call_tool_json(
            "export_mesh",
            json!({
                "action": "export_3mf",
                "path": threemf_path.to_str().unwrap(),
                "unit": "millimeter"
            }),
        );
        let threemf_bytes = std::fs::read(&threemf_path).expect("read 3MF");
        let threemf_report =
            mesh_model::threemf::verify_3mf(&threemf_bytes).expect("verify_3mf must succeed");
        assert_eq!(threemf_report.triangle_count, 3072);
        assert_eq!(threemf_report.object_count, 1);
        assert_eq!(threemf_report.unit, "millimeter");
    }

    // -----------------------------------------------------------------------
    // Part 2: Flange checkpoint -> assemble_parts (clear + colliding audits)
    // -----------------------------------------------------------------------
    {
        let mut client = spawn_initialized("phase14-assemble-parts");

        client.call_tool_json(
            "sketch_extrude",
            json!({
                "outer": {
                    "kind": "rounded_rectangle",
                    "size": [40.0, 40.0],
                    "radius": 4.0,
                    "segments": 4
                },
                "height": 6.0,
                "output_prefix": "flange_base"
            }),
        );

        let base_gbin = out_dir.join("flange_base.gbin");
        let saved = client.call_tool_json(
            "export_mesh",
            json!({
                "action": "save_binary",
                "path": base_gbin.to_str().unwrap()
            }),
        );
        assert_eq!(saved["encoding"], "binary_v3");

        let parts = json!([
            {
                "name": "base",
                "source": "checkpoint",
                "checkpoint_path": base_gbin.to_str().unwrap()
            },
            {
                "name": "lid",
                "source": "primitive",
                "primitive": {
                    "kind": "box",
                    "size": [36.0, 36.0, 4.0]
                }
            },
            {
                "name": "boss",
                "source": "primitive",
                "primitive": {
                    "kind": "cylinder",
                    "radius": 6.0,
                    "height": 8.0,
                    "segments": 16
                }
            }
        ]);

        // Clear assembly with mate_above stacking + GLB & 3MF export.
        let asm_glb_path = out_dir.join("assembly_clear.glb");
        let asm_3mf_path = out_dir.join("assembly_clear.3mf");
        let clear = client.call_tool_json(
            "assemble_parts",
            json!({
                "parts": parts,
                "instances": [
                    {
                        "name": "base",
                        "part": "base",
                        "translation": [0.0, 0.0, 0.0]
                    },
                    {
                        "name": "lid",
                        "part": "lid",
                        "mate_above": { "target": "base", "gap": 0.5 }
                    },
                    {
                        "name": "boss",
                        "part": "boss",
                        "mate_above": { "target": "lid", "gap": 0.5 }
                    }
                ],
                "minimum_clearance": 0.1,
                "export_glb_path": asm_glb_path.to_str().unwrap(),
                "export_3mf_path": asm_3mf_path.to_str().unwrap(),
                "unit": "millimeter"
            }),
        );
        assert_eq!(
            clear["all_clear"], true,
            "expected clear stacked assembly: {clear}"
        );
        let clear_pairs = clear["clearances"]
            .as_array()
            .expect("clearances array in assemble_parts response");
        assert_eq!(
            clear_pairs.len(),
            3,
            "expected 3 pairwise clearance entries: {clear}"
        );
        for pair in clear_pairs {
            assert_eq!(
                pair["clearance_pass"], true,
                "expected every stacked pair to pass clearance: {pair}"
            );
        }

        let asm_glb_bytes = std::fs::read(&asm_glb_path).expect("read assembly GLB");
        let glb_check = mesh_model::export_checks::check_glb_bytes(&asm_glb_bytes)
            .expect("check_glb_bytes failed on assembly GLB");
        assert_eq!(
            glb_check["ok"],
            json!(true),
            "assembly GLB check reported issues: {glb_check}"
        );

        let asm_3mf_bytes = std::fs::read(&asm_3mf_path).expect("read assembly 3MF");
        let asm_3mf_report = mesh_model::threemf::verify_3mf(&asm_3mf_bytes)
            .expect("verify_3mf must succeed on assembly 3MF");
        assert_eq!(asm_3mf_report.object_count, 3);
        assert_eq!(asm_3mf_report.unit, "millimeter");
        assert!(asm_3mf_report.triangle_count > 0);

        // Colliding assembly: place lid at [0, 0, 2.0] intentionally penetrating base (Z=0..6).
        let colliding = client.call_tool_json(
            "assemble_parts",
            json!({
                "parts": parts,
                "instances": [
                    {
                        "name": "base",
                        "part": "base",
                        "translation": [0.0, 0.0, 0.0]
                    },
                    {
                        "name": "lid",
                        "part": "lid",
                        "translation": [0.0, 0.0, 2.0]
                    },
                    {
                        "name": "boss",
                        "part": "boss",
                        "mate_above": { "target": "lid", "gap": 0.5 }
                    }
                ],
                "minimum_clearance": 0.1
            }),
        );
        assert_eq!(
            colliding["all_clear"], false,
            "expected colliding assembly to report all_clear == false: {colliding}"
        );
        let colliding_pairs = colliding["clearances"]
            .as_array()
            .expect("clearances array in colliding assemble_parts response");
        let base_lid_pair = colliding_pairs
            .iter()
            .find(|p| {
                (p["first"] == "base" && p["second"] == "lid")
                    || (p["first"] == "lid" && p["second"] == "base")
            })
            .unwrap_or_else(|| panic!("missing base/lid pair in clearances: {colliding}"));
        assert_eq!(
            base_lid_pair["clearance_pass"], false,
            "expected penetrating base/lid pair to fail clearance: {base_lid_pair}"
        );
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase15_import_obj_stl_glb_and_repair_mesh() {
    let mut client = McpClient::spawn();
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase15-import-repair", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    client.send_notification("notifications/initialized", json!({}));

    let out_dir = temp_dir("phase15-import-repair");

    // 1. Build a beveled box with 2 named PBR materials (steel, accent) and export .obj, binary .stl, and .glb.
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [4.0, 4.0, 2.0],
            "output_prefix": "box_base"
        }),
    );
    client.call_tool_json(
        "bevel_edges",
        json!({
            "target": "all",
            "width": 0.2,
            "segments": 1,
            "output_prefix": "beveled"
        }),
    );
    client.call_tool_json(
        "assign_material",
        json!({
            "name": "steel",
            "target": "all",
            "base_color": [0.22, 0.28, 0.34, 1.0],
            "metallic": 0.85,
            "roughness": 0.35
        }),
    );
    let top_sel = client.call_tool_json(
        "select_geometry",
        json!({
            "name": "top_faces",
            "normal": [0.0, 0.0, 1.0],
            "min_dot": 0.9
        }),
    );
    assert!(
        top_sel["matched_count"].as_u64().unwrap_or(0) >= 1,
        "expected at least 1 top face match: {top_sel}"
    );
    let mat2 = client.call_tool_json(
        "assign_material",
        json!({
            "name": "accent",
            "target": "$top_faces",
            "base_color": [0.95, 0.35, 0.12, 1.0],
            "metallic": 0.1,
            "roughness": 0.25
        }),
    );
    assert_eq!(
        mat2["total_materials"].as_u64(),
        Some(2),
        "expected 2 assigned materials: {mat2}"
    );

    let obj_path = out_dir.join("beveled_box.obj");
    let stl_path = out_dir.join("beveled_box.stl");
    let glb_path = out_dir.join("beveled_box.glb");

    client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_obj",
            "path": obj_path.to_str().unwrap()
        }),
    );
    client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_stl",
            "path": stl_path.to_str().unwrap()
        }),
    );
    client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": glb_path.to_str().unwrap(),
            "asset_name": "beveled_box"
        }),
    );

    assert!(std::fs::metadata(&obj_path).unwrap().len() > 0);
    assert!(std::fs::metadata(&stl_path).unwrap().len() > 84);
    assert!(std::fs::metadata(&glb_path).unwrap().len() > 20);

    // 2a. Import the exported .obj to verify OBJ path ingestion.
    let obj_import = client.call_tool_json(
        "import_mesh",
        json!({
            "path": obj_path.to_str().unwrap(),
            "output_prefix": "imported_obj"
        }),
    );
    assert_eq!(obj_import["status"], "ok");
    assert_eq!(obj_import["format"], "obj");
    assert_eq!(
        obj_import["repair"]["is_closed_solid"], true,
        "expected closed solid from OBJ import: {obj_import}"
    );
    assert_eq!(
        obj_import["repair"]["self_intersections"].as_u64(),
        Some(0),
        "expected 0 self-intersections from OBJ import: {obj_import}"
    );

    // 2b. Import binary .stl -> assert format, watertight welding, 0 self-intersections,
    //     and prove immediate editability with subdivide_or_smooth(levels=1).
    let stl_import = client.call_tool_json(
        "import_mesh",
        json!({
            "path": stl_path.to_str().unwrap(),
            "output_prefix": "imported_stl"
        }),
    );
    assert_eq!(stl_import["status"], "ok");
    assert_eq!(
        stl_import["format"], "stl_binary",
        "expected stl_binary format: {stl_import}"
    );
    assert_eq!(
        stl_import["repair"]["is_closed_solid"], true,
        "expected closed solid from binary STL import: {stl_import}"
    );
    assert!(
        stl_import["repair"]["welded_vertices"]
            .as_u64()
            .unwrap_or(0)
            > 0,
        "expected welded_vertices > 0 for STL soup: {stl_import}"
    );
    assert_eq!(
        stl_import["repair"]["self_intersections"].as_u64(),
        Some(0),
        "expected 0 self-intersections from STL import: {stl_import}"
    );
    let stl_faces = stl_import["counts"]["faces"]
        .as_u64()
        .unwrap_or_else(|| panic!("missing counts.faces in STL import: {stl_import}"));
    assert!(stl_faces > 0);

    client.call_tool_json(
        "subdivide_or_smooth",
        json!({
            "levels": 1,
            "output_prefix": "stl_subdiv"
        }),
    );
    let after_subdiv = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
    assert!(
        after_subdiv["mesh"]["faces"].as_u64().unwrap_or(0) > stl_faces,
        "expected subdivide_or_smooth(levels=1) to increase faces past {stl_faces}: {after_subdiv}"
    );
    let subdiv_ix = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
    assert_eq!(
        subdiv_ix["intersections"].as_array().unwrap().len(),
        0,
        "expected 0 self-intersections after subdividing imported STL: {subdiv_ix}"
    );

    // 3. Import .glb -> assert format == "glb", closed solid, and >= 2 imported materials.
    let glb_import = client.call_tool_json(
        "import_mesh",
        json!({
            "path": glb_path.to_str().unwrap(),
            "output_prefix": "imported_glb"
        }),
    );
    assert_eq!(glb_import["status"], "ok");
    assert_eq!(
        glb_import["format"], "glb",
        "expected glb format: {glb_import}"
    );
    assert_eq!(
        glb_import["repair"]["is_closed_solid"], true,
        "expected closed solid from GLB import: {glb_import}"
    );
    let imported_mat_count = glb_import["imported_materials"]
        .as_u64()
        .or_else(|| {
            glb_import["imported_materials"]
                .as_array()
                .map(|arr| arr.len() as u64)
        })
        .unwrap_or(0);
    assert!(
        imported_mat_count >= 2,
        "expected imported_materials count >= 2 from GLB import: {glb_import}"
    );

    // 4. Import inline OBJ of an inside-out 2x2x2 box with ONE missing top face (5 quad faces)
    //    using auto_repair=false (consistent inward winding passes mesh validation while open).
    let broken_cube_obj = "\
v -1 -1 -1
v  1 -1 -1
v  1  1 -1
v -1  1 -1
v -1 -1  1
v  1 -1  1
v  1  1  1
v -1  1  1
f 1 2 3 4
f 1 5 6 2
f 2 6 7 3
f 3 7 8 4
f 4 8 5 1
";
    let broken_import = client.call_tool_json(
        "import_mesh",
        json!({
            "text": broken_cube_obj,
            "format": "obj",
            "auto_repair": false,
            "output_prefix": "broken_cube"
        }),
    );
    assert_eq!(broken_import["status"], "ok");
    assert_eq!(broken_import["format"], "obj");
    assert_eq!(
        broken_import["counts"]["faces"].as_u64(),
        Some(5),
        "expected 5 faces on open cube import: {broken_import}"
    );
    assert_eq!(
        broken_import["repair"]["is_closed_solid"], false,
        "expected is_closed_solid == false before repair: {broken_import}"
    );
    assert_eq!(
        broken_import["repair"]["boundary_edges"].as_u64(),
        Some(4),
        "expected 4 boundary edges around missing top face: {broken_import}"
    );

    // 5. Dry-run repair_mesh -> reports 1 filled hole & closed solid, without mutating the 5-face mesh.
    let dry_run = client.call_tool_json("repair_mesh", json!({ "dry_run": true }));
    assert_eq!(dry_run["status"], "ok");
    assert_eq!(dry_run["dry_run"], true);
    assert_eq!(
        dry_run["repair"]["filled_holes"].as_u64(),
        Some(1),
        "expected dry_run filled_holes == 1: {dry_run}"
    );
    assert_eq!(
        dry_run["repair"]["is_closed_solid"], true,
        "expected dry_run is_closed_solid == true: {dry_run}"
    );
    let status_after_dry = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
    assert_eq!(
        status_after_dry["mesh"]["faces"].as_u64(),
        Some(5),
        "expected dry_run repair_mesh to leave 5 faces in session: {status_after_dry}"
    );

    // 6. Commit repair_mesh(dry_run=false) -> closes hole, flips inverted face, Euler == 2, 6 faces.
    let repaired = client.call_tool_json(
        "repair_mesh",
        json!({
            "dry_run": false,
            "output_prefix": "repaired_cube"
        }),
    );
    assert_eq!(repaired["status"], "ok");
    assert_eq!(repaired["dry_run"], false);
    assert_eq!(
        repaired["repair"]["filled_holes"].as_u64(),
        Some(1),
        "expected filled_holes == 1: {repaired}"
    );
    assert_eq!(
        repaired["repair"]["is_closed_solid"], true,
        "expected is_closed_solid == true after repair: {repaired}"
    );
    assert_eq!(
        repaired["repair"]["euler_characteristic"].as_i64(),
        Some(2),
        "expected Euler characteristic == 2 after repair: {repaired}"
    );
    assert_eq!(
        repaired["repair"]["self_intersections"].as_u64(),
        Some(0),
        "expected 0 self-intersections after repair: {repaired}"
    );
    assert_eq!(
        repaired["counts"]["faces"].as_u64(),
        Some(6),
        "expected 6 faces after repairing open cube: {repaired}"
    );

    // 7. Undo repair_mesh -> proves full transaction undo back to 5 faces.
    let undone = client.call_tool_json("undo_redo", json!({ "action": "undo" }));
    assert_eq!(
        undone["mesh"]["faces"].as_u64(),
        Some(5),
        "expected undo_redo(undo) to restore 5 faces before repair_mesh: {undone}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase16_auto_rig_pose_clip_and_skinned_glb() {
    let mut client = McpClient::spawn();
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase16-rig-skin", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    client.send_notification("notifications/initialized", json!({}));

    let out_dir = temp_dir("phase16-rig-skin");

    // 1. Build a tall column (1.0 x 1.0 x 4.0), subdivide 2 levels, assign named PBR material "rubber".
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [1.0, 1.0, 4.0],
            "output_prefix": "column"
        }),
    );
    client.call_tool_json(
        "subdivide_or_smooth",
        json!({
            "levels": 2,
            "output_prefix": "column_subdiv"
        }),
    );
    client.call_tool_json(
        "assign_material",
        json!({
            "name": "rubber",
            "target": "all",
            "base_color": [0.18, 0.22, 0.28, 1.0],
            "metallic": 0.05,
            "roughness": 0.75
        }),
    );

    // 2. Auto-rig with spine_chain preset (4 bones).
    let rigged = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "auto_rig",
            "preset": "spine_chain",
            "chain_bones": 4
        }),
    );
    assert_eq!(rigged["status"], "ok");
    assert_eq!(rigged["action"], "auto_rig");
    assert_eq!(
        rigged["bone_count"].as_u64(),
        Some(4),
        "expected bone_count == 4: {rigged}"
    );
    assert!(
        rigged["vertex_count"].as_u64().unwrap_or(0) > 0,
        "expected vertex_count > 0: {rigged}"
    );
    assert_eq!(
        rigged["bones"].as_array().map(Vec::len),
        Some(4),
        "expected 4 bones in auto_rig response: {rigged}"
    );

    // 3. Smooth skin weights via Laplacian smoothing.
    let smoothed = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "smooth_weights",
            "iterations": 2,
            "factor": 0.4
        }),
    );
    assert_eq!(smoothed["status"], "ok");
    assert_eq!(smoothed["action"], "smooth_weights");
    assert_eq!(smoothed["bone_count"].as_u64(), Some(4));

    // 4. Test an explicit bone pose and assert valid deformation with 0 collapsed triangles & 0 intersections.
    let pose = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "test_pose",
            "bones": {
                "bone_2": { "rotation_deg": [0.0, 12.0, 0.0] }
            }
        }),
    );
    assert_eq!(pose["status"], "ok");
    assert_eq!(
        pose["geometry_valid"], true,
        "expected geometry_valid == true for test_pose: {pose}"
    );
    assert_eq!(
        pose["collapsed_triangles"].as_u64(),
        Some(0),
        "expected 0 collapsed triangles: {pose}"
    );
    assert_eq!(
        pose["intersections"].as_u64(),
        Some(0),
        "expected 0 intersections: {pose}"
    );

    // 5. Add a 3-key STEP animation clip named "sway".
    let clip = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_clip",
            "name": "sway",
            "keys": [
                { "time": 0.0, "bones": {} },
                {
                    "time": 0.5,
                    "bones": {
                        "bone_2": { "rotation_deg": [0.0, 10.0, 0.0] },
                        "bone_3": { "rotation_deg": [0.0, 8.0, 0.0] }
                    }
                },
                { "time": 1.0, "bones": {} }
            ]
        }),
    );
    assert_eq!(clip["status"], "ok");
    assert_eq!(clip["clip_name"], "sway");
    assert_eq!(
        clip["key_count"].as_u64(),
        Some(3),
        "expected key_count == 3: {clip}"
    );
    assert_eq!(
        clip["clip_count"].as_u64(),
        Some(1),
        "expected clip_count == 1: {clip}"
    );

    // 6. Evaluate the clip at t = 0.5 and verify pose validity.
    let clip_pose = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "test_pose",
            "clip_name": "sway",
            "time": 0.5
        }),
    );
    assert_eq!(clip_pose["status"], "ok");
    assert_eq!(
        clip_pose["geometry_valid"], true,
        "expected geometry_valid == true at sway t=0.5: {clip_pose}"
    );

    // 7. Export skinned GLB, run check_glb_bytes, and inspect glTF 2.0 JSON chunk.
    let glb_path = out_dir.join("sway_column.glb");
    let exported = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": glb_path.to_str().unwrap()
        }),
    );
    assert_eq!(exported["status"], "ok");
    assert_eq!(exported["format"], "glb");
    assert_eq!(
        exported["skinned"], true,
        "expected skinned == true: {exported}"
    );
    assert_eq!(
        exported["bone_count"].as_u64(),
        Some(4),
        "expected bone_count == 4: {exported}"
    );
    assert_eq!(
        exported["clip_count"].as_u64(),
        Some(1),
        "expected clip_count == 1: {exported}"
    );

    let glb_bytes = std::fs::read(&glb_path).expect("read exported skinned GLB");
    let summary = mesh_model::character_skin::verify_skinned_glb(&glb_bytes)
        .expect("verify_skinned_glb failed on skinned GLB");
    assert_eq!(summary.joint_count, 4);
    assert_eq!(summary.animation_count, 1);
    assert!(summary.vertex_count > 0);

    assert!(glb_bytes.len() >= 20, "skinned GLB too short");
    assert_eq!(&glb_bytes[0..4], b"glTF", "GLB magic header");
    let glb_version = u32::from_le_bytes(glb_bytes[4..8].try_into().unwrap());
    assert_eq!(glb_version, 2, "expected glTF 2.0");
    let json_chunk_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&glb_bytes[16..20], b"JSON", "expected JSON chunk first");
    let gltf: Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_chunk_len]).expect("valid glTF JSON chunk");

    let skins = gltf["skins"].as_array().expect("glTF skins array");
    assert!(
        !skins.is_empty(),
        "expected at least 1 skin in glTF: {gltf}"
    );
    assert_eq!(
        skins[0]["joints"].as_array().map(Vec::len),
        Some(4),
        "expected 4 joints in skins[0]: {}",
        skins[0]
    );
    let animations = gltf["animations"]
        .as_array()
        .expect("glTF animations array");
    assert!(
        !animations.is_empty(),
        "expected at least 1 animation in glTF: {gltf}"
    );
    assert_eq!(
        animations[0]["name"], "sway",
        "expected animations[0].name == 'sway': {}",
        animations[0]
    );
    let prim0_attrs = &gltf["meshes"][0]["primitives"][0]["attributes"];
    assert!(
        prim0_attrs
            .get("JOINTS_0")
            .and_then(Value::as_u64)
            .is_some(),
        "expected JOINTS_0 attribute on primitive 0: {prim0_attrs}"
    );
    assert!(
        prim0_attrs
            .get("WEIGHTS_0")
            .and_then(Value::as_u64)
            .is_some(),
        "expected WEIGHTS_0 attribute on primitive 0: {prim0_attrs}"
    );

    // 8. Inspect -> clear -> inspect lifecycle.
    let inspected_before = client.call_tool_json("rig_and_skin", json!({ "action": "inspect" }));
    assert_eq!(inspected_before["status"], "ok");
    assert_eq!(
        inspected_before["has_rig"], true,
        "expected has_rig == true before clear: {inspected_before}"
    );
    assert_eq!(inspected_before["bone_count"].as_u64(), Some(4));
    assert_eq!(inspected_before["clip_count"].as_u64(), Some(1));

    let cleared = client.call_tool_json("rig_and_skin", json!({ "action": "clear" }));
    assert_eq!(cleared["status"], "ok");
    assert_eq!(
        cleared["cleared"], true,
        "expected cleared == true: {cleared}"
    );

    let inspected_after = client.call_tool_json("rig_and_skin", json!({ "action": "inspect" }));
    assert_eq!(inspected_after["status"], "ok");
    assert_eq!(
        inspected_after["has_rig"], false,
        "expected has_rig == false after clear: {inspected_after}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase17_build_scene_terrain_scatter_and_instanced_glb() {
    let mut client = McpClient::spawn();
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase17-build-scene", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    client.send_notification("notifications/initialized", json!({}));

    let out_dir = temp_dir("phase17-build-scene");

    // 1. Build a sculpted boulder in the active session and save it as boulder.gbin.
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [0.9, 0.9, 0.7],
            "output_prefix": "boulder"
        }),
    );
    client.call_tool_json(
        "subdivide_or_smooth",
        json!({
            "levels": 1,
            "output_prefix": "boulder_subdiv"
        }),
    );
    client.call_tool_json(
        "sculpt_noise",
        json!({
            "kind": "fbm",
            "amplitude": 0.08,
            "frequency": 1.8,
            "seed": 7
        }),
    );

    let boulder_gbin = out_dir.join("boulder.gbin");
    let saved = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "save_binary",
            "path": boulder_gbin.to_str().unwrap()
        }),
    );
    assert_eq!(
        saved["encoding"], "binary_v3",
        "expected binary_v3 checkpoint encoding: {saved}"
    );

    // 2. Assemble an instanced biome scene with heightfield terrain, grounded cabin,
    //    auto-exclusion zone, 2 Poisson-disk scatter layers, and deduplicated instanced GLB export.
    let glb_path = out_dir.join("biome_scene.glb");
    let scene = client.call_tool_json(
        "build_scene",
        json!({
            "name": "biome_scene",
            "assets": [
                {
                    "name": "ground",
                    "source": "heightfield",
                    "heightfield": {
                        "size_x": 30.0,
                        "size_y": 30.0,
                        "cols": 16,
                        "rows": 16,
                        "amplitude": 1.5,
                        "frequency": 0.15,
                        "seed": 11
                    },
                    "material": {
                        "name": "olive_ground",
                        "base_color": [0.28, 0.36, 0.18, 1.0],
                        "metallic": 0.0,
                        "roughness": 0.9
                    }
                },
                {
                    "name": "boulder",
                    "source": "checkpoint",
                    "checkpoint_path": boulder_gbin.to_str().unwrap(),
                    "material": {
                        "name": "stone",
                        "base_color": [0.46, 0.45, 0.43, 1.0],
                        "metallic": 0.05,
                        "roughness": 0.85
                    }
                },
                {
                    "name": "cabin",
                    "source": "primitive",
                    "primitive": {
                        "kind": "box",
                        "size": [3.5, 3.0, 2.4]
                    },
                    "material": {
                        "name": "wood",
                        "base_color": [0.42, 0.27, 0.16, 1.0],
                        "metallic": 0.0,
                        "roughness": 0.75
                    }
                },
                {
                    "name": "pine",
                    "source": "primitive",
                    "primitive": {
                        "kind": "cone",
                        "radius": 0.9,
                        "height": 3.2,
                        "segments": 8
                    },
                    "material": {
                        "name": "pine_green",
                        "base_color": [0.12, 0.32, 0.16, 1.0],
                        "metallic": 0.0,
                        "roughness": 0.8
                    }
                }
            ],
            "terrain_asset": "ground",
            "placements": [
                {
                    "name": "cabin_0",
                    "asset": "cabin",
                    "layer": "buildings",
                    "drop_on_terrain_xy": [0.0, 0.0],
                    "rotation_deg": [0.0, 0.0, 25.0]
                }
            ],
            "auto_exclude_placed_radius": 3.5,
            "scatters": [
                {
                    "layer": "rocks",
                    "asset": "boulder",
                    "seed": 101,
                    "min_spacing": 3.0,
                    "max_instances": 16,
                    "max_slope_deg": 45.0,
                    "scale_range": [0.7, 1.4],
                    "sink_offset": 0.1
                },
                {
                    "layer": "trees",
                    "asset": "pine",
                    "seed": 202,
                    "min_spacing": 3.2,
                    "max_instances": 20,
                    "max_slope_deg": 40.0,
                    "scale_range": [0.8, 1.3],
                    "sink_offset": 0.05
                }
            ],
            "export_glb_path": glb_path.to_str().unwrap()
        }),
    );

    // 3. Assert scene summary counts and per-layer totals.
    assert_eq!(scene["status"], "ok", "build_scene failed: {scene}");
    assert_eq!(
        scene["prototype_count"].as_u64(),
        Some(4),
        "expected 4 prototypes: {scene}"
    );
    let instance_count = scene["instance_count"]
        .as_u64()
        .unwrap_or_else(|| panic!("missing instance_count in build_scene response: {scene}"));
    assert!(
        instance_count >= 12,
        "expected instance_count >= 12, got {instance_count}: {scene}"
    );
    assert_eq!(
        scene["layers"]["terrain"].as_u64(),
        Some(1),
        "expected layers.terrain == 1: {scene}"
    );
    assert_eq!(
        scene["layers"]["buildings"].as_u64(),
        Some(1),
        "expected layers.buildings == 1: {scene}"
    );
    assert!(
        scene["layers"]["rocks"].as_u64().unwrap_or(0) >= 4,
        "expected layers.rocks >= 4: {scene}"
    );
    assert!(
        scene["layers"]["trees"].as_u64().unwrap_or(0) >= 4,
        "expected layers.trees >= 4: {scene}"
    );

    // 4. Assert deduplicated instanced GLB export metadata.
    let export = &scene["export"];
    assert_eq!(
        export["format"], "glb",
        "expected export.format == 'glb': {scene}"
    );
    assert_eq!(
        export["instanced"], true,
        "expected export.instanced == true: {scene}"
    );
    assert_eq!(
        export["mesh_count"].as_u64(),
        Some(4),
        "expected export.mesh_count == 4: {scene}"
    );
    assert_eq!(
        export["instance_node_count"].as_u64(),
        Some(instance_count),
        "expected export.instance_node_count == {instance_count}: {scene}"
    );

    // 5. Read biome_scene.glb and verify both scene instancing and strict glTF 2.0 compliance.
    let glb_bytes = std::fs::read(&glb_path).expect("read exported biome_scene.glb");
    let summary = mesh_model::scene::verify_scene_glb(&glb_bytes)
        .expect("verify_scene_glb failed on biome_scene.glb");
    assert_eq!(
        summary.mesh_count, 4,
        "expected verify_scene_glb mesh_count == 4: {summary:?}"
    );
    assert_eq!(
        summary.instance_node_count,
        usize::try_from(instance_count).unwrap(),
        "expected verify_scene_glb instance_node_count == {instance_count}: {summary:?}"
    );

    let glb_check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
        .expect("check_glb_bytes failed on biome_scene.glb");
    assert_eq!(
        glb_check["ok"],
        json!(true),
        "check_glb_bytes reported issues on biome_scene.glb: {glb_check}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase18_synthesize_procedural_pbr_material_and_glb() {
    let png_magic: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    let mut client = McpClient::spawn();
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase18-procedural-pbr", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    client.send_notification("notifications/initialized", json!({}));

    let out_dir = temp_dir("phase18-procedural-pbr");
    let tex_dir = out_dir.join("textures");
    std::fs::create_dir_all(&tex_dir).unwrap();

    // 1. Build a beveled, auto-smoothed crate (without manual UV unwrap).
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [2.0, 1.6, 1.4],
            "output_prefix": "crate"
        }),
    );
    client.call_tool_json(
        "bevel_edges",
        json!({
            "target": "all",
            "width": 0.12,
            "segments": 1
        }),
    );
    client.call_tool_json(
        "set_auto_smooth",
        json!({
            "angle_deg": 35.0
        }),
    );

    // 2. Synthesize procedural painted_metal PBR textures (letting auto_unwrap=true unwrap UVs).
    let synth = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "painted_metal",
            "material_name": "hull_paint",
            "resolution": 128,
            "wear_amount": 0.6,
            "grime_amount": 0.4,
            "output_dir": tex_dir.to_str().unwrap()
        }),
    );

    // 3. Verify synthesis metrics and all 4 PNG files on disk.
    assert_eq!(synth["status"], "ok", "synthesize_material failed: {synth}");
    assert_eq!(
        synth["preset"], "painted_metal",
        "expected preset == 'painted_metal': {synth}"
    );
    assert_eq!(
        synth["material_name"], "hull_paint",
        "expected material_name == 'hull_paint': {synth}"
    );
    assert_eq!(
        synth["resolution"].as_u64(),
        Some(128),
        "expected resolution == 128: {synth}"
    );
    let coverage = synth["coverage"].as_f64().unwrap_or(0.0);
    assert!(
        coverage > 0.2,
        "expected coverage > 0.2, got {coverage}: {synth}"
    );
    assert_eq!(
        synth["embedded_in_session"], true,
        "expected embedded_in_session == true: {synth}"
    );
    let textures = &synth["textures"];
    for channel in ["albedo", "metallic_roughness", "normal", "ao"] {
        let entry = &textures[channel];
        let byte_len = entry["byte_length"].as_u64().unwrap_or(0);
        assert!(
            byte_len > 100,
            "expected textures.{channel}.byte_length > 100: {synth}"
        );
        let file_path = entry["path"]
            .as_str()
            .unwrap_or_else(|| panic!("missing textures.{channel}.path in response: {synth}"));
        let bytes = std::fs::read(file_path)
            .unwrap_or_else(|e| panic!("failed to read {channel} PNG at {file_path}: {e}"));
        assert!(
            bytes.len() > 8 && bytes.starts_with(&png_magic),
            "{channel} PNG at {file_path} missing PNG header or too small ({} bytes)",
            bytes.len()
        );
    }

    // 4. Export GLB with embedded procedural PBR textures.
    let glb_path = out_dir.join("painted_crate.glb");
    let exported = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": glb_path.to_str().unwrap(),
            "asset_name": "painted_crate"
        }),
    );
    assert_eq!(
        exported["format"], "glb",
        "expected format == 'glb': {exported}"
    );
    assert_eq!(
        exported["embedded_textures"].as_u64(),
        Some(4),
        "expected 4 embedded_textures in export_glb: {exported}"
    );

    // 5. Verify GLB compliance and glTF 2.0 JSON chunk PBR texture bindings.
    let glb_bytes = std::fs::read(&glb_path).expect("read exported painted_crate.glb");
    let glb_check = mesh_model::export_checks::check_glb_bytes(&glb_bytes)
        .expect("check_glb_bytes failed on painted_crate.glb");
    assert_eq!(
        glb_check["ok"],
        json!(true),
        "check_glb_bytes reported issues on painted_crate.glb: {glb_check}"
    );

    assert!(glb_bytes.len() >= 20, "GLB too short");
    assert_eq!(&glb_bytes[0..4], b"glTF", "GLB magic header");
    let glb_version = u32::from_le_bytes(glb_bytes[4..8].try_into().unwrap());
    assert_eq!(glb_version, 2, "expected glTF 2.0");
    let json_chunk_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    assert_eq!(&glb_bytes[16..20], b"JSON", "expected JSON chunk first");
    let gltf: Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_chunk_len]).expect("valid glTF JSON chunk");

    let images = gltf["images"]
        .as_array()
        .unwrap_or_else(|| panic!("expected glTF images array: {gltf}"));
    assert_eq!(
        images.len(),
        4,
        "expected 4 embedded glTF images, got {}: {images:?}",
        images.len()
    );
    let materials = gltf["materials"]
        .as_array()
        .unwrap_or_else(|| panic!("expected glTF materials array: {gltf}"));
    assert!(!materials.is_empty(), "expected >= 1 glTF material");
    let mat0 = &materials[0];
    assert!(
        mat0["pbrMetallicRoughness"]["baseColorTexture"]["index"]
            .as_u64()
            .is_some(),
        "expected materials[0].pbrMetallicRoughness.baseColorTexture.index to be an int: {mat0}"
    );
    assert!(
        mat0["pbrMetallicRoughness"]["metallicRoughnessTexture"]["index"]
            .as_u64()
            .is_some(),
        "expected materials[0].pbrMetallicRoughness.metallicRoughnessTexture.index to be an int: {mat0}"
    );
    assert!(
        mat0["normalTexture"]["index"].as_u64().is_some(),
        "expected materials[0].normalTexture.index to be an int: {mat0}"
    );
    assert!(
        mat0["occlusionTexture"]["index"].as_u64().is_some(),
        "expected materials[0].occlusionTexture.index to be an int: {mat0}"
    );

    // 6. Synthesize a non-metallic dielectric preset without embedding in session.
    let stone = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "weathered_stone",
            "resolution": 64,
            "embed_in_session": false
        }),
    );
    assert_eq!(
        stone["status"], "ok",
        "synthesize_material(weathered_stone) failed: {stone}"
    );
    assert_eq!(stone["preset"], "weathered_stone");
    assert_eq!(stone["resolution"].as_u64(), Some(64));
    assert_eq!(stone["embedded_in_session"], false);
    let mean_metallic = stone["mean_metallic"]
        .as_f64()
        .unwrap_or_else(|| panic!("missing mean_metallic in response: {stone}"));
    assert!(
        mean_metallic < 0.05,
        "expected weathered_stone mean_metallic < 0.05, got {mean_metallic}: {stone}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase19_3mf_import_and_live_studio_skeleton_pbr_snapshot() {
    use std::time::Duration;

    // -----------------------------------------------------------------------
    // Part A: .3mf export -> import_mesh (auto format detection) roundtrip
    // -----------------------------------------------------------------------
    {
        let out_dir = temp_dir("phase19-3mf-roundtrip");
        let threemf_path = out_dir.join("beveled_box.3mf");

        let mut client = McpClient::spawn();
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase19-3mf-roundtrip", "version": "0.1.0" }
            }),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
        client.send_notification("notifications/initialized", json!({}));

        client.call_tool_json(
            "build_primitive",
            json!({
                "kind": "box",
                "size": [3.0, 2.0, 1.5],
                "output_prefix": "stock"
            }),
        );
        client.call_tool_json(
            "bevel_edges",
            json!({
                "target": "all",
                "width": 0.15,
                "segments": 1
            }),
        );
        client.call_tool_json(
            "export_mesh",
            json!({
                "action": "export_3mf",
                "path": threemf_path.to_str().unwrap(),
                "unit": "millimeter"
            }),
        );
        assert!(
            std::fs::metadata(&threemf_path).unwrap().len() > 30,
            "exported 3MF file is unexpectedly small"
        );

        let imported = client.call_tool_json(
            "import_mesh",
            json!({
                "path": threemf_path.to_str().unwrap(),
                "output_prefix": "imported_3mf"
            }),
        );
        assert_eq!(
            imported["status"], "ok",
            "import_mesh(3mf) failed: {imported}"
        );
        assert_eq!(
            imported["format"], "3mf",
            "expected auto-detected format == '3mf': {imported}"
        );
        assert_eq!(
            imported["repair"]["is_closed_solid"], true,
            "expected closed solid from 3MF import: {imported}"
        );
        assert_eq!(
            imported["repair"]["euler_characteristic"].as_i64(),
            Some(2),
            "expected Euler characteristic == 2 from 3MF import: {imported}"
        );
        assert_eq!(
            imported["repair"]["self_intersections"].as_u64(),
            Some(0),
            "expected 0 self-intersections from 3MF import: {imported}"
        );

        let _ = std::fs::remove_dir_all(&out_dir);
    }

    // -----------------------------------------------------------------------
    // Part B: Live Viewport Studio 2.0 HTTP /snapshot.json (skeleton + PBR textures)
    // -----------------------------------------------------------------------
    {
        let mut client = McpClient::spawn_with_args(&["mcp", "--reference", "--live-port", "0"]);

        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "phase19-live-studio-v2", "version": "0.1.0" }
            }),
        );
        let live_url = init["result"]["serverInfo"]["live_url"]
            .as_str()
            .expect("serverInfo.live_url")
            .to_owned();
        assert!(
            live_url.starts_with("http://127.0.0.1:") && live_url.ends_with('/'),
            "unexpected live_url: {live_url}"
        );
        client.send_notification("notifications/initialized", json!({}));

        let addr = live_url
            .strip_prefix("http://")
            .and_then(|s| s.strip_suffix('/'))
            .expect("host:port in live_url")
            .to_owned();

        // 1. Fetch / HTML and verify Studio 2.0 skeleton & embedded_textures markers.
        let (status_line, headers, body) = http_get(&addr, "/");
        assert!(
            status_line.starts_with("HTTP/1.1 200 OK"),
            "GET / status: {status_line}"
        );
        assert!(
            headers.to_ascii_lowercase().contains("text/html"),
            "GET / headers: {headers}"
        );
        assert!(
            body.contains("Bones") || body.contains("skeleton"),
            "live studio 2.0 HTML missing skeleton overlay marker ('Bones' / 'skeleton')"
        );
        assert!(
            body.contains("embedded_textures"),
            "live studio 2.0 HTML missing expected token 'embedded_textures'"
        );

        // 2. Build a subdivided column, synthesize embedded PBR textures, and auto-rig + clip.
        client.call_tool_json(
            "build_primitive",
            json!({
                "kind": "box",
                "size": [1.0, 1.0, 3.2],
                "output_prefix": "column"
            }),
        );
        client.call_tool_json(
            "subdivide_or_smooth",
            json!({
                "levels": 2,
                "output_prefix": "column_subdiv"
            }),
        );
        let synth = client.call_tool_json(
            "synthesize_material",
            json!({
                "preset": "painted_metal",
                "resolution": 64,
                "auto_unwrap": true,
                "embed_in_session": true
            }),
        );
        assert_eq!(synth["status"], "ok", "synthesize_material failed: {synth}");

        let rigged = client.call_tool_json(
            "rig_and_skin",
            json!({
                "action": "auto_rig",
                "preset": "spine_chain",
                "chain_bones": 4
            }),
        );
        assert_eq!(rigged["status"], "ok", "auto_rig failed: {rigged}");

        let clip = client.call_tool_json(
            "rig_and_skin",
            json!({
                "action": "add_clip",
                "name": "sway",
                "keys": [
                    { "time": 0.0, "bones": {} },
                    {
                        "time": 0.5,
                        "bones": {
                            "bone_2": { "rotation_deg": [0.0, 10.0, 0.0] }
                        }
                    }
                ]
            }),
        );
        assert_eq!(clip["status"], "ok", "add_clip failed: {clip}");

        // 3. Fetch /snapshot.json and assert skeleton & embedded_textures payloads.
        let (snap_status, snap_headers, snap_body) = http_get(&addr, "/snapshot.json");
        assert!(
            snap_status.starts_with("HTTP/1.1 200 OK"),
            "GET /snapshot.json status: {snap_status}"
        );
        assert!(
            snap_headers
                .to_ascii_lowercase()
                .contains("application/json"),
            "GET /snapshot.json headers: {snap_headers}"
        );
        let snapshot: Value = serde_json::from_str(&snap_body).expect("valid snapshot JSON");

        assert_eq!(
            snapshot["skeleton"]["bone_count"].as_u64(),
            Some(4),
            "expected skeleton.bone_count == 4: {}",
            snapshot["skeleton"]
        );
        let bones = snapshot["skeleton"]["bones"]
            .as_array()
            .unwrap_or_else(|| panic!("expected skeleton.bones array: {}", snapshot["skeleton"]));
        assert_eq!(
            bones.len(),
            4,
            "expected 4 bones in snapshot.skeleton.bones: {bones:?}"
        );
        for (idx, bone) in bones.iter().enumerate() {
            assert!(
                bone["name"].as_str().is_some_and(|n| !n.is_empty()),
                "expected non-empty name on skeleton.bones[{idx}]: {bone}"
            );
            assert_eq!(
                bone["head"].as_array().map(Vec::len),
                Some(3),
                "expected 3D head coords on skeleton.bones[{idx}]: {bone}"
            );
            assert_eq!(
                bone["tail"].as_array().map(Vec::len),
                Some(3),
                "expected 3D tail coords on skeleton.bones[{idx}]: {bone}"
            );
        }
        assert_eq!(
            snapshot["skeleton"]["clips"],
            json!(["sway"]),
            "expected skeleton.clips == [\"sway\"]: {}",
            snapshot["skeleton"]
        );

        let embedded_textures = snapshot["embedded_textures"]
            .as_array()
            .unwrap_or_else(|| panic!("expected embedded_textures array in snapshot: {snapshot}"));
        assert_eq!(
            embedded_textures.len(),
            4,
            "expected 4 embedded_textures entries in snapshot: {embedded_textures:?}"
        );
        for (idx, entry) in embedded_textures.iter().enumerate() {
            let data_url = entry["data_url"]
                .as_str()
                .unwrap_or_else(|| panic!("missing data_url on embedded_textures[{idx}]: {entry}"));
            assert!(
                data_url.starts_with("data:image/png;base64,"),
                "expected data_url PNG base64 prefix on embedded_textures[{idx}], got: {}",
                &data_url[..data_url.len().min(48)]
            );
            assert!(
                entry["byte_length"].as_u64().unwrap_or(0) > 0,
                "expected positive byte_length on embedded_textures[{idx}]: {entry}"
            );
        }

        // 4. Verify undo_redo(action="reset") resets the session without restarting the server.
        let reset = client.call_tool_json("undo_redo", json!({ "action": "reset" }));
        assert_eq!(reset["reset"], json!(true), "expected reset=true: {reset}");
        assert_eq!(
            reset["mesh"]["faces"].as_u64(),
            Some(0),
            "expected 0 faces after session reset: {reset}"
        );
        let rig_after = client.call_tool_json("rig_and_skin", json!({ "action": "inspect" }));
        assert_eq!(
            rig_after["has_rig"],
            json!(false),
            "expected rig cleared after session reset: {rig_after}"
        );

        // 5. Close MCP stdin and verify clean exit.
        let (exit_status, stderr_text) = client.close_and_wait(Duration::from_secs(5));
        assert_eq!(
            exit_status.code(),
            Some(0),
            "expected clean exit code 0; stderr={stderr_text}"
        );
    }
}

#[test]
fn mcp_phase21_top_coat_pbr_and_studio_clip_tracks_and_channels() {
    use std::time::Duration;

    let mut client = McpClient::spawn_with_args(&["mcp", "--reference", "--live-port", "0"]);

    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase21-topcoat-studio", "version": "0.1.0" }
        }),
    );
    let live_url = init["result"]["serverInfo"]["live_url"]
        .as_str()
        .expect("serverInfo.live_url")
        .to_owned();
    assert!(
        live_url.starts_with("http://127.0.0.1:") && live_url.ends_with('/'),
        "unexpected live_url: {live_url}"
    );
    client.send_notification("notifications/initialized", json!({}));

    let addr = live_url
        .strip_prefix("http://")
        .and_then(|s| s.strip_suffix('/'))
        .expect("host:port in live_url")
        .to_owned();

    // 1. Verify Studio 2.0 HTML exposes clip_tracks animation & solo PBR channel selector.
    let (status_line, headers, body) = http_get(&addr, "/");
    assert!(
        status_line.starts_with("HTTP/1.1 200 OK"),
        "GET / status: {status_line}"
    );
    assert!(
        headers.to_ascii_lowercase().contains("text/html"),
        "GET / headers: {headers}"
    );
    assert!(
        body.contains("clip_tracks"),
        "live studio HTML missing expected token 'clip_tracks'"
    );
    assert!(
        body.contains("channel-select"),
        "live studio HTML missing expected token 'channel-select'"
    );

    // 2. Build a subdivided rock column and synthesize weathered_stone with snow top_coat.
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [1.2, 1.2, 3.0],
            "output_prefix": "rock_column"
        }),
    );
    client.call_tool_json(
        "subdivide_or_smooth",
        json!({
            "levels": 2,
            "output_prefix": "rock_column_subdiv"
        }),
    );
    let synth = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "weathered_stone",
            "top_coat": "snow",
            "top_coat_amount": 0.85,
            "top_coat_threshold": 0.35,
            "resolution": 64,
            "auto_unwrap": true,
            "embed_in_session": true
        }),
    );
    assert_eq!(synth["status"], "ok", "synthesize_material failed: {synth}");
    assert_eq!(
        synth["top_coat"], "snow",
        "expected top_coat == 'snow': {synth}"
    );
    assert_eq!(
        synth["embedded_in_session"], true,
        "expected embedded_in_session == true: {synth}"
    );

    // 3. Auto-rig with 4-bone spine_chain and add a 3-key sway clip.
    let rigged = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "auto_rig",
            "preset": "spine_chain",
            "chain_bones": 4
        }),
    );
    assert_eq!(rigged["status"], "ok", "auto_rig failed: {rigged}");

    let clip = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_clip",
            "name": "sway",
            "keys": [
                { "time": 0.0, "bones": {} },
                {
                    "time": 0.5,
                    "bones": {
                        "bone_2": { "rotation_deg": [0.0, 12.0, 0.0] },
                        "bone_3": { "rotation_deg": [0.0, 8.0, 0.0] }
                    }
                },
                { "time": 1.0, "bones": {} }
            ]
        }),
    );
    assert_eq!(clip["status"], "ok", "add_clip failed: {clip}");

    // 4. Fetch /snapshot.json and verify clip_tracks posed bone motion & embedded PBR textures.
    let (snap_status, snap_headers, snap_body) = http_get(&addr, "/snapshot.json");
    assert!(
        snap_status.starts_with("HTTP/1.1 200 OK"),
        "GET /snapshot.json status: {snap_status}"
    );
    assert!(
        snap_headers
            .to_ascii_lowercase()
            .contains("application/json"),
        "GET /snapshot.json headers: {snap_headers}"
    );
    let snapshot: Value = serde_json::from_str(&snap_body).expect("valid snapshot JSON");

    let clip_tracks = snapshot["skeleton"]["clip_tracks"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "expected skeleton.clip_tracks array in snapshot: {}",
                snapshot["skeleton"]
            )
        });
    assert_eq!(
        clip_tracks.len(),
        1,
        "expected 1 clip_track in snapshot: {clip_tracks:?}"
    );
    assert_eq!(
        clip_tracks[0]["name"], "sway",
        "expected clip_tracks[0].name == 'sway': {}",
        clip_tracks[0]
    );
    let keys = clip_tracks[0]["keys"]
        .as_array()
        .unwrap_or_else(|| panic!("expected keys array in clip_tracks[0]: {}", clip_tracks[0]));
    assert_eq!(
        keys.len(),
        3,
        "expected 3 keyframes in clip_tracks[0]: {keys:?}"
    );
    let heads_t1 = keys[1]["heads"]
        .as_array()
        .unwrap_or_else(|| panic!("expected heads array at key 1: {}", keys[1]));
    let tails_t1 = keys[1]["tails"]
        .as_array()
        .unwrap_or_else(|| panic!("expected tails array at key 1: {}", keys[1]));
    assert_eq!(
        heads_t1.len(),
        4,
        "expected 4 bone heads at t=0.5: {heads_t1:?}"
    );
    assert_eq!(
        tails_t1.len(),
        4,
        "expected 4 bone tails at t=0.5: {tails_t1:?}"
    );

    let head0 = keys[0]["heads"][3]
        .as_array()
        .unwrap_or_else(|| panic!("expected 3D head for bone 3 at t=0.0: {}", keys[0]));
    let head1 = heads_t1[3]
        .as_array()
        .unwrap_or_else(|| panic!("expected 3D head for bone 3 at t=0.5: {}", keys[1]));
    assert_eq!(
        head0.len(),
        3,
        "expected 3D head coords at t=0.0: {head0:?}"
    );
    assert_eq!(
        head1.len(),
        3,
        "expected 3D head coords at t=0.5: {head1:?}"
    );
    let dx = head1[0].as_f64().unwrap() - head0[0].as_f64().unwrap();
    let dy = head1[1].as_f64().unwrap() - head0[1].as_f64().unwrap();
    let dz = head1[2].as_f64().unwrap() - head0[2].as_f64().unwrap();
    let dist_sq = dx * dx + dy * dy + dz * dz;
    assert!(
        dist_sq > 1e-6,
        "expected bone 3 head to move between t=0.0 ({head0:?}) and t=0.5 ({head1:?}), dist_sq={dist_sq}"
    );

    let embedded_textures = snapshot["embedded_textures"]
        .as_array()
        .unwrap_or_else(|| panic!("expected embedded_textures array in snapshot: {snapshot}"));
    assert_eq!(
        embedded_textures.len(),
        4,
        "expected 4 embedded_textures entries in snapshot: {embedded_textures:?}"
    );

    // 5. Close MCP stdin and verify clean exit.
    let (exit_status, stderr_text) = client.close_and_wait(Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
}

#[test]
fn mcp_phase22_procedural_clips_morph_targets_and_live_gpu_skinning() {
    use std::time::Duration;

    let out_dir = temp_dir("phase22-morphs-gpu-skinning");
    let glb_path = out_dir.join("phase22_hero_skinned.glb");

    let mut client = McpClient::spawn_with_args(&["mcp", "--reference", "--live-port", "0"]);

    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase22-morphs-gpu-skinning", "version": "0.1.0" }
        }),
    );
    let live_url = init["result"]["serverInfo"]["live_url"]
        .as_str()
        .expect("serverInfo.live_url")
        .to_owned();
    assert!(
        live_url.starts_with("http://127.0.0.1:") && live_url.ends_with('/'),
        "unexpected live_url: {live_url}"
    );
    client.send_notification("notifications/initialized", json!({}));

    let addr = live_url
        .strip_prefix("http://")
        .and_then(|s| s.strip_suffix('/'))
        .expect("host:port in live_url")
        .to_owned();

    // 1. Build a subdivided hero torso and auto-rig with biped preset.
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [1.2, 0.8, 2.0],
            "output_prefix": "hero"
        }),
    );
    client.call_tool_json(
        "subdivide_or_smooth",
        json!({
            "levels": 2,
            "output_prefix": "hero_subdiv"
        }),
    );
    let rigged = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "auto_rig",
            "preset": "biped"
        }),
    );
    assert_eq!(rigged["status"], "ok", "auto_rig failed: {rigged}");
    assert_eq!(rigged["bone_count"].as_u64(), Some(13));

    // 2. Synthesize two procedural looping clips (idle_breathe + walk_cycle).
    let idle = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "idle_breathe",
            "duration": 2.0,
            "amplitude": 0.9
        }),
    );
    assert_eq!(idle["status"], "ok", "idle_breathe failed: {idle}");
    assert_eq!(idle["clip_name"], "idle_breathe");
    assert_eq!(idle["all_keys_valid"], true);

    let walk = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.8
        }),
    );
    assert_eq!(walk["status"], "ok", "walk_cycle failed: {walk}");
    assert_eq!(walk["clip_name"], "walk_cycle");
    assert_eq!(walk["all_keys_valid"], true);

    // 3. Author two procedural morph targets (inflate + damage_dent).
    let morph_inflate = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_morph_target",
            "morph_name": "inflate_puff",
            "morph_preset": "inflate",
            "strength": 0.3
        }),
    );
    assert_eq!(
        morph_inflate["status"], "ok",
        "add_morph_target inflate failed: {morph_inflate}"
    );
    assert_eq!(morph_inflate["geometry_valid"], true);
    assert_eq!(morph_inflate["morph_target_count"].as_u64(), Some(1));

    let morph_dent = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_morph_target",
            "morph_name": "dent_impact",
            "morph_preset": "damage_dent",
            "strength": 0.25
        }),
    );
    assert_eq!(
        morph_dent["status"], "ok",
        "add_morph_target damage_dent failed: {morph_dent}"
    );
    assert_eq!(morph_dent["geometry_valid"], true);
    assert_eq!(morph_dent["morph_target_count"].as_u64(), Some(2));

    // 4. Add a morph-animated clip (`breathe_morph`) and test combined morph pose evaluation.
    let breathe_morph = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_clip",
            "name": "breathe_morph",
            "keys": [
                { "time": 0.0, "morph_weights": { "inflate_puff": 0.0 } },
                { "time": 0.5, "morph_weights": { "inflate_puff": 1.0 } },
                { "time": 1.0, "morph_weights": { "inflate_puff": 0.0 } }
            ]
        }),
    );
    assert_eq!(
        breathe_morph["status"], "ok",
        "add_clip breathe_morph failed: {breathe_morph}"
    );
    assert_eq!(breathe_morph["clip_count"].as_u64(), Some(3));

    let pose = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "test_pose",
            "morph_weights": {
                "inflate_puff": 0.75,
                "dent_impact": 0.5
            }
        }),
    );
    assert_eq!(pose["status"], "ok", "test_pose failed: {pose}");
    assert_eq!(
        pose["geometry_valid"], true,
        "expected geometry_valid == true for combined morph pose: {pose}"
    );

    let inspected = client.call_tool_json("rig_and_skin", json!({ "action": "inspect" }));
    assert_eq!(inspected["status"], "ok", "inspect failed: {inspected}");
    assert_eq!(
        inspected["morph_target_count"].as_u64(),
        Some(2),
        "expected morph_target_count == 2: {inspected}"
    );
    assert_eq!(
        inspected["clip_count"].as_u64(),
        Some(3),
        "expected clip_count == 3: {inspected}"
    );

    // 5. Export skinned GLB and verify targets, weights, animations, and weights channel on node 1.
    let exported = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": glb_path.to_str().unwrap()
        }),
    );
    assert_eq!(
        exported["status"], "ok",
        "export_skinned_glb failed: {exported}"
    );
    assert_eq!(exported["morph_target_count"].as_u64(), Some(2));
    assert_eq!(exported["clip_count"].as_u64(), Some(3));

    let glb_bytes = std::fs::read(&glb_path).expect("read exported Phase 22 skinned GLB");
    assert!(glb_bytes.len() >= 20 && &glb_bytes[0..4] == b"glTF");
    let json_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    let gltf: Value =
        serde_json::from_slice(&glb_bytes[20..20 + json_len]).expect("parse GLB JSON chunk");

    let gltf_targets = gltf["meshes"][0]["primitives"][0]["targets"]
        .as_array()
        .expect("GLB primitive 0 missing targets");
    assert_eq!(gltf_targets.len(), 2, "expected 2 targets in GLB: {gltf}");

    let gltf_weights = gltf["meshes"][0]["weights"]
        .as_array()
        .expect("GLB meshes[0] missing weights");
    assert_eq!(gltf_weights.len(), 2, "expected 2 weights in GLB: {gltf}");

    let gltf_anims = gltf["animations"]
        .as_array()
        .expect("GLB missing animations");
    assert_eq!(gltf_anims.len(), 3, "expected 3 animations in GLB: {gltf}");

    let has_weights_channel = gltf_anims.iter().any(|anim| {
        anim["channels"].as_array().is_some_and(|channels| {
            channels.iter().any(|ch| {
                ch["target"]["node"].as_u64() == Some(1)
                    && ch["target"]["path"].as_str() == Some("weights")
            })
        })
    });
    assert!(
        has_weights_channel,
        "expected GLB animations to include a 'weights' channel targeting node 1: {gltf_anims:?}"
    );

    // 6. Fetch /snapshot.json and / HTML from the live Studio HTTP server.
    let (snap_status, snap_headers, snap_body) = http_get(&addr, "/snapshot.json");
    assert!(
        snap_status.starts_with("HTTP/1.1 200 OK"),
        "GET /snapshot.json status: {snap_status}"
    );
    assert!(
        snap_headers
            .to_ascii_lowercase()
            .contains("application/json"),
        "GET /snapshot.json headers: {snap_headers}"
    );
    let snapshot: Value = serde_json::from_str(&snap_body).expect("valid snapshot JSON");

    let positions_len = snapshot["positions"]
        .as_array()
        .expect("snapshot.positions array")
        .len();
    assert!(positions_len > 0, "expected non-empty snapshot.positions");

    let skin_joints = snapshot["skeleton"]["skin_joints"]
        .as_array()
        .expect("snapshot.skeleton.skin_joints array");
    let skin_weights = snapshot["skeleton"]["skin_weights"]
        .as_array()
        .expect("snapshot.skeleton.skin_weights array");
    assert_eq!(
        skin_joints.len(),
        positions_len,
        "skin_joints length must match positions length"
    );
    assert_eq!(
        skin_weights.len(),
        positions_len,
        "skin_weights length must match positions length"
    );

    let snap_morphs = snapshot["skeleton"]["morph_targets"]
        .as_array()
        .expect("snapshot.skeleton.morph_targets array");
    assert_eq!(
        snap_morphs.len(),
        2,
        "expected 2 morph_targets in live snapshot: {snap_morphs:?}"
    );

    let clip_tracks = snapshot["skeleton"]["clip_tracks"]
        .as_array()
        .expect("snapshot.skeleton.clip_tracks array");
    assert_eq!(
        clip_tracks.len(),
        3,
        "expected 3 clip_tracks in live snapshot: {clip_tracks:?}"
    );

    let mut found_breathe_morph = false;
    for track in clip_tracks {
        let track_name = track["name"].as_str().unwrap_or("<unnamed>");
        let skin_matrices = track["skin_matrices"]
            .as_array()
            .unwrap_or_else(|| panic!("track '{track_name}' missing skin_matrices: {track}"));
        assert!(
            !skin_matrices.is_empty(),
            "track '{track_name}' should have non-empty skin_matrices"
        );
        for (k_idx, frame_mats) in skin_matrices.iter().enumerate() {
            let bones_mats = frame_mats.as_array().unwrap_or_else(|| {
                panic!("track '{track_name}' skin_matrices[{k_idx}] must be an array")
            });
            assert_eq!(
                bones_mats.len(),
                13,
                "track '{track_name}' skin_matrices[{k_idx}] should have 13 bone matrices"
            );
            for (b_idx, mat) in bones_mats.iter().enumerate() {
                assert_eq!(
                    mat.as_array().map(Vec::len),
                    Some(16),
                    "track '{track_name}' key[{k_idx}] bone[{b_idx}] matrix must have length 16"
                );
            }
        }

        let morph_weights = track["morph_weights"]
            .as_array()
            .unwrap_or_else(|| panic!("track '{track_name}' missing morph_weights: {track}"));
        assert_eq!(
            morph_weights.len(),
            skin_matrices.len(),
            "track '{track_name}' morph_weights frame count should match skin_matrices"
        );
        for (k_idx, frame_mw) in morph_weights.iter().enumerate() {
            assert_eq!(
                frame_mw.as_array().map(Vec::len),
                Some(2),
                "track '{track_name}' morph_weights[{k_idx}] must have length 2"
            );
        }

        if track_name == "breathe_morph" {
            found_breathe_morph = true;
            let mid_w0 = morph_weights[1][0]
                .as_f64()
                .expect("breathe_morph middle keyframe morph_weights[0]");
            assert!(
                (mid_w0 - 1.0).abs() < 1e-6,
                "expected breathe_morph middle keyframe morph_weights[0] == 1.0, got {mid_w0}"
            );
        }
    }
    assert!(
        found_breathe_morph,
        "expected 'breathe_morph' track in snapshot clip_tracks"
    );

    let (html_status, html_headers, html_body) = http_get(&addr, "/");
    assert!(
        html_status.starts_with("HTTP/1.1 200 OK"),
        "GET / status: {html_status}"
    );
    assert!(
        html_headers.to_ascii_lowercase().contains("text/html"),
        "GET / headers: {html_headers}"
    );
    for token in [
        "uBoneMats",
        "uSkinEnabled",
        r#"id="skin-deform""#,
        r#"id="morph-panel""#,
    ] {
        assert!(
            html_body.contains(token),
            "live Studio HTML missing expected Phase 22 token {token:?}"
        );
    }

    // 7. Close MCP stdin and verify clean exit.
    let (exit_status, stderr_text) = client.close_and_wait(Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase24_glb_roundtrip_skin_textures_and_remesh_mesh() {
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("phase24");

    // 1. Textured GLB roundtrip: beveled box -> synthesize_material(scifi_panel, 64) ->
    //    export_glb -> reset -> import_mesh -> verify 4 embedded PNGs & clean re-export!
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [2.0, 1.6, 1.4], "output_prefix": "crate" }),
    );
    client.call_tool_json(
        "bevel_edges",
        json!({ "target": "all", "width": 0.12, "segments": 1 }),
    );
    let synth = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "scifi_panel",
            "material_name": "scifi_hull",
            "resolution": 64,
            "auto_unwrap": true,
            "embed_in_session": true
        }),
    );
    assert_eq!(synth["status"], "ok", "synthesize_material failed: {synth}");

    let textured_glb = out_dir.join("textured_crate.glb");
    let exported_tex = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": textured_glb.to_str().unwrap(),
            "asset_name": "textured_crate"
        }),
    );
    assert_eq!(
        exported_tex["embedded_textures"].as_u64(),
        Some(4),
        "expected 4 embedded textures on initial GLB export: {exported_tex}"
    );

    client.call_tool_json("undo_redo", json!({ "action": "reset" }));

    let imported_tex = client.call_tool_json(
        "import_mesh",
        json!({ "path": textured_glb.to_str().unwrap() }),
    );
    assert_eq!(
        imported_tex["status"], "ok",
        "import_mesh(textured) failed: {imported_tex}"
    );
    assert_eq!(
        imported_tex["embedded_textures_imported"].as_u64(),
        Some(4),
        "expected embedded_textures_imported == 4: {imported_tex}"
    );
    assert_eq!(imported_tex["skin_imported"], false);

    let reexported_tex_glb = out_dir.join("textured_crate_reexport.glb");
    let reexported_tex = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": reexported_tex_glb.to_str().unwrap(),
            "asset_name": "textured_crate_reexport"
        }),
    );
    assert_eq!(
        reexported_tex["embedded_textures"].as_u64(),
        Some(4),
        "expected 4 embedded textures on re-exported GLB: {reexported_tex}"
    );
    let reexported_bytes = std::fs::read(&reexported_tex_glb).expect("read reexported GLB");
    let tex_json_len = u32::from_le_bytes(reexported_bytes[12..16].try_into().unwrap()) as usize;
    let tex_gltf: Value =
        serde_json::from_slice(&reexported_bytes[20..20 + tex_json_len]).expect("parse GLB JSON");
    assert_eq!(
        tex_gltf["images"].as_array().map(Vec::len),
        Some(4),
        "expected 4 images in re-exported GLB: {tex_gltf}"
    );

    // 2. Skinned + animated + morphed GLB roundtrip:
    //    subdivided box -> auto_rig + add_procedural_clip(idle_breathe) + add_morph_target(inflate) ->
    //    export_skinned_glb -> reset -> import_mesh -> rig_and_skin(inspect) + re-export!
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [1.0, 1.0, 3.0], "output_prefix": "char" }),
    );
    client.call_tool_json("subdivide_or_smooth", json!({ "levels": 2 }));
    let rig = client.call_tool_json(
        "rig_and_skin",
        json!({ "action": "auto_rig", "preset": "spine_chain", "chain_bones": 4 }),
    );
    assert_eq!(rig["status"], "ok", "auto_rig failed: {rig}");
    let clip = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "idle_breathe",
            "duration": 2.0,
            "amplitude": 0.8
        }),
    );
    assert_eq!(clip["status"], "ok", "add_procedural_clip failed: {clip}");
    let morph = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_morph_target",
            "morph_name": "inflate_puff",
            "morph_preset": "inflate",
            "strength": 0.25
        }),
    );
    assert_eq!(morph["status"], "ok", "add_morph_target failed: {morph}");

    let skinned_glb = out_dir.join("skinned_char.glb");
    let exp_skin = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": skinned_glb.to_str().unwrap()
        }),
    );
    assert_eq!(
        exp_skin["status"], "ok",
        "export_skinned_glb failed: {exp_skin}"
    );

    client.call_tool_json("undo_redo", json!({ "action": "reset" }));

    let imp_skin = client.call_tool_json(
        "import_mesh",
        json!({ "path": skinned_glb.to_str().unwrap() }),
    );
    assert_eq!(
        imp_skin["status"], "ok",
        "import_mesh(skinned) failed: {imp_skin}"
    );
    assert_eq!(imp_skin["skin_imported"], true, "{imp_skin}");
    assert!(
        imp_skin["skin_bones"].as_u64().unwrap_or(0) >= 4,
        "expected skin_bones >= 4: {imp_skin}"
    );
    assert_eq!(
        imp_skin["skin_morph_targets"].as_u64(),
        Some(1),
        "{imp_skin}"
    );
    assert_eq!(imp_skin["skin_clips"].as_u64(), Some(1), "{imp_skin}");

    let inspected = client.call_tool_json("rig_and_skin", json!({ "action": "inspect" }));
    assert_eq!(inspected["has_rig"], true, "{inspected}");
    assert_eq!(inspected["valid_for_current_revision"], true, "{inspected}");
    assert_eq!(inspected["bone_count"].as_u64(), Some(4), "{inspected}");
    assert_eq!(
        inspected["morph_target_count"].as_u64(),
        Some(1),
        "{inspected}"
    );
    assert_eq!(inspected["clip_count"].as_u64(), Some(1), "{inspected}");

    let skinned_reexport = out_dir.join("skinned_char_reexport.glb");
    let reexp_skin = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": skinned_reexport.to_str().unwrap()
        }),
    );
    assert_eq!(
        reexp_skin["status"], "ok",
        "re-export skinned GLB failed: {reexp_skin}"
    );
    assert_eq!(reexp_skin["bone_count"].as_u64(), Some(4));
    assert_eq!(reexp_skin["morph_target_count"].as_u64(), Some(1));
    assert_eq!(reexp_skin["clip_count"].as_u64(), Some(1));

    // 3. Isotropic remesh_mesh on stretched box [4.0, 1.0, 0.5] + intersections check + undo!
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [4.0, 1.0, 0.5], "output_prefix": "bar" }),
    );
    let remeshed = client.call_tool_json(
        "remesh_mesh",
        json!({
            "target_edge_length": 0.4,
            "iterations": 4
        }),
    );
    assert_eq!(remeshed["status"], "ok", "remesh_mesh failed: {remeshed}");
    let out_tris = remeshed["stats"]["output_triangles"].as_u64().unwrap_or(0);
    assert!(
        out_tris > 80,
        "expected output_triangles > 80, got {out_tris}: {remeshed}"
    );
    let min_angle = remeshed["stats"]["min_angle_deg"].as_f64().unwrap_or(0.0);
    assert!(
        min_angle > 18.0,
        "expected min_angle_deg > 18.0, got {min_angle}: {remeshed}"
    );

    let inter = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
    assert_eq!(
        inter["intersections"].as_array().unwrap().len(),
        0,
        "expected 0 self-intersections after remesh_mesh: {inter}"
    );

    let undone = client.call_tool_json("undo_redo", json!({ "action": "undo" }));
    assert_eq!(
        undone["mesh"]["faces"].as_u64(),
        Some(6),
        "expected undo_redo(undo) to restore 6-face box: {undone}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase25_rotated_cylinder_boolean_decals_asset_name_and_assembly_atlas() {
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("phase25");

    // 1. Rotated-cylinder Boolean union and difference on a [2.0, 2.0, 1.5] box with 0 intersections.
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [2.0, 2.0, 1.5], "output_prefix": "housing" }),
    );
    let unioned = client.call_tool_json(
        "boolean_op",
        json!({
            "operation": "union",
            "tool": {
                "kind": "cylinder",
                "radius": 0.25,
                "height": 1.6,
                "segments": 16,
                "center": [0.9, 0.0, 0.3],
                "rotation_deg": [0.0, 22.0, 0.0]
            },
            "output_prefix": "angled_boss"
        }),
    );
    assert_eq!(unioned["operation"], "union", "union failed: {unioned}");

    let ix_union = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
    assert_eq!(
        ix_union["intersections"].as_array().unwrap().len(),
        0,
        "expected 0 self-intersections after rotated-cylinder union: {ix_union}"
    );

    let diffed = client.call_tool_json(
        "boolean_op",
        json!({
            "operation": "difference",
            "tool": {
                "kind": "cylinder",
                "radius": 0.22,
                "height": 1.6,
                "segments": 16,
                "center": [-0.85, 0.0, 0.15],
                "rotation_deg": [0.0, -20.0, 0.0]
            },
            "output_prefix": "angled_bore"
        }),
    );
    assert_eq!(
        diffed["operation"], "difference",
        "difference failed: {diffed}"
    );

    let ix_diff = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
    assert_eq!(
        ix_diff["intersections"].as_array().unwrap().len(),
        0,
        "expected 0 self-intersections after rotated-cylinder difference: {ix_diff}"
    );

    // 2. Synthesize scifi_panel material with 3 projected 3D PBR decals at 128px.
    let synth = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "scifi_panel",
            "material_name": "housing_panel",
            "resolution": 128,
            "auto_unwrap": true,
            "embed_in_session": true,
            "decals": [
                {
                    "kind": "bolt_ring",
                    "position": [0.0, 1.0, 0.0],
                    "normal": [0.0, 1.0, 0.0],
                    "radius": 0.38,
                    "depth": 0.65,
                    "opacity": 1.0
                },
                {
                    "kind": "warning_stripe",
                    "position": [0.0, -1.0, 0.0],
                    "normal": [0.0, -1.0, 0.0],
                    "radius": 0.42,
                    "depth": 0.55,
                    "opacity": 1.0
                },
                {
                    "kind": "vent_grille",
                    "position": [0.0, 0.0, 0.75],
                    "normal": [0.0, 0.0, 1.0],
                    "radius": 0.40,
                    "depth": 0.65,
                    "opacity": 1.0
                }
            ]
        }),
    );
    assert_eq!(synth["status"], "ok", "synthesize_material failed: {synth}");
    assert_eq!(
        synth["decal_count"].as_u64(),
        Some(3),
        "expected decal_count == 3: {synth}"
    );

    // 3. Export single-mesh GLB with custom asset_name and verify nodes[0]["name"].
    let housing_glb = out_dir.join("angled_housing.glb");
    let exported = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": housing_glb.to_str().unwrap(),
            "asset_name": "angled_housing"
        }),
    );
    assert_eq!(
        exported["asset_name"], "angled_housing",
        "expected asset_name == 'angled_housing': {exported}"
    );
    assert_eq!(
        exported["embedded_textures"].as_u64(),
        Some(4),
        "expected 4 embedded PBR textures on housing GLB: {exported}"
    );

    let housing_bytes = std::fs::read(&housing_glb).expect("read exported housing GLB");
    assert!(housing_bytes.len() >= 20 && &housing_bytes[0..4] == b"glTF");
    let housing_json_len = u32::from_le_bytes(housing_bytes[12..16].try_into().unwrap()) as usize;
    let housing_gltf: Value = serde_json::from_slice(&housing_bytes[20..20 + housing_json_len])
        .expect("parse housing GLB JSON chunk");
    assert_eq!(
        housing_gltf["nodes"][0]["name"], "angled_housing",
        "expected nodes[0].name == 'angled_housing' (not 'asset'): {housing_gltf}"
    );
    assert_eq!(
        housing_gltf["images"].as_array().map(Vec::len),
        Some(4),
        "expected 4 embedded PNG images in housing GLB: {housing_gltf}"
    );

    // 4. Bake a 3-part assembly into a single-draw-call texture-atlased GLB via assemble_parts.
    let atlas_glb = out_dir.join("housing_assembly_atlas.glb");
    let assembled = client.call_tool_json(
        "assemble_parts",
        json!({
            "parts": [
                {
                    "name": "base",
                    "source": "primitive",
                    "primitive": { "kind": "box", "size": [2.0, 2.0, 0.8] },
                    "material_preset": "concrete"
                },
                {
                    "name": "collar",
                    "source": "primitive",
                    "primitive": { "kind": "cylinder", "radius": 0.65, "height": 0.35, "segments": 16 },
                    "material_preset": "brushed_metal"
                },
                {
                    "name": "cap",
                    "source": "primitive",
                    "primitive": { "kind": "box", "size": [1.2, 1.2, 0.25] },
                    "material_preset": "painted_metal"
                }
            ],
            "instances": [
                {
                    "name": "base_0",
                    "part": "base",
                    "translation": [0.0, 0.0, 0.0]
                },
                {
                    "name": "collar_0",
                    "part": "collar",
                    "mate_above": { "target": "base_0", "gap": 0.05 }
                },
                {
                    "name": "cap_0",
                    "part": "cap",
                    "mate_above": { "target": "collar_0", "gap": 0.05 }
                }
            ],
            "minimum_clearance": 0.01,
            "export_atlas_glb_path": atlas_glb.to_str().unwrap(),
            "atlas_resolution": 128,
            "atlas_material_name": "housing_atlas"
        }),
    );
    assert_eq!(assembled["all_clear"], true, "{assembled}");
    assert_eq!(
        assembled["atlas"]["draw_calls"].as_u64(),
        Some(1),
        "{assembled}"
    );
    assert_eq!(
        assembled["atlas"]["material_count"].as_u64(),
        Some(1),
        "{assembled}"
    );
    assert_eq!(
        assembled["atlas"]["embedded_textures"].as_u64(),
        Some(4),
        "{assembled}"
    );
    assert_eq!(
        assembled["atlas"]["uv_overlaps"].as_u64(),
        Some(0),
        "{assembled}"
    );

    let atlas_bytes = std::fs::read(&atlas_glb).expect("read exported atlas GLB");
    assert!(atlas_bytes.len() >= 20 && &atlas_bytes[0..4] == b"glTF");
    let atlas_json_len = u32::from_le_bytes(atlas_bytes[12..16].try_into().unwrap()) as usize;
    let atlas_gltf: Value = serde_json::from_slice(&atlas_bytes[20..20 + atlas_json_len])
        .expect("parse atlas GLB JSON chunk");
    let atlas_meshes = atlas_gltf["meshes"]
        .as_array()
        .expect("atlas GLB missing meshes");
    assert_eq!(
        atlas_meshes.len(),
        1,
        "expected 1 mesh in atlas GLB: {atlas_gltf}"
    );
    assert_eq!(
        atlas_meshes[0]["primitives"].as_array().map(Vec::len),
        Some(1),
        "expected 1 primitive in atlas GLB: {atlas_gltf}"
    );
    assert_eq!(
        atlas_gltf["materials"].as_array().map(Vec::len),
        Some(1),
        "expected 1 material in atlas GLB: {atlas_gltf}"
    );
    let atlas_images = atlas_gltf["images"]
        .as_array()
        .expect("atlas GLB missing images");
    assert_eq!(
        atlas_images.len(),
        4,
        "expected 4 embedded PNG images in atlas GLB: {atlas_gltf}"
    );
    for img in atlas_images {
        assert_eq!(
            img["mimeType"], "image/png",
            "expected image/png mimeType in atlas GLB: {img}"
        );
    }

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase26_vcolor_terrain_carving_catenary_foliage_cards_and_studio3() {
    use std::time::Duration;

    let out_dir = temp_dir("phase26-vcolor-studio3");
    let mut client = McpClient::spawn_with_args(&["mcp", "--reference", "--live-port", "0"]);

    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "phase26-vcolor-studio3", "version": "0.1.0" }
        }),
    );
    let live_url = init["result"]["serverInfo"]["live_url"]
        .as_str()
        .expect("serverInfo.live_url")
        .to_owned();
    assert!(
        live_url.starts_with("http://127.0.0.1:") && live_url.ends_with('/'),
        "unexpected live_url: {live_url}"
    );
    client.send_notification("notifications/initialized", json!({}));

    let addr = live_url
        .strip_prefix("http://")
        .and_then(|s| s.strip_suffix('/'))
        .expect("host:port in live_url")
        .to_owned();

    // 1. Build a rolling_hills terrain heightfield and carve a river with vertex color splatting.
    client.call_tool_json(
        "build_terrain",
        json!({
            "kind": "heightfield",
            "preset": "rolling_hills",
            "size": [12.0, 12.0],
            "divisions": [10, 10]
        }),
    );
    let carved = client.call_tool_json(
        "build_terrain",
        json!({
            "kind": "carve_path",
            "carve_kind": "river",
            "path_points": [[-5.0, 0.0], [0.0, 0.5], [5.0, 0.0]],
            "path_width": 2.0,
            "bank_falloff": 1.5,
            "depth": 0.6,
            "paint_vertex_colors": true
        }),
    );
    assert!(
        carved["modified_vertices"].as_u64().unwrap_or(0) > 0,
        "expected modified_vertices > 0: {carved}"
    );
    assert_eq!(
        carved["painted_vertex_colors"], true,
        "expected painted_vertex_colors == true: {carved}"
    );

    // 2. Fetch /snapshot.json and / from the live Studio 3.0 HTTP server.
    let (snap_status, snap_headers, snap_body) = http_get(&addr, "/snapshot.json");
    assert!(
        snap_status.starts_with("HTTP/1.1 200 OK"),
        "GET /snapshot.json status: {snap_status}"
    );
    assert!(
        snap_headers
            .to_ascii_lowercase()
            .contains("application/json"),
        "GET /snapshot.json headers: {snap_headers}"
    );
    let snapshot: Value = serde_json::from_str(&snap_body).expect("valid snapshot JSON");
    assert_eq!(
        snapshot["has_vertex_colors"], true,
        "expected snapshot.has_vertex_colors == true: {snapshot}"
    );
    let tri_count = snapshot["triangles"]
        .as_array()
        .expect("snapshot.triangles array")
        .len();
    let corner_colors_count = snapshot["corner_colors"]
        .as_array()
        .expect("snapshot.corner_colors array")
        .len();
    assert!(tri_count > 0, "expected non-empty snapshot.triangles");
    assert_eq!(
        corner_colors_count, tri_count,
        "expected snapshot.corner_colors.len() == snapshot.triangles.len()"
    );

    let (html_status, html_headers, html_body) = http_get(&addr, "/");
    assert!(
        html_status.starts_with("HTTP/1.1 200 OK"),
        "GET / status: {html_status}"
    );
    assert!(
        html_headers.to_ascii_lowercase().contains("text/html"),
        "GET / headers: {html_headers}"
    );
    for token in [
        r#"id="lighting-preset""#,
        r#"value="vcolor""#,
        r#"value="uv_checker""#,
        "aColor",
        "uHasVertexColors",
    ] {
        assert!(
            html_body.contains(token),
            "live Studio 3.0 HTML missing expected token {token:?}"
        );
    }

    // 3. Test bake_pbr_maps(vertex_color_mode="packed_utility", vertex_colors_only=true) on a beveled box.
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [2.0, 1.6, 1.2], "output_prefix": "box_vc" }),
    );
    client.call_tool_json(
        "bevel_edges",
        json!({ "target": "all", "width": 0.12, "segments": 1 }),
    );
    let vc_bake = client.call_tool_json(
        "bake_pbr_maps",
        json!({
            "vertex_color_mode": "packed_utility",
            "vertex_colors_only": true
        }),
    );
    assert_eq!(
        vc_bake["vertex_colors_only"], true,
        "expected vertex_colors_only == true: {vc_bake}"
    );
    assert!(
        vc_bake["vertex_colors"]["colored_faces"]
            .as_u64()
            .unwrap_or(0)
            > 0,
        "expected vertex_colors.colored_faces > 0: {vc_bake}"
    );

    let vc_glb_path = out_dir.join("packed_utility_box.glb");
    client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": vc_glb_path.to_str().unwrap(),
            "asset_name": "packed_utility_box"
        }),
    );
    let vc_glb_bytes = std::fs::read(&vc_glb_path).expect("read packed_utility_box.glb");
    assert!(vc_glb_bytes.len() >= 20 && &vc_glb_bytes[0..4] == b"glTF");
    let vc_json_len = u32::from_le_bytes(vc_glb_bytes[12..16].try_into().unwrap()) as usize;
    let vc_gltf: Value =
        serde_json::from_slice(&vc_glb_bytes[20..20 + vc_json_len]).expect("parse GLB JSON");
    assert!(
        vc_gltf["meshes"][0]["primitives"][0]["attributes"]
            .get("COLOR_0")
            .and_then(Value::as_u64)
            .is_some(),
        "expected COLOR_0 attribute in packed_utility GLB: {vc_gltf}"
    );

    // 4. Test build_architecture(kind="catenary_cable") for both smooth_tube and chain_links -> 0 self-intersections.
    for style in ["smooth_tube", "chain_links"] {
        let cable = client.call_tool_json(
            "build_architecture",
            json!({
                "kind": "catenary_cable",
                "start": [-2.0, 0.0, 2.0],
                "end": [2.0, 0.0, 2.0],
                "sag": 0.6,
                "style": style,
                "replace": true
            }),
        );
        assert_eq!(
            cable["style"], style,
            "expected catenary_cable style={style}: {cable}"
        );
        let ix = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
        assert_eq!(
            ix["intersections"].as_array().unwrap().len(),
            0,
            "expected 0 self-intersections for catenary_cable({style}): {ix}"
        );
    }

    // 5. Test build_foliage(kind="foliage_cards", card_kind="grass_tuft", card_count=4, texture_resolution=128).
    let cards = client.call_tool_json(
        "build_foliage",
        json!({
            "kind": "foliage_cards",
            "card_kind": "grass_tuft",
            "card_count": 4,
            "texture_resolution": 128
        }),
    );
    assert_eq!(cards["kind"], "foliage_cards", "{cards}");
    assert_eq!(cards["card_kind"], "grass_tuft", "{cards}");
    assert_eq!(cards["card_count"].as_u64(), Some(4), "{cards}");

    let cards_ix = client.call_tool_json("measure_geometry", json!({ "mode": "intersections" }));
    assert_eq!(
        cards_ix["intersections"].as_array().unwrap().len(),
        0,
        "expected 0 self-intersections for foliage_cards: {cards_ix}"
    );

    let cards_glb_path = out_dir.join("grass_tuft_cards.glb");
    client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": cards_glb_path.to_str().unwrap(),
            "asset_name": "grass_tuft_cards"
        }),
    );
    let cards_bytes = std::fs::read(&cards_glb_path).expect("read grass_tuft_cards.glb");
    assert!(cards_bytes.len() >= 20 && &cards_bytes[0..4] == b"glTF");
    let cards_json_len = u32::from_le_bytes(cards_bytes[12..16].try_into().unwrap()) as usize;
    let cards_gltf: Value =
        serde_json::from_slice(&cards_bytes[20..20 + cards_json_len]).expect("parse cards GLB");
    assert_eq!(
        cards_gltf["materials"][0]["alphaMode"], "MASK",
        "expected materials[0].alphaMode == 'MASK': {cards_gltf}"
    );
    assert_eq!(
        cards_gltf["materials"][0]["doubleSided"], true,
        "expected materials[0].doubleSided == true: {cards_gltf}"
    );
    assert_eq!(
        cards_gltf["images"].as_array().map(Vec::len),
        Some(1),
        "expected 1 embedded RGBA PNG image in foliage cards GLB: {cards_gltf}"
    );

    // 6. Close MCP stdin and verify clean exit.
    let (exit_status, stderr_text) = client.close_and_wait(Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase27_moldpack_export_and_pbr_vcolor_alpha_render_preview() {
    use std::collections::BTreeSet;

    let png_magic: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    let decode_rgba = |bytes: &[u8]| -> (u32, u32, Vec<u8>) {
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().expect("valid png header");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("png buffer size")];
        let info = reader.next_frame(&mut buf).expect("valid png frame");
        buf.truncate(info.buffer_size());
        (info.width, info.height, buf)
    };

    let mut client = McpClient::spawn();
    let out_dir = temp_dir("phase27-moldpack-render");

    // 0. Verify MCP tool surface stays pinned at exactly 50 curated tools.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools/list array");
    assert_eq!(tools.len(), 53, "expected exactly 53 MCP tools");

    // 1. Create rolling terrain, carve a river channel, and bake terrain_splat COLOR_0 vertex colors.
    client.call_tool_json(
        "build_terrain",
        json!({
            "kind": "heightfield",
            "preset": "rolling_hills",
            "size": [12.0, 12.0],
            "divisions": [10, 10]
        }),
    );
    client.call_tool_json(
        "build_terrain",
        json!({
            "kind": "carve_path",
            "carve_kind": "river",
            "path_points": [[-5.0, 0.0], [0.0, 0.5], [5.0, 0.0]],
            "path_width": 2.0,
            "bank_falloff": 1.5,
            "depth": 0.6,
            "paint_vertex_colors": true
        }),
    );
    let vc_bake = client.call_tool_json(
        "bake_pbr_maps",
        json!({
            "vertex_color_mode": "terrain_splat",
            "vertex_colors_only": true
        }),
    );
    assert_eq!(vc_bake["vertex_colors_only"], true, "{vc_bake}");

    // 2. Render shading="vcolor" preview and verify non-empty PNG with chromatic color variation.
    let vcolor_path = out_dir.join("terrain_vcolor.png");
    let vcolor_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "vcolor",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "path": vcolor_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        vcolor_resp["isError"], true,
        "vcolor preview failed: {vcolor_resp}"
    );
    let vcolor_bytes = std::fs::read(&vcolor_path).expect("read vcolor preview PNG");
    assert!(vcolor_bytes.len() > 64 && vcolor_bytes.starts_with(&png_magic));
    let (vw, vh, vcolor_rgba) = decode_rgba(&vcolor_bytes);
    assert_eq!((vw, vh), (160, 160));
    let mut distinct_vcolor_rgb = BTreeSet::<[u8; 3]>::new();
    let mut chromatic_pixels = 0usize;
    for y in 0..vh as usize {
        let row_bg = &vcolor_rgba[(y * vw as usize) * 4..(y * vw as usize) * 4 + 3];
        for x in 0..vw as usize {
            let idx = (y * vw as usize + x) * 4;
            let rgb = [vcolor_rgba[idx], vcolor_rgba[idx + 1], vcolor_rgba[idx + 2]];
            if rgb != [row_bg[0], row_bg[1], row_bg[2]] {
                distinct_vcolor_rgb.insert(rgb);
                if rgb[0].abs_diff(rgb[1]) > 8 || rgb[1].abs_diff(rgb[2]) > 8 {
                    chromatic_pixels += 1;
                }
            }
        }
    }
    assert!(
        distinct_vcolor_rgb.len() > 20 && chromatic_pixels > 100,
        "expected varied chromatic COLOR_0 vcolor render (distinct={}, chromatic={chromatic_pixels})",
        distinct_vcolor_rgb.len()
    );

    // 3. Synthesize weathered_stone PBR textures + projected 3D decal, preserve COLOR_0, and verify
    //    shading="material" differs visibly from flat shading="clay".
    let synth = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "weathered_stone",
            "material_name": "river_stone",
            "resolution": 64,
            "auto_unwrap": true,
            "embed_in_session": true,
            "decals": [
                {
                    "kind": "carved_rune",
                    "position": [0.0, 0.0, 0.2],
                    "normal": [0.0, 0.0, 1.0],
                    "radius": 2.5,
                    "depth": -0.6,
                    "opacity": 1.0,
                    "color": [0.2, 0.85, 0.95]
                }
            ]
        }),
    );
    assert_eq!(synth["status"], "ok", "synthesize_material failed: {synth}");
    client.call_tool_json(
        "bake_pbr_maps",
        json!({
            "vertex_color_mode": "terrain_splat",
            "vertex_colors_only": true
        }),
    );

    let mat_path = out_dir.join("terrain_material.png");
    let mat_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "material",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "path": mat_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        mat_resp["isError"], true,
        "material preview failed: {mat_resp}"
    );
    let clay_path = out_dir.join("terrain_clay.png");
    let clay_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "clay",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "path": clay_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        clay_resp["isError"], true,
        "clay preview failed: {clay_resp}"
    );
    let mat_bytes = std::fs::read(&mat_path).expect("read material preview PNG");
    let clay_bytes = std::fs::read(&clay_path).expect("read clay preview PNG");
    assert!(mat_bytes.starts_with(&png_magic) && clay_bytes.starts_with(&png_magic));
    let (mw, mh, mat_rgba) = decode_rgba(&mat_bytes);
    let (cw, ch, clay_rgba) = decode_rgba(&clay_bytes);
    assert_eq!((mw, mh), (160, 160));
    assert_eq!((cw, ch), (160, 160));
    let differing_pixels = mat_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(clay_rgba.as_chunks::<4>().0)
        .filter(|(a, b)| {
            a[0].abs_diff(b[0]) > 4 || a[1].abs_diff(b[1]) > 4 || a[2].abs_diff(b[2]) > 4
        })
        .count();
    assert!(
        differing_pixels > 500,
        "expected PBR material+decal+vcolor render to differ visibly from clay (diff={differing_pixels})"
    );

    // 4. Generate LOD1 + compound convex colliders and export MOLDPAK1 via export_mesh(action="export_moldpack").
    client.call_tool_json(
        "generate_lods",
        json!({
            "ratios": [0.5],
            "method": "qem"
        }),
    );
    client.call_tool_json(
        "build_collision_hull",
        json!({
            "mode": "compound_convex",
            "max_parts": 2,
            "name_prefix": "river_terrain"
        }),
    );

    let pack_path = out_dir.join("river_terrain.moldpack");
    let exported = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_moldpack",
            "path": pack_path.to_str().unwrap(),
            "asset_name": "river_terrain",
            "include_lods": true,
            "include_colliders": true
        }),
    );
    assert_eq!(exported["status"], "ok", "{exported}");
    assert_eq!(exported["format"], "moldpack", "{exported}");
    assert_eq!(exported["version"].as_u64(), Some(1), "{exported}");
    assert_eq!(exported["asset_name"], "river_terrain", "{exported}");
    assert_eq!(exported["has_vertex_colors"], true, "{exported}");
    assert!(
        exported["embedded_textures"].as_u64().unwrap_or(0) >= 4,
        "expected >= 4 embedded textures in moldpack: {exported}"
    );
    assert!(
        exported["lods"].as_u64().unwrap_or(0) >= 2,
        "expected >= 2 LODs in moldpack: {exported}"
    );
    assert!(
        exported["colliders"].as_u64().unwrap_or(0) >= 1,
        "expected >= 1 collider in moldpack: {exported}"
    );
    assert!(
        exported["bytes"].as_u64().unwrap_or(0) > 32,
        "expected non-empty moldpack bytes: {exported}"
    );

    let pack_bytes = std::fs::read(&pack_path).expect("read exported .moldpack");
    assert!(
        pack_bytes.starts_with(b"MOLDPAK1"),
        "exported .moldpack must begin with MOLDPAK1 magic"
    );
    let pack = mesh_model::moldpack::MoldPack::from_bytes(&pack_bytes)
        .expect("MoldPack::from_bytes must decode exported .moldpack");
    assert_eq!(pack.assets.len(), 1);
    assert_eq!(pack.assets[0].name, "river_terrain");
    assert!(pack.assets[0].lods.len() >= 2);
    assert!(!pack.assets[0].lods[0].colors.is_empty());
    assert_eq!(
        pack.assets[0].lods[0].colors.len(),
        pack.assets[0].lods[0].positions.len()
    );
    assert!(pack.assets[0].textures.len() >= 4);
    assert!(!pack.assets[0].colliders.is_empty());

    // 5. Build alpha-cutout fern cards and verify shading="material" discards transparent pixels
    //    so background shows through gaps compared to opaque clay cards.
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_foliage",
        json!({
            "kind": "foliage_cards",
            "card_kind": "fern_cluster",
            "card_count": 4,
            "texture_resolution": 64
        }),
    );

    let fern_mat_path = out_dir.join("fern_material.png");
    let fern_mat_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "material",
            "view": "front",
            "size": 160,
            "annotate": false,
            "aa": false,
            "ao": false,
            "path": fern_mat_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        fern_mat_resp["isError"], true,
        "fern material preview failed: {fern_mat_resp}"
    );
    let fern_clay_path = out_dir.join("fern_clay.png");
    let fern_clay_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "clay",
            "view": "front",
            "size": 160,
            "annotate": false,
            "aa": false,
            "ao": false,
            "path": fern_clay_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        fern_clay_resp["isError"], true,
        "fern clay preview failed: {fern_clay_resp}"
    );

    let fern_mat_bytes = std::fs::read(&fern_mat_path).expect("read fern material PNG");
    let fern_clay_bytes = std::fs::read(&fern_clay_path).expect("read fern clay PNG");
    assert!(fern_mat_bytes.starts_with(&png_magic) && fern_clay_bytes.starts_with(&png_magic));
    let (fw, fh, fern_mat_rgba) = decode_rgba(&fern_mat_bytes);
    let (_, _, fern_clay_rgba) = decode_rgba(&fern_clay_bytes);
    let mut fern_mat_fg = 0usize;
    let mut fern_clay_fg = 0usize;
    let mut cutout_bg_inside_cards = 0usize;
    for y in 0..fh as usize {
        let row_offset = (y * fw as usize) * 4;
        let bg_mat = [
            fern_mat_rgba[row_offset],
            fern_mat_rgba[row_offset + 1],
            fern_mat_rgba[row_offset + 2],
        ];
        let bg_clay = [
            fern_clay_rgba[row_offset],
            fern_clay_rgba[row_offset + 1],
            fern_clay_rgba[row_offset + 2],
        ];
        for x in 0..fw as usize {
            let idx = (y * fw as usize + x) * 4;
            let is_mat_fg = [
                fern_mat_rgba[idx],
                fern_mat_rgba[idx + 1],
                fern_mat_rgba[idx + 2],
            ] != bg_mat;
            let is_clay_fg = [
                fern_clay_rgba[idx],
                fern_clay_rgba[idx + 1],
                fern_clay_rgba[idx + 2],
            ] != bg_clay;
            if is_mat_fg {
                fern_mat_fg += 1;
            }
            if is_clay_fg {
                fern_clay_fg += 1;
            }
            if is_clay_fg && !is_mat_fg {
                cutout_bg_inside_cards += 1;
            }
        }
    }
    assert!(
        fern_mat_fg > 200 && fern_mat_fg < fern_clay_fg && cutout_bg_inside_cards > 100,
        "expected alpha-cutout fern_cluster cards to let background show through gaps (mat_fg={fern_mat_fg}, clay_fg={fern_clay_fg}, cutout={cutout_bg_inside_cards})"
    );

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase28_cardinal_roles_scene_moldpack_scene_render_and_preview_cli() {
    use std::{io::Read, net::TcpStream, time::Duration};

    let png_magic: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    let decode_rgba = |bytes: &[u8]| -> (u32, u32, Vec<u8>) {
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().expect("valid png header");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("png buffer size")];
        let info = reader.next_frame(&mut buf).expect("valid png frame");
        buf.truncate(info.buffer_size());
        (info.width, info.height, buf)
    };
    let http_get = |port: u16, path: &str| -> (String, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect preview server");
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("set read timeout");
        let req =
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).expect("write HTTP GET");
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).expect("read HTTP response");
        let text = String::from_utf8_lossy(&buf).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").expect("split HTTP response");
        (
            head.lines().next().unwrap_or("").to_owned(),
            body.to_owned(),
        )
    };

    let mut client = McpClient::spawn();
    let out_dir = temp_dir("phase28-cardinal-scene-preview");

    // 1. Verify tools/list remains pinned at exactly 50 curated tools.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools/list array");
    assert_eq!(tools.len(), 53, "expected exactly 53 MCP tools");

    // 2. Auto-published primitive cardinal roles ($top on box, $side on cylinder) with ZERO select_geometry calls.
    let box_res = client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [2.0, 2.0, 1.0]
        }),
    );
    let box_roles = box_res["cardinal_roles"]
        .as_array()
        .expect("box build_primitive must publish cardinal_roles");
    assert!(
        box_roles.contains(&json!("top")),
        "expected 'top' in box cardinal_roles: {box_res}"
    );
    let inset_res = client.call_tool_json(
        "inset_faces",
        json!({
            "target": "$top",
            "distance": 0.2,
            "depth": -0.2
        }),
    );
    assert!(
        inset_res["current_revision"].as_u64().unwrap_or(0) >= 2,
        "expected inset_faces(target='$top') to commit cleanly: {inset_res}"
    );

    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let cyl_res = client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "cylinder",
            "radius": 0.6,
            "height": 1.5,
            "segments": 16
        }),
    );
    let cyl_roles = cyl_res["cardinal_roles"]
        .as_array()
        .expect("cylinder build_primitive must publish cardinal_roles");
    assert!(
        cyl_roles.contains(&json!("side")),
        "expected 'side' in cylinder cardinal_roles: {cyl_res}"
    );
    let side_mat = client.call_tool_json(
        "assign_material",
        json!({
            "target": "$side",
            "name": "cylinder_wall",
            "base_color": [0.85, 0.30, 0.15, 1.0],
            "metallic": 0.25,
            "roughness": 0.40
        }),
    );
    assert!(
        side_mat["assigned_faces"].as_u64().unwrap_or(0) >= 16,
        "expected assign_material(target='$side') to assign cylinder walls: {side_mat}"
    );

    // 3. Flush gap=0.0 assemble_parts with atlas + MOLDPAK1 export + render_preview(source="assembly").
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let asm_atlas_path = out_dir.join("flush_assembly_atlas.glb");
    let asm_pack_path = out_dir.join("flush_assembly.moldpack");
    let asm_res = client.call_tool_json(
        "assemble_parts",
        json!({
            "parts": [
                {
                    "name": "pedestal_base",
                    "source": "primitive",
                    "primitive": { "kind": "box", "size": [2.0, 2.0, 0.8] },
                    "material_preset": "weathered_stone"
                },
                {
                    "name": "pedestal_cap",
                    "source": "primitive",
                    "primitive": { "kind": "box", "size": [1.2, 1.2, 0.6] },
                    "material_preset": "brushed_metal"
                }
            ],
            "instances": [
                {
                    "name": "base_0",
                    "part": "pedestal_base",
                    "translation": [0.0, 0.0, 0.0]
                },
                {
                    "name": "cap_0",
                    "part": "pedestal_cap",
                    "mate_above": { "target": "base_0", "gap": 0.0 }
                }
            ],
            "atlas_resolution": 128,
            "export_atlas_glb_path": asm_atlas_path.to_str().unwrap(),
            "export_moldpack_path": asm_pack_path.to_str().unwrap()
        }),
    );
    assert!(asm_atlas_path.exists(), "expected flush assembly atlas GLB");
    assert!(asm_pack_path.exists(), "expected flush assembly .moldpack");
    assert_eq!(asm_res["atlas"]["draw_calls"], json!(1), "{asm_res}");
    assert_eq!(asm_res["atlas"]["material_count"], json!(1), "{asm_res}");
    assert_eq!(asm_res["atlas"]["uv_overlaps"], json!(0), "{asm_res}");
    assert_eq!(asm_res["moldpack"]["indexed"], json!(true), "{asm_res}");

    let asm_pack_bytes = std::fs::read(&asm_pack_path).expect("read assembly .moldpack");
    assert!(asm_pack_bytes.starts_with(b"MOLDPAK1"));
    let asm_idx = mesh_model::moldpack::MoldPack::inspect_index(&asm_pack_bytes)
        .expect("inspect assembly moldpack index");
    assert_eq!(asm_idx.assets.len(), 2);
    assert_eq!(asm_idx.scenes.len(), 1);
    let asm_decoded = mesh_model::moldpack::MoldPack::from_bytes(&asm_pack_bytes)
        .expect("decode assembly moldpack");
    assert_eq!(asm_decoded.assets.len(), 2);
    assert_eq!(asm_decoded.scenes.len(), 1);

    let asm_png_path = out_dir.join("assembly_material.png");
    let asm_preview = client.call_tool(
        "render_preview",
        json!({
            "source": "assembly",
            "format": "png",
            "shading": "material",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "path": asm_png_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        asm_preview["isError"], true,
        "assembly render_preview failed: {asm_preview}"
    );
    let asm_png = std::fs::read(&asm_png_path).expect("read assembly preview PNG");
    assert!(asm_png.len() > 64 && asm_png.starts_with(&png_magic));
    let (aw, ah, _) = decode_rgba(&asm_png);
    assert_eq!((aw, ah), (160, 160));

    // 4. Carved river COLOR_0 terrain + fern_cards -> build_scene(export_moldpack_path) + render_preview(source="scene").
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_terrain",
        json!({
            "kind": "heightfield",
            "preset": "rolling_hills",
            "size": [12.0, 12.0],
            "divisions": [10, 10]
        }),
    );
    client.call_tool_json(
        "build_terrain",
        json!({
            "kind": "carve_path",
            "carve_kind": "river",
            "path_points": [[-5.0, 0.0], [0.0, 0.6], [5.0, -0.2]],
            "path_width": 2.0,
            "bank_falloff": 1.4,
            "depth": 0.55,
            "paint_vertex_colors": true
        }),
    );
    client.call_tool_json(
        "bake_pbr_maps",
        json!({
            "vertex_color_mode": "terrain_splat",
            "vertex_colors_only": true
        }),
    );
    let terrain_gbin = out_dir.join("river_terrain.gbin");
    client.call_tool_json(
        "export_mesh",
        json!({
            "action": "save_binary",
            "path": terrain_gbin.to_str().unwrap()
        }),
    );

    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_foliage",
        json!({
            "kind": "foliage_cards",
            "card_kind": "fern_cluster",
            "card_count": 4,
            "texture_resolution": 64
        }),
    );

    let scene_pack_path = out_dir.join("primitive_glade.moldpack");
    let scene_res = client.call_tool_json(
        "build_scene",
        json!({
            "scene_name": "primitive_glade",
            "terrain_asset": "river_terrain",
            "assets": [
                {
                    "name": "river_terrain",
                    "source": "checkpoint",
                    "checkpoint_path": terrain_gbin.to_str().unwrap()
                },
                {
                    "name": "fern_cards",
                    "source": "current"
                }
            ],
            "placements": [
                {
                    "name": "fern_hero",
                    "asset": "fern_cards",
                    "layer": "foliage",
                    "drop_on_terrain_xy": [2.0, 2.0],
                    "sink_offset": 0.02
                }
            ],
            "scatters": [
                {
                    "layer": "ferns",
                    "asset": "fern_cards",
                    "seed": 28,
                    "min_spacing": 2.4,
                    "max_instances": 4,
                    "sink_offset": 0.02
                }
            ],
            "export_moldpack_path": scene_pack_path.to_str().unwrap()
        }),
    );
    assert_eq!(scene_res["moldpack"]["indexed"], json!(true), "{scene_res}");
    assert_eq!(
        scene_res["moldpack"]["scene_count"],
        json!(1),
        "{scene_res}"
    );

    let scene_pack_bytes = std::fs::read(&scene_pack_path).expect("read scene .moldpack");
    assert!(scene_pack_bytes.starts_with(b"MOLDPAK1"));
    let scene_idx = mesh_model::moldpack::MoldPack::inspect_index(&scene_pack_bytes)
        .expect("inspect scene moldpack index");
    assert_eq!(
        scene_idx.header.flags,
        mesh_model::moldpack::MOLDPAK_FLAG_INDEXED
    );
    assert_eq!(scene_idx.scenes.len(), 1);
    assert_eq!(scene_idx.scenes[0].name, "primitive_glade");
    let full_scene_pack = mesh_model::moldpack::MoldPack::from_bytes(&scene_pack_bytes)
        .expect("decode scene moldpack");
    let lazy_terrain =
        mesh_model::moldpack::MoldPack::load_asset_by_name(&scene_pack_bytes, "river_terrain")
            .expect("lazy load river_terrain");
    let lazy_ferns =
        mesh_model::moldpack::MoldPack::load_asset_by_name(&scene_pack_bytes, "fern_cards")
            .expect("lazy load fern_cards");
    let lazy_scene =
        mesh_model::moldpack::MoldPack::load_scene_by_name(&scene_pack_bytes, "primitive_glade")
            .expect("lazy load primitive_glade");
    assert_eq!(
        &lazy_terrain,
        full_scene_pack
            .assets
            .iter()
            .find(|a| a.name == "river_terrain")
            .expect("river_terrain in full scene pack")
    );
    assert_eq!(
        &lazy_ferns,
        full_scene_pack
            .assets
            .iter()
            .find(|a| a.name == "fern_cards")
            .expect("fern_cards in full scene pack")
    );
    assert_eq!(&lazy_scene, &full_scene_pack.scenes[0]);

    let scene_png_path = out_dir.join("scene_material.png");
    let scene_preview = client.call_tool(
        "render_preview",
        json!({
            "source": "scene",
            "format": "png",
            "shading": "material",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "path": scene_png_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        scene_preview["isError"], true,
        "scene render_preview failed: {scene_preview}"
    );
    let scene_png = std::fs::read(&scene_png_path).expect("read scene preview PNG");
    assert!(scene_png.len() > 64 && scene_png.starts_with(&png_magic));
    let (sw, sh, _) = decode_rgba(&scene_png);
    assert_eq!((sw, sh), (160, 160));

    // 5. Export fern_cards.glb, reset, and import_mesh WITHOUT passing allow_self_intersections.
    let fern_glb_path = out_dir.join("fern_cards.glb");
    client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": fern_glb_path.to_str().unwrap(),
            "asset_name": "fern_cards"
        }),
    );
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let imported_fern = client.call_tool_json(
        "import_mesh",
        json!({
            "path": fern_glb_path.to_str().unwrap(),
            "replace": true
        }),
    );
    assert_eq!(imported_fern["status"], json!("ok"), "{imported_fern}");
    assert_eq!(
        imported_fern["allow_self_intersections"],
        json!(true),
        "expected double-sided MASK GLB to auto-enable allow_self_intersections: {imported_fern}"
    );
    assert!(
        imported_fern["embedded_textures_imported"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "expected embedded fern PNG texture to be preserved on import: {imported_fern}"
    );
    assert!(
        imported_fern["counts"]["faces"].as_u64().unwrap_or(0) > 0,
        "expected non-empty imported fern mesh: {imported_fern}"
    );

    // 6. Exercise mesh_cli::build_preview_payload_from_file, HTTP pack viewer endpoints, and `mold preview --dump-summary`.
    let payload = mesh_cli::build_preview_payload_from_file(&scene_pack_path)
        .expect("build_preview_payload_from_file");
    assert_eq!(payload.format, "moldpack");
    assert_eq!(payload.assets[0].name, "[Scene] primitive_glade");

    let server = payload
        .start_server("127.0.0.1", 0)
        .expect("start pack preview server");
    let port = server.port();

    let (st_pack, body_pack) = http_get(port, "/pack.json");
    assert!(
        st_pack.contains("200 OK"),
        "unexpected /pack.json status: {st_pack}"
    );
    let manifest: Value = serde_json::from_str(&body_pack).expect("parse /pack.json");
    assert_eq!(manifest["pack_mode"], json!(true), "{manifest}");
    assert_eq!(
        manifest["assets"][0]["name"],
        json!("[Scene] primitive_glade"),
        "{manifest}"
    );

    let (st_a0, body_a0) = http_get(port, "/pack/asset/0.json");
    assert!(
        st_a0.contains("200 OK"),
        "unexpected /pack/asset/0.json status: {st_a0}"
    );
    let snap0: Value = serde_json::from_str(&body_a0).expect("parse /pack/asset/0.json");
    assert_eq!(snap0["viewer"]["selection_mode"], json!("assembly"));
    assert!(
        snap0["triangles"]
            .as_array()
            .is_some_and(|tris| !tris.is_empty()),
        "expected non-empty triangles in scene Studio 3.0 snapshot"
    );

    let (st_root, body_root) = http_get(port, "/");
    assert!(st_root.contains("200 OK"), "unexpected / status: {st_root}");
    assert!(
        body_root.contains(r#"id="pack-asset-select""#),
        "expected #pack-asset-select in Studio 3.0 preview HTML"
    );
    drop(server);

    let preview_out = Command::new(env!("CARGO_BIN_EXE_mold"))
        .args([
            "preview",
            scene_pack_path.to_str().unwrap(),
            "--dump-summary",
        ])
        .output()
        .expect("run mold preview --dump-summary");
    assert!(
        preview_out.status.success(),
        "mold preview --dump-summary failed: {}",
        String::from_utf8_lossy(&preview_out.stderr)
    );
    let summary: Value = serde_json::from_slice(&preview_out.stdout)
        .expect("parse mold preview --dump-summary JSON");
    assert_eq!(summary["format"], json!("moldpack"), "{summary}");
    assert_eq!(
        summary["assets"][0]["name"],
        json!("[Scene] primitive_glade"),
        "{summary}"
    );
    assert_eq!(
        summary["scenes"][0]["name"],
        json!("primitive_glade"),
        "{summary}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase29_tiled_terrain_modular_kit_ragdoll_and_blend_clips() {
    let png_magic = [0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("phase29-world-kit-ragdoll-ik");

    // 1. Verify tools/list remains pinned at exactly 50 curated tools.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools/list array");
    assert_eq!(tools.len(), 53, "expected exactly 53 MCP tools");

    // 2. Seam-matched 2x2 river-carved tiled_heightfield -> indexed MOLDPAK1 + vcolor render_preview.
    let terrain_pack_path = out_dir.join("phase29_tiled_terrain.moldpack");
    let terrain_res = client.call_tool_json(
        "build_terrain",
        json!({
            "kind": "tiled_heightfield",
            "tiles_x": 2,
            "tiles_y": 2,
            "tile_size": 8.0,
            "subdivisions_per_tile": 6,
            "carve_kind": "river",
            "path_points": [[-7.0, -2.0], [0.0, 0.5], [7.0, 2.0]],
            "texture_resolution": 64,
            "export_moldpack_path": terrain_pack_path.to_str().unwrap()
        }),
    );
    assert_eq!(terrain_res["status"], json!("ok"), "{terrain_res}");
    assert_eq!(
        terrain_res["kind"],
        json!("tiled_heightfield"),
        "{terrain_res}"
    );
    assert_eq!(terrain_res["tile_count"], json!(4), "{terrain_res}");
    let seam_pos = terrain_res["max_seam_pos_error"]
        .as_f64()
        .expect("max_seam_pos_error");
    assert!(
        seam_pos < 1e-5,
        "expected max_seam_pos_error < 1e-5, got {seam_pos}: {terrain_res}"
    );
    assert_eq!(
        terrain_res["moldpack"]["indexed"],
        json!(true),
        "{terrain_res}"
    );
    assert_eq!(
        terrain_res["moldpack"]["asset_count"],
        json!(4),
        "{terrain_res}"
    );
    assert!(
        terrain_pack_path.exists(),
        "expected tiled terrain .moldpack"
    );
    let terrain_pack_bytes =
        std::fs::read(&terrain_pack_path).expect("read tiled terrain .moldpack");
    assert!(terrain_pack_bytes.starts_with(b"MOLDPAK1"));
    let lazy_tile =
        mesh_model::moldpack::MoldPack::load_asset_by_name(&terrain_pack_bytes, "tile_0_1")
            .expect("lazy load tile_0_1 from tiled terrain .moldpack");
    assert_eq!(lazy_tile.name, "tile_0_1");
    assert_eq!(lazy_tile.textures.len(), 4);

    let terrain_png_path = out_dir.join("phase29_terrain_vcolor.png");
    let terrain_preview = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "vcolor",
            "view": "three_quarter",
            "size": 128,
            "annotate": false,
            "path": terrain_png_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        terrain_preview["isError"], true,
        "tiled terrain vcolor render_preview failed: {terrain_preview}"
    );
    let terrain_png = std::fs::read(&terrain_png_path).expect("read terrain vcolor PNG");
    assert!(terrain_png.len() > 64 && terrain_png.starts_with(&png_magic));

    // 3. 7-piece 1-draw-call modular_kit -> indexed MOLDPAK1 + 4-PNG GLB + material render_preview.
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let kit_pack_path = out_dir.join("phase29_modular_kit.moldpack");
    let kit_glb_path = out_dir.join("phase29_modular_kit.glb");
    let kit_res = client.call_tool_json(
        "build_architecture",
        json!({
            "kind": "modular_kit",
            "grid_size": 2.0,
            "texture_resolution": 64,
            "export_moldpack_path": kit_pack_path.to_str().unwrap(),
            "export_glb_path": kit_glb_path.to_str().unwrap()
        }),
    );
    assert_eq!(kit_res["status"], json!("ok"), "{kit_res}");
    assert_eq!(kit_res["kind"], json!("modular_kit"), "{kit_res}");
    assert_eq!(kit_res["piece_count"], json!(7), "{kit_res}");
    assert!(
        kit_res["glb_bytes"].as_u64().unwrap_or(0) > 0,
        "expected non-zero modular kit GLB bytes: {kit_res}"
    );
    assert_eq!(kit_res["moldpack"]["indexed"], json!(true), "{kit_res}");
    assert_eq!(kit_res["moldpack"]["asset_count"], json!(7), "{kit_res}");
    assert!(kit_pack_path.exists(), "expected modular kit .moldpack");
    assert!(kit_glb_path.exists(), "expected modular kit .glb");

    let kit_glb_bytes = std::fs::read(&kit_glb_path).expect("read modular kit .glb");
    assert_eq!(&kit_glb_bytes[0..4], b"glTF");
    let kit_json_len = u32::from_le_bytes(kit_glb_bytes[12..16].try_into().unwrap()) as usize;
    let kit_doc: Value = serde_json::from_slice(&kit_glb_bytes[20..20 + kit_json_len])
        .expect("parse modular kit GLB JSON chunk");
    assert_eq!(kit_doc["materials"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        kit_doc["meshes"][0]["primitives"].as_array().map(Vec::len),
        Some(1)
    );
    assert_eq!(kit_doc["images"].as_array().map(Vec::len), Some(4));

    let kit_pack_bytes = std::fs::read(&kit_pack_path).expect("read modular kit .moldpack");
    let lazy_archway =
        mesh_model::moldpack::MoldPack::load_asset_by_name(&kit_pack_bytes, "kit_archway")
            .expect("lazy load kit_archway from modular kit .moldpack");
    assert_eq!(lazy_archway.name, "kit_archway");
    assert_eq!(lazy_archway.textures.len(), 4);

    let kit_png_path = out_dir.join("phase29_kit_material.png");
    let kit_preview = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "material",
            "view": "three_quarter",
            "size": 128,
            "annotate": false,
            "path": kit_png_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        kit_preview["isError"], true,
        "modular kit material render_preview failed: {kit_preview}"
    );
    let kit_png = std::fs::read(&kit_png_path).expect("read modular kit material PNG");
    assert!(kit_png.len() > 64 && kit_png.starts_with(&png_magic));

    // 4. rig_and_skin on biped: auto_rig + idle_breathe + walk_cycle -> fit_ragdoll -> blend_clips ->
    //    extract_root_motion -> solve_two_bone_ik.
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [1.2, 0.8, 2.0]
        }),
    );
    client.call_tool_json("subdivide_or_smooth", json!({ "levels": 2 }));
    client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "auto_rig",
            "preset": "biped"
        }),
    );
    client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "idle_breathe",
            "duration": 2.0
        }),
    );
    client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2
        }),
    );

    let ragdoll_res = client.call_tool_json("rig_and_skin", json!({ "action": "fit_ragdoll" }));
    assert_eq!(ragdoll_res["status"], json!("ok"), "{ragdoll_res}");
    assert_eq!(ragdoll_res["capsule_count"], json!(13), "{ragdoll_res}");
    assert!(
        ragdoll_res["total_mass_kg"].as_f64().unwrap_or(0.0) > 0.0,
        "expected positive total_mass_kg: {ragdoll_res}"
    );
    assert_eq!(
        ragdoll_res["capsules"].as_array().map(Vec::len),
        Some(13),
        "{ragdoll_res}"
    );

    let blend_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "blend_clips",
            "clip_a": "idle_breathe",
            "clip_b": "walk_cycle",
            "alpha": 0.5,
            "clip_name": "walk_idle_50",
            "sample_count": 9
        }),
    );
    assert_eq!(blend_res["status"], json!("ok"), "{blend_res}");
    assert_eq!(blend_res["clip_name"], json!("walk_idle_50"), "{blend_res}");
    assert_eq!(blend_res["key_count"], json!(9), "{blend_res}");
    assert_eq!(blend_res["total_clips"], json!(3), "{blend_res}");

    let rm_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "extract_root_motion",
            "clip_name": "walk_cycle",
            "root_bone_index": 0,
            "replace_clip": true
        }),
    );
    assert_eq!(rm_res["status"], json!("ok"), "{rm_res}");
    assert!(
        rm_res["motion"]["duration_sec"].as_f64().unwrap_or(0.0) > 0.0,
        "expected positive root motion duration_sec: {rm_res}"
    );

    let ik_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "solve_two_bone_ik",
            "root": [0.0, 0.0, 1.0],
            "mid": [0.0, 0.05, 0.5],
            "end": [0.0, 0.0, 0.0],
            "target": [0.0, 0.15, 0.2],
            "pole_dir": [0.0, 1.0, 0.0]
        }),
    );
    assert_eq!(ik_res["status"], json!("ok"), "{ik_res}");
    assert_eq!(ik_res["clamped"], json!(false), "{ik_res}");
    let reach_err = ik_res["reach_error"].as_f64().expect("reach_error");
    assert!(
        reach_err < 1e-4,
        "expected analytic 2-bone IK reach_error < 1e-4, got {reach_err}: {ik_res}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase30_mirror_weld_hair_transfer_facial_morphs_audit_and_turnaround() {
    let png_magic = [0x89u8, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("phase30-character-toolkit");

    // 1. Verify tools/list remains pinned at exactly 50 curated tools.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools/list array");
    assert_eq!(tools.len(), 53, "expected exactly 53 MCP tools");

    // 2. Build a half-box on x in [0, 0.4] -> mirror_weld(axis='x') -> symmetric watertight solid.
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [0.4, 0.36, 1.8]
        }),
    );
    client.call_tool_json(
        "transform_or_pattern",
        json!({
            "mode": "translate",
            "offset": [0.2, 0.0, 0.9]
        }),
    );
    let mirror_res = client.call_tool_json(
        "transform_or_pattern",
        json!({
            "mode": "mirror_weld",
            "axis": "x"
        }),
    );
    assert_eq!(mirror_res["status"], json!("ok"), "{mirror_res}");
    assert_eq!(mirror_res["mode"], json!("mirror_weld"), "{mirror_res}");
    assert_eq!(mirror_res["closed_manifold"], json!(true), "{mirror_res}");
    assert!(
        mirror_res["welded_center_vertices"].as_u64().unwrap_or(0) >= 4,
        "expected welded center seam vertices: {mirror_res}"
    );

    let full_after_mirror = client.call_tool_json("inspect_scene", json!({ "view": "full" }));
    let min_x = full_after_mirror["mesh"]["bounds"]["min"][0]
        .as_f64()
        .expect("bounds min x");
    let max_x = full_after_mirror["mesh"]["bounds"]["max"][0]
        .as_f64()
        .expect("bounds max x");
    assert!(
        (min_x - (-0.4)).abs() < 1e-4 && (max_x - 0.4).abs() < 1e-4,
        "expected symmetric X bounds [-0.4, 0.4], got [{min_x}, {max_x}]"
    );

    // 3. Subdivide, ground on Z=0, auto_rig(biped), add idle_breathe + walk_cycle,
    //    add facial morphs smile & blink_l, mirror_morph(blink_l -> blink_r), mirror_weights,
    //    audit via check_quality(character_audit), render 4-panel character_turnaround,
    //    and export rigged body .glb.
    client.call_tool_json("subdivide_or_smooth", json!({ "levels": 2 }));
    let full_subdiv = client.call_tool_json("inspect_scene", json!({ "view": "full" }));
    let min_z = full_subdiv["mesh"]["bounds"]["min"][2]
        .as_f64()
        .expect("subdiv min z");
    if min_z.abs() > 1e-6 {
        client.call_tool_json(
            "transform_or_pattern",
            json!({
                "mode": "translate",
                "offset": [0.0, 0.0, -min_z]
            }),
        );
    }

    let rigged = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "auto_rig",
            "preset": "biped"
        }),
    );
    assert_eq!(rigged["status"], json!("ok"), "{rigged}");
    assert_eq!(rigged["bone_count"], json!(13), "{rigged}");

    client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "idle_breathe",
            "duration": 2.0,
            "amplitude": 0.8
        }),
    );
    client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.65
        }),
    );
    let smile_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_morph_target",
            "morph_name": "smile",
            "morph_preset": "smile",
            "strength": 0.75
        }),
    );
    assert_eq!(smile_res["status"], json!("ok"), "{smile_res}");
    assert_eq!(smile_res["geometry_valid"], json!(true), "{smile_res}");

    let blink_l_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_morph_target",
            "morph_name": "blink_l",
            "morph_preset": "blink_l",
            "strength": 0.8
        }),
    );
    assert_eq!(blink_l_res["status"], json!("ok"), "{blink_l_res}");
    assert_eq!(blink_l_res["geometry_valid"], json!(true), "{blink_l_res}");

    let blink_r_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "mirror_morph",
            "source_morph_name": "blink_l",
            "morph_name": "blink_r"
        }),
    );
    assert_eq!(blink_r_res["status"], json!("ok"), "{blink_r_res}");
    assert_eq!(blink_r_res["morph_name"], json!("blink_r"), "{blink_r_res}");
    assert!(
        blink_r_res["vertex_deltas"].as_u64().unwrap_or(0) > 0,
        "expected non-zero mirrored blink_r deltas: {blink_r_res}"
    );
    assert_eq!(
        blink_r_res["total_morph_targets"],
        json!(3),
        "{blink_r_res}"
    );

    let mw_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "mirror_weights"
        }),
    );
    assert_eq!(mw_res["status"], json!("ok"), "{mw_res}");
    assert_eq!(mw_res["paired_bones"], json!(8), "{mw_res}");
    assert!(
        mw_res["mirrored_vertices"].as_u64().unwrap_or(0) > 0,
        "{mw_res}"
    );

    let audit_res = client.call_tool_json(
        "check_quality",
        json!({
            "mode": "character_audit"
        }),
    );
    assert_eq!(audit_res["status"], json!("ok"), "{audit_res}");
    assert_eq!(audit_res["is_grounded"], json!(true), "{audit_res}");
    assert_eq!(audit_res["watertight"], json!(true), "{audit_res}");
    assert_eq!(audit_res["animation_ready"], json!(true), "{audit_res}");
    assert_eq!(audit_res["audit"]["bone_count"], json!(13), "{audit_res}");
    assert_eq!(audit_res["audit"]["morph_count"], json!(3), "{audit_res}");
    assert_eq!(audit_res["audit"]["clip_count"], json!(2), "{audit_res}");

    let turnaround_png_path = out_dir.join("phase30_character_turnaround.png");
    let turnaround = client.call_tool(
        "render_preview",
        json!({
            "view": "character_turnaround",
            "shading": "material",
            "size": 256,
            "path": turnaround_png_path.to_str().unwrap()
        }),
    );
    assert_ne!(
        turnaround["isError"], true,
        "character_turnaround render_preview failed: {turnaround}"
    );
    let turnaround_bytes =
        std::fs::read(&turnaround_png_path).expect("read character_turnaround PNG");
    assert!(
        turnaround_bytes.len() > 64 && turnaround_bytes.starts_with(&png_magic),
        "invalid turnaround PNG header"
    );
    let tw = u32::from_be_bytes(turnaround_bytes[16..20].try_into().unwrap());
    let th = u32::from_be_bytes(turnaround_bytes[20..24].try_into().unwrap());
    assert_eq!((tw, th), (256, 256));

    let body_glb_path = out_dir.join("phase30_rigged_body.glb");
    let body_export = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": body_glb_path.to_str().unwrap()
        }),
    );
    assert_eq!(body_export["status"], json!("ok"), "{body_export}");
    assert!(body_glb_path.exists());

    // 4. Surface-snapped AlphaCards hair via rig_and_skin(action='add_hair').
    let hair_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_hair",
            "hair_style": "swept_back",
            "geometry_mode": "alpha_cards",
            "snap_to_active": true,
            "replace": true,
            "texture_resolution": 64
        }),
    );
    assert_eq!(hair_res["status"], json!("ok"), "{hair_res}");
    assert_eq!(hair_res["is_alpha_masked"], json!(true), "{hair_res}");
    assert_eq!(hair_res["snapped_to_surface"], json!(true), "{hair_res}");
    assert!(
        hair_res["embedded_textures"].as_u64().unwrap_or(0) >= 1,
        "expected >= 1 embedded hair texture: {hair_res}"
    );

    // 5. Transfer weights from exported rigged body .glb onto a garment mesh.
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [0.90, 0.48, 1.88]
        }),
    );
    client.call_tool_json(
        "transform_or_pattern",
        json!({
            "mode": "translate",
            "offset": [0.0, 0.0, 0.90]
        }),
    );
    client.call_tool_json("subdivide_or_smooth", json!({ "levels": 1 }));
    let xfer_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "transfer_weights",
            "source_glb_path": body_glb_path.to_str().unwrap()
        }),
    );
    assert_eq!(xfer_res["status"], json!("ok"), "{xfer_res}");
    assert!(
        xfer_res["transferred_vertices"].as_u64().unwrap_or(0) > 0,
        "{xfer_res}"
    );
    assert_eq!(xfer_res["bones"], json!(13), "{xfer_res}");
    assert_eq!(xfer_res["clips"], json!(2), "{xfer_res}");

    // 6. Rigid bone attachment on a helmet box via rig_and_skin(action='attach_rigid').
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [0.32, 0.32, 0.28]
        }),
    );
    let rigid_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "attach_rigid",
            "bone_name": "head",
            "preset": "biped"
        }),
    );
    assert_eq!(rigid_res["status"], json!("ok"), "{rigid_res}");
    assert_eq!(rigid_res["bone_name"], json!("head"), "{rigid_res}");
    assert!(
        rigid_res["bound_vertices"].as_u64().unwrap_or(0) > 0,
        "{rigid_res}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase31_character_base_sdf_garment_expression_pose_sheets_and_skinned_moldpack() {
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("mcp-phase31-character");
    let png_magic = [0x89u8, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

    // 1. Verify strictly 50 MCP tools advertised (zero new top-level tools).
    let tools_res = client.request("tools/list", json!({}));
    let tools = tools_res["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(
        tools.len(),
        53,
        "Phase 31+ keeps MCP tool count pinned at 53"
    );

    // 2. Test sdf_sculpt with smooth-blended mirrored primitives and face labels.
    let sdf_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "sdf_sculpt",
            "resolution": 20,
            "ground_z": true,
            "nodes": [
                {
                    "kind": "ellipsoid",
                    "center": [0.0, 0.0, 0.5],
                    "radii": [0.20, 0.16, 0.25],
                    "blend_radius": 0.05,
                    "label": "core"
                },
                {
                    "kind": "capsule",
                    "start": [0.16, 0.0, 0.58],
                    "end": [0.36, 0.0, 0.42],
                    "radius_start": 0.07,
                    "radius_end": 0.05,
                    "blend_radius": 0.04,
                    "mirror_x": true,
                    "label": "wing"
                }
            ]
        }),
    );
    assert_eq!(sdf_res["status"], json!("ok"), "{sdf_res}");
    assert!(
        sdf_res["vertex_count"].as_u64().unwrap_or(0) > 50,
        "{sdf_res}"
    );
    assert!(
        sdf_res["triangle_count"].as_u64().unwrap_or(0) > 100,
        "{sdf_res}"
    );
    assert!(
        sdf_res["labels"]["$core"].as_u64().unwrap_or(0) > 0
            && sdf_res["labels"]["$wing"].as_u64().unwrap_or(0) > 0,
        "expected labeled SDF face selections: {sdf_res}"
    );

    // 3. Build parametric Heroic A-pose character base with auto_rig=true.
    let base_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "resolution": 22,
            "auto_rig": true
        }),
    );
    assert_eq!(base_res["status"], json!("ok"), "{base_res}");
    assert_eq!(base_res["archetype"], json!("heroic"), "{base_res}");
    assert_eq!(base_res["pose"], json!("a_pose"), "{base_res}");
    assert_eq!(base_res["auto_rigged"], json!(true), "{base_res}");
    assert_eq!(base_res["bone_count"], json!(13), "{base_res}");
    assert!(
        base_res["symmetry_error"].as_f64().unwrap_or(1.0) < 1e-3,
        "{base_res}"
    );
    assert!(
        base_res["roles"]["$torso"].as_u64().unwrap_or(0) > 0
            && base_res["roles"]["$pelvis"].as_u64().unwrap_or(0) > 0
            && base_res["roles"]["$head"].as_u64().unwrap_or(0) > 0,
        "expected anatomical roles: {base_res}"
    );
    assert!(
        base_res["sockets"].as_array().is_some_and(|s| s.len() >= 4),
        "expected default character sockets: {base_res}"
    );

    // 4. Add procedural clips + facial morphs + custom socket + ragdoll fit.
    client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.65
        }),
    );
    for (mname, mpreset) in [("smile", "smile"), ("snarl", "snarl"), ("shock", "shock")] {
        let mr = client.call_tool_json(
            "rig_and_skin",
            json!({
                "action": "add_morph_target",
                "morph_name": mname,
                "morph_preset": mpreset,
                "strength": 0.75
            }),
        );
        assert_eq!(mr["status"], json!("ok"), "{mr}");
    }

    let sock_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_socket",
            "socket_name": "weapon_r",
            "bone_name": "forearm_r",
            "world_position": [0.46, 0.02, 0.98]
        }),
    );
    assert_eq!(sock_res["status"], json!("ok"), "{sock_res}");
    assert_eq!(sock_res["socket_name"], json!("weapon_r"), "{sock_res}");
    assert_eq!(sock_res["bone_name"], json!("forearm_r"), "{sock_res}");

    let rag_res = client.call_tool_json("rig_and_skin", json!({ "action": "fit_ragdoll" }));
    assert_eq!(rag_res["status"], json!("ok"), "{rag_res}");
    assert_eq!(rag_res["capsule_count"], json!(13), "{rag_res}");

    // 5. Render expression_sheet, pose_sheet, and posed single-view PNGs via render_preview.
    let expr_png = out_dir.join("phase31_expression_sheet.png");
    let expr_resp = client.call_tool(
        "render_preview",
        json!({
            "view": "expression_sheet",
            "morph_names": ["smile", "snarl", "shock"],
            "size": 256,
            "aa": false,
            "path": expr_png.to_str().unwrap()
        }),
    );
    assert_ne!(expr_resp["isError"], true, "{expr_resp}");
    let expr_bytes = std::fs::read(&expr_png).expect("read expression_sheet PNG");
    assert!(expr_bytes.len() > 64 && expr_bytes.starts_with(&png_magic));

    let pose_png = out_dir.join("phase31_pose_sheet.png");
    let pose_resp = client.call_tool(
        "render_preview",
        json!({
            "view": "pose_sheet",
            "clip_name": "walk_cycle",
            "size": 256,
            "aa": false,
            "path": pose_png.to_str().unwrap()
        }),
    );
    assert_ne!(pose_resp["isError"], true, "{pose_resp}");
    let pose_bytes = std::fs::read(&pose_png).expect("read pose_sheet PNG");
    assert!(pose_bytes.len() > 64 && pose_bytes.starts_with(&png_magic));

    let posed_single_png = out_dir.join("phase31_posed_three_quarter.png");
    let posed_single = client.call_tool(
        "render_preview",
        json!({
            "view": "three_quarter",
            "clip_name": "walk_cycle",
            "clip_time": 0.3,
            "morph_weights": { "smile": 1.0 },
            "size": 192,
            "aa": false,
            "path": posed_single_png.to_str().unwrap()
        }),
    );
    assert_ne!(posed_single["isError"], true, "{posed_single}");
    let posed_meta_text = posed_single["content"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find_map(|c| c.get("text").and_then(Value::as_str))
        })
        .expect("posed preview metadata text");
    let posed_meta: serde_json::Value =
        serde_json::from_str(posed_meta_text).expect("parse posed metadata JSON");
    assert_eq!(posed_meta["posed"], json!(true), "{posed_meta}");
    assert_eq!(posed_meta["clip_name"], json!("walk_cycle"), "{posed_meta}");
    let posed_bytes = std::fs::read(&posed_single_png).expect("read posed PNG");
    assert!(posed_bytes.len() > 64 && posed_bytes.starts_with(&png_magic));

    // 6. Export extended streaming skinned MOLDPAK1 with ragdoll capsules & sockets.
    let pack_path = out_dir.join("phase31_hero.moldpack");
    let pack_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_moldpack",
            "path": pack_path.to_str().unwrap(),
            "asset_name": "hero_p31",
            "include_ragdoll": true,
            "include_sockets": true,
            "indexed": true
        }),
    );
    assert_eq!(pack_res["status"], json!("ok"), "{pack_res}");
    assert_eq!(pack_res["indexed"], json!(true), "{pack_res}");
    assert_eq!(pack_res["extended_skin"], json!(true), "{pack_res}");
    assert_eq!(pack_res["flags"], json!(3), "{pack_res}");
    assert_eq!(pack_res["bones"], json!(13), "{pack_res}");
    assert_eq!(pack_res["morph_targets"], json!(3), "{pack_res}");
    assert_eq!(pack_res["clips"], json!(1), "{pack_res}");
    assert_eq!(pack_res["ragdoll_capsules"], json!(13), "{pack_res}");
    assert!(
        pack_res["sockets"].as_u64().unwrap_or(0) >= 7,
        "expected default + custom weapon_r socket: {pack_res}"
    );
    let pack_bytes = std::fs::read(&pack_path).expect("read exported moldpack");
    let decoded = mesh_model::moldpack::MoldPack::from_bytes(&pack_bytes)
        .expect("decode exported extended moldpack");
    assert_eq!(decoded.assets.len(), 1);
    let skin = decoded.assets[0].skin.as_ref().expect("pack skin");
    assert_eq!(skin.ragdoll_capsules.len(), 13);
    assert!(skin.sockets.iter().any(|s| s.name == "weapon_r"));

    // 7. Extract zero-poke-through garment shell from $torso + $pelvis with auto weight transfer.
    let garment_glb = out_dir.join("phase31_tunic.glb");
    let garment_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "extract_garment_shell",
            "roles": ["$torso", "$pelvis"],
            "ease": 0.016,
            "thickness": 0.008,
            "hem_flare": 0.012,
            "auto_transfer_weights": true,
            "replace": true,
            "export_glb_path": garment_glb.to_str().unwrap()
        }),
    );
    assert_eq!(garment_res["status"], json!("ok"), "{garment_res}");
    assert_eq!(
        garment_res["weights_transferred"],
        json!(true),
        "{garment_res}"
    );
    assert_eq!(garment_res["bones"], json!(13), "{garment_res}");
    assert!(
        garment_res["triangle_count"].as_u64().unwrap_or(0) > 100,
        "{garment_res}"
    );
    assert!(garment_glb.exists(), "expected exported skinned tunic GLB");

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase31_h2h6_friction_fixes() {
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("mcp-phase31-h2h6-fixes");
    let png_magic = [0x89u8, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

    // Parse a GLB into JSON root and assert every image is embedded as a bufferView PNG.
    let assert_glb_has_embedded_pngs = |glb_path: &std::path::Path,
                                        expected_images: usize|
     -> Value {
        let bytes = std::fs::read(glb_path).expect("read GLB");
        assert!(
            bytes.len() > 28 && &bytes[0..4] == b"glTF",
            "invalid GLB header"
        );
        let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&bytes[20..20 + json_len]).expect("parse GLB JSON");
        let bin_hdr = 20 + json_len;
        let bin_len = u32::from_le_bytes(bytes[bin_hdr..bin_hdr + 4].try_into().unwrap()) as usize;
        let bin = &bytes[bin_hdr + 8..bin_hdr + 8 + bin_len];
        let images = doc["images"].as_array().expect("GLB images array");
        assert_eq!(
            images.len(),
            expected_images,
            "expected {expected_images} embedded PNG images in {}: {images:?}",
            glb_path.display()
        );
        let views = doc["bufferViews"].as_array().expect("GLB bufferViews");
        for (i, img) in images.iter().enumerate() {
            assert!(
                img.get("uri").is_none(),
                "image[{i}] must be embedded via bufferView, not external uri: {img}"
            );
            assert_eq!(
                img["mimeType"],
                json!("image/png"),
                "image[{i}] mimeType must be image/png: {img}"
            );
            let bv_idx = img["bufferView"].as_u64().expect("image bufferView") as usize;
            let bv = &views[bv_idx];
            let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize;
            let len = bv["byteLength"].as_u64().expect("bufferView byteLength") as usize;
            assert!(
                off + len <= bin.len() && len >= 8 && bin[off..off + 8] == png_magic,
                "image[{i}] bufferView {bv_idx} does not point to valid PNG bytes"
            );
        }
        doc
    };

    // 0. Verify strictly 50 MCP tools advertised.
    let tools_res = client.request("tools/list", json!({}));
    assert_eq!(
        tools_res["result"]["tools"]
            .as_array()
            .expect("tools array")
            .len(),
        53,
        "MCP tool count must remain strictly 53"
    );

    // 1. Fix #5 + Fix #2: High-res (>4,096 faces) character base -> unwrap_and_pack_uvs(mode='smart').
    let hi_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "resolution": 36,
            "auto_rig": false
        }),
    );
    assert_eq!(hi_res["status"], json!("ok"), "{hi_res}");
    let tri_count = hi_res["triangle_count"].as_u64().unwrap_or(0);
    assert!(
        tri_count > 4096,
        "resolution=36 heroic character base should exceed 4096 faces (got {tri_count})"
    );

    let uv_res = client.call_tool_json(
        "unwrap_and_pack_uvs",
        json!({
            "mode": "smart",
            "angle_limit_deg": 66.0,
            "margin": 0.02
        }),
    );
    assert_eq!(
        uv_res["face_count"].as_u64(),
        Some(tri_count),
        "unwrap_and_pack_uvs >4096 faces unexpected face_count: {uv_res}"
    );
    assert_eq!(uv_res["uv_report"]["overlap_count"], json!(0), "{uv_res}");
    assert_eq!(
        uv_res["uv_report"]["out_of_tile_count"],
        json!(0),
        "{uv_res}"
    );

    // Rig, animate, morph, and synthesize 4 embedded PBR maps onto the >4,096-face hero.
    let rig_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "auto_rig",
            "preset": "biped"
        }),
    );
    assert_eq!(rig_res["status"], json!("ok"), "{rig_res}");

    let clip_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.65
        }),
    );
    assert_eq!(clip_res["status"], json!("ok"), "{clip_res}");

    let morph_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_morph_target",
            "morph_name": "smile",
            "morph_preset": "smile",
            "strength": 0.75
        }),
    );
    assert_eq!(morph_res["status"], json!("ok"), "{morph_res}");

    let synth_res = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "painted_metal",
            "material_name": "hero_armor",
            "resolution": 64,
            "ao_samples": 4,
            "embed_in_session": true
        }),
    );
    assert_eq!(synth_res["status"], json!("ok"), "{synth_res}");

    // 2. Fix #1 + Fix #2: Export skinned GLB at resolution=36 with all 4 PNGs embedded in bufferViews!
    let hero_glb = out_dir.join("hero_res36_skinned.glb");
    let exp_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": hero_glb.to_str().unwrap()
        }),
    );
    assert_eq!(exp_res["status"], json!("ok"), "{exp_res}");
    assert_eq!(exp_res["embedded_textures"], json!(4), "{exp_res}");
    let hero_doc = assert_glb_has_embedded_pngs(&hero_glb, 4);
    assert_eq!(hero_doc["skins"][0]["joints"].as_array().unwrap().len(), 13);
    assert_eq!(hero_doc["animations"].as_array().unwrap().len(), 1);

    // 3. Fix #1 + Fix #2: extract_garment_shell(thickness=0.008, replace=false) exports a TRUE
    //    skinned GLB (exported_skinned=true) WITH all 4 embedded textures!
    let tunic_glb = out_dir.join("tunic_skinned_embedded.glb");
    let garment_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "extract_garment_shell",
            "roles": ["$torso", "$pelvis"],
            "ease": 0.015,
            "thickness": 0.008,
            "auto_transfer_weights": true,
            "replace": false,
            "export_glb_path": tunic_glb.to_str().unwrap()
        }),
    );
    assert_eq!(garment_res["status"], json!("ok"), "{garment_res}");
    assert_eq!(
        garment_res["weights_transferred"],
        json!(true),
        "{garment_res}"
    );
    assert_eq!(
        garment_res["exported_skinned"],
        json!(true),
        "extract_garment_shell(thickness=0.008) must now export a true skinned GLB: {garment_res}"
    );
    assert_eq!(garment_res["embedded_textures"], json!(4), "{garment_res}");
    let tunic_doc = assert_glb_has_embedded_pngs(&tunic_glb, 4);
    assert_eq!(
        tunic_doc["skins"][0]["joints"].as_array().unwrap().len(),
        13
    );

    // 4. Fix #4: Build standalone helmet and attach rigidly via source_glb_path + export_glb_path!
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));

    let helmet_prim = client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "sphere",
            "radius": 0.14,
            "segments": 16,
            "rings": 10
        }),
    );
    assert!(
        helmet_prim["current_revision"].as_u64().unwrap_or(0) >= 1,
        "{helmet_prim}"
    );

    let move_helmet = client.call_tool_json(
        "transform_or_pattern",
        json!({
            "mode": "translate",
            "offset": [0.0, 0.0, 1.58]
        }),
    );
    assert!(
        move_helmet["current_revision"].as_u64().unwrap_or(0) >= 2,
        "{move_helmet}"
    );

    let helmet_uv = client.call_tool_json("unwrap_and_pack_uvs", json!({ "mode": "smart" }));
    assert!(
        helmet_uv["face_count"].as_u64().unwrap_or(0) > 0,
        "{helmet_uv}"
    );

    let helmet_mat = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "brushed_metal",
            "material_name": "helmet_steel",
            "resolution": 64,
            "ao_samples": 4,
            "embed_in_session": true
        }),
    );
    assert_eq!(helmet_mat["status"], json!("ok"), "{helmet_mat}");

    let helmet_glb = out_dir.join("helmet_rigid_head.glb");
    let attach_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "attach_rigid",
            "bone_name": "head",
            "source_glb_path": hero_glb.to_str().unwrap(),
            "export_glb_path": helmet_glb.to_str().unwrap()
        }),
    );
    assert_eq!(attach_res["status"], json!("ok"), "{attach_res}");
    assert_eq!(attach_res["bone_name"], json!("head"), "{attach_res}");
    assert_eq!(attach_res["bones"], json!(13), "{attach_res}");
    assert_eq!(attach_res["clips"], json!(1), "{attach_res}");
    assert_eq!(attach_res["embedded_textures"], json!(4), "{attach_res}");
    let helmet_doc = assert_glb_has_embedded_pngs(&helmet_glb, 4);
    assert_eq!(
        helmet_doc["skins"][0]["joints"].as_array().unwrap().len(),
        13
    );
    assert_eq!(helmet_doc["animations"].as_array().unwrap().len(), 1);

    // 5. Fix #3: Verify character_turnaround and expression_sheet look at +Y front via render_preview!
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let box_res = client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [0.55, 0.36, 1.8]
        }),
    );
    assert!(
        box_res["current_revision"].as_u64().unwrap_or(0) >= 1,
        "{box_res}"
    );
    client.call_tool_json(
        "transform_or_pattern",
        json!({ "mode": "translate", "offset": [0.0, 0.0, 0.9] }),
    );
    client.call_tool_json(
        "select_geometry",
        json!({
            "name": "front_y",
            "normal": [0.0, 1.0, 0.0],
            "min_dot": 0.99
        }),
    );
    client.call_tool_json(
        "select_geometry",
        json!({
            "name": "back_y",
            "normal": [0.0, -1.0, 0.0],
            "min_dot": 0.99
        }),
    );
    client.call_tool_json(
        "assign_material",
        json!({
            "target": "$front_y",
            "slot": 1,
            "name": "front_green",
            "base_color": [0.1, 0.9, 0.15, 1.0]
        }),
    );
    client.call_tool_json(
        "assign_material",
        json!({
            "target": "$back_y",
            "slot": 2,
            "name": "back_red",
            "base_color": [0.9, 0.12, 0.1, 1.0]
        }),
    );
    client.call_tool_json(
        "rig_and_skin",
        json!({ "action": "auto_rig", "preset": "biped" }),
    );

    let turn_png = out_dir.join("h2h6_turnaround.png");
    let turn_resp = client.call_tool(
        "render_preview",
        json!({
            "view": "character_turnaround",
            "shading": "material",
            "size": 256,
            "annotate": false,
            "aa": false,
            "ao": false,
            "path": turn_png.to_str().unwrap()
        }),
    );
    assert_ne!(turn_resp["isError"], true, "{turn_resp}");

    let expr_png = out_dir.join("h2h6_expression.png");
    let expr_resp = client.call_tool(
        "render_preview",
        json!({
            "view": "expression_sheet",
            "shading": "material",
            "size": 256,
            "annotate": false,
            "aa": false,
            "ao": false,
            "path": expr_png.to_str().unwrap()
        }),
    );
    assert_ne!(expr_resp["isError"], true, "{expr_resp}");

    let decode_png_rgba = |p: &std::path::Path| -> (usize, usize, Vec<u8>) {
        let raw = std::fs::read(p).expect("read PNG");
        let decoder = png::Decoder::new(std::io::Cursor::new(raw));
        let mut reader = decoder.read_info().expect("PNG header");
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).expect("PNG frame");
        buf.truncate(info.buffer_size());
        (info.width as usize, info.height as usize, buf)
    };
    let count_quad_gr = |rgba: &[u8], w: usize, x0: usize, y0: usize| -> (usize, usize) {
        let half = w / 2;
        let (mut g_cnt, mut r_cnt) = (0usize, 0usize);
        for y in (y0 + 22)..(y0 + half - 4) {
            for x in (x0 + 4)..(x0 + half - 4) {
                let i = (y * w + x) * 4;
                let (r, g, b) = (
                    i32::from(rgba[i]),
                    i32::from(rgba[i + 1]),
                    i32::from(rgba[i + 2]),
                );
                if g >= 130 && g - r >= 45 && g - b >= 45 {
                    g_cnt += 1;
                }
                if r >= 130 && r - g >= 45 && r - b >= 45 {
                    r_cnt += 1;
                }
            }
        }
        (g_cnt, r_cnt)
    };

    let (tw, _, t_rgba) = decode_png_rgba(&turn_png);
    let (fg, fr) = count_quad_gr(&t_rgba, tw, 0, 0);
    let (bg, br) = count_quad_gr(&t_rgba, tw, 0, tw / 2);
    let (hg, hr) = count_quad_gr(&t_rgba, tw, tw / 2, tw / 2);
    assert!(
        fg > 200 && fr == 0,
        "turnaround FRONT should face +Y green: g={fg}, r={fr}"
    );
    assert!(
        br > 200 && bg == 0,
        "turnaround BACK should face -Y red: g={bg}, r={br}"
    );
    assert!(
        hg > 100 && hr == 0,
        "turnaround 3/4 HEAD should face +Y green: g={hg}, r={hr}"
    );

    let (ew, _, e_rgba) = decode_png_rgba(&expr_png);
    let (ng, nr) = count_quad_gr(&e_rgba, ew, 0, 0);
    assert!(
        ng > 100 && nr == 0,
        "expression_sheet NEUTRAL should face +Y green: g={ng}, r={nr}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase32_character_paint_hero_biped_and_non_invalidating_edits() {
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("mcp-phase32-character-paint-hero-biped");
    let png_magic = [0x89u8, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

    // 1. Verify strictly 50 MCP tools advertised.
    let tools_res = client.request("tools/list", json!({}));
    let tools = tools_res["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(tools.len(), 53, "MCP tool count must remain strictly 53");

    // 2. Build heroic A-pose base with 22-bone hero_biped auto-rig and smooth organic default.
    let base_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "resolution": 24,
            "auto_rig": true,
            "auto_rig_preset": "hero_biped"
        }),
    );
    assert_eq!(base_res["status"], json!("ok"), "{base_res}");
    assert_eq!(base_res["bone_count"], json!(22), "{base_res}");
    assert_eq!(
        base_res["auto_rig_preset"],
        json!("hero_biped"),
        "{base_res}"
    );
    assert_eq!(base_res["auto_smooth_deg"], json!(60.0), "{base_res}");

    let sockets = base_res["sockets"].as_array().expect("sockets array");
    assert!(sockets.len() >= 6, "expected >= 6 sockets: {base_res}");
    let find_socket_bone = |name: &str| -> Option<String> {
        sockets
            .iter()
            .find(|s| s["name"].as_str() == Some(name))
            .and_then(|s| s["bone_name"].as_str())
            .map(str::to_owned)
    };
    assert_eq!(find_socket_bone("hand_r_grip").as_deref(), Some("hand_r"));
    assert_eq!(find_socket_bone("hand_l_grip").as_deref(), Some("hand_l"));
    assert_eq!(find_socket_bone("head_crown").as_deref(), Some("head"));
    assert_eq!(find_socket_bone("back_mount").as_deref(), Some("chest"));
    assert_eq!(find_socket_bone("chest_center").as_deref(), Some("chest"));
    assert_eq!(find_socket_bone("waist_belt").as_deref(), Some("root"));

    // 3. AFTER rigging: unwrap UVs, adjust auto-smooth, and paint multi-zone frontier_ranger PBR!
    //    All pure-attribute edits must preserve the active 22-bone rig without stale-revision errors.
    let uv_res = client.call_tool_json("unwrap_and_pack_uvs", json!({ "mode": "smart" }));
    assert_eq!(
        uv_res["rig_preserved"],
        json!(true),
        "unwrap_and_pack_uvs should preserve active rig: {uv_res}"
    );
    assert_eq!(uv_res["uv_report"]["overlap_count"], json!(0), "{uv_res}");

    let smooth_res = client.call_tool_json("set_auto_smooth", json!({ "angle_deg": 65.0 }));
    assert_eq!(
        smooth_res["rig_preserved"],
        json!(true),
        "set_auto_smooth should preserve active rig: {smooth_res}"
    );

    let paint_res = client.call_tool_json(
        "synthesize_material",
        json!({
            "character_preset": "frontier_ranger",
            "resolution": 128,
            "embed_in_session": true
        }),
    );
    assert_eq!(paint_res["status"], json!("ok"), "{paint_res}");
    assert_eq!(
        paint_res["character_preset"],
        json!("frontier_ranger"),
        "{paint_res}"
    );
    assert_eq!(paint_res["resolution"], json!(128), "{paint_res}");
    assert_eq!(paint_res["rig_preserved"], json!(true), "{paint_res}");
    assert_eq!(
        paint_res["facial_features_painted"],
        json!(true),
        "{paint_res}"
    );
    assert_eq!(paint_res["embedded_textures"], json!(4), "{paint_res}");
    assert!(
        paint_res["zones_painted"].as_u64().unwrap_or(0) >= 3,
        "expected multi-zone character painting: {paint_res}"
    );
    assert!(
        paint_res["coverage_ratio"].as_f64().unwrap_or(0.0) > 0.1,
        "expected non-trivial UV coverage_ratio: {paint_res}"
    );

    let inspect_res = client.call_tool_json("rig_and_skin", json!({ "action": "inspect" }));
    assert_eq!(
        inspect_res["valid_for_current_revision"],
        json!(true),
        "rig must remain valid after UV, auto-smooth, and material paint: {inspect_res}"
    );
    assert_eq!(inspect_res["bone_count"], json!(22), "{inspect_res}");

    // 4. Add procedural walk_cycle clip, smile morph target, and fit 22-capsule ragdoll.
    let clip_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.65
        }),
    );
    assert_eq!(clip_res["status"], json!("ok"), "{clip_res}");

    let morph_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_morph_target",
            "morph_name": "smile",
            "morph_preset": "smile",
            "strength": 0.75
        }),
    );
    assert_eq!(morph_res["status"], json!("ok"), "{morph_res}");

    let ragdoll_res = client.call_tool_json("rig_and_skin", json!({ "action": "fit_ragdoll" }));
    assert_eq!(ragdoll_res["status"], json!("ok"), "{ragdoll_res}");
    assert_eq!(ragdoll_res["capsule_count"], json!(22), "{ragdoll_res}");

    // 5. Export skinned GLB and verify 22 joints + 4 embedded bufferView PNGs & 0 external URIs.
    let hero_glb = out_dir.join("phase32_frontier_ranger.glb");
    let glb_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": hero_glb.to_str().unwrap()
        }),
    );
    assert_eq!(glb_res["status"], json!("ok"), "{glb_res}");
    assert_eq!(glb_res["embedded_textures"], json!(4), "{glb_res}");
    assert!(hero_glb.exists(), "expected exported skinned GLB");

    let glb_bytes = std::fs::read(&hero_glb).expect("read exported hero GLB");
    assert!(glb_bytes.len() > 28 && &glb_bytes[0..4] == b"glTF");
    let json_len = u32::from_le_bytes(glb_bytes[12..16].try_into().unwrap()) as usize;
    let glb_doc: Value = serde_json::from_slice(&glb_bytes[20..20 + json_len]).expect("GLB JSON");
    let bin_hdr = 20 + json_len;
    let bin_len = u32::from_le_bytes(glb_bytes[bin_hdr..bin_hdr + 4].try_into().unwrap()) as usize;
    let bin = &glb_bytes[bin_hdr + 8..bin_hdr + 8 + bin_len];

    assert_eq!(
        glb_doc["skins"][0]["joints"].as_array().map(Vec::len),
        Some(22),
        "expected 22 joints in hero_biped GLB"
    );
    let images = glb_doc["images"].as_array().expect("GLB images");
    assert_eq!(images.len(), 4, "expected 4 embedded PNGs: {images:?}");
    let views = glb_doc["bufferViews"].as_array().expect("GLB bufferViews");
    for (i, img) in images.iter().enumerate() {
        assert!(
            img.get("uri").is_none(),
            "image[{i}] must have 0 external URIs: {img}"
        );
        assert_eq!(img["mimeType"], json!("image/png"), "{img}");
        let bv_idx = img["bufferView"].as_u64().expect("image bufferView") as usize;
        let bv = &views[bv_idx];
        let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = bv["byteLength"].as_u64().expect("byteLength") as usize;
        assert!(
            off + len <= bin.len() && len >= 8 && bin[off..off + 8] == png_magic,
            "image[{i}] bufferView must contain valid PNG bytes"
        );
    }

    // 6. Export extended streaming skinned MOLDPAK1 and verify flags==3, 22 capsules, >=6 sockets.
    let hero_pack = out_dir.join("phase32_frontier_ranger.moldpack");
    let pack_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_moldpack",
            "path": hero_pack.to_str().unwrap(),
            "asset_name": "frontier_ranger",
            "include_ragdoll": true,
            "include_sockets": true,
            "indexed": true
        }),
    );
    assert_eq!(pack_res["status"], json!("ok"), "{pack_res}");
    assert_eq!(pack_res["flags"], json!(3), "{pack_res}");
    assert_eq!(pack_res["bones"], json!(22), "{pack_res}");
    assert_eq!(pack_res["ragdoll_capsules"], json!(22), "{pack_res}");
    assert!(
        pack_res["sockets"].as_u64().unwrap_or(0) >= 6,
        "expected >= 6 sockets in moldpack: {pack_res}"
    );
    let pack_bytes = std::fs::read(&hero_pack).expect("read exported moldpack");
    let decoded =
        mesh_model::moldpack::MoldPack::from_bytes(&pack_bytes).expect("decode exported moldpack");
    assert_eq!(decoded.assets.len(), 1);
    let pack_skin = decoded.assets[0].skin.as_ref().expect("pack skin");
    assert_eq!(pack_skin.ragdoll_capsules.len(), 22);
    assert!(pack_skin.sockets.len() >= 6);

    // 7. Render material character_turnaround preview.
    let turn_png = out_dir.join("phase32_frontier_ranger_turnaround.png");
    let turn_resp = client.call_tool(
        "render_preview",
        json!({
            "view": "character_turnaround",
            "shading": "material",
            "size": 256,
            "path": turn_png.to_str().unwrap()
        }),
    );
    assert_ne!(
        turn_resp["isError"], true,
        "character_turnaround render_preview failed: {turn_resp}"
    );
    let turn_bytes = std::fs::read(&turn_png).expect("read turnaround PNG");
    assert!(turn_bytes.len() > 64 && turn_bytes.starts_with(&png_magic));
    let tw = u32::from_be_bytes(turn_bytes[16..20].try_into().unwrap());
    let th = u32::from_be_bytes(turn_bytes[20..24].try_into().unwrap());
    assert_eq!((tw, th), (256, 256));

    // 8. Quadruped base + timber_wolf multi-zone character painting.
    let quad_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "build_character_base",
            "archetype": "quadruped",
            "resolution": 22,
            "auto_rig": true
        }),
    );
    assert_eq!(quad_res["status"], json!("ok"), "{quad_res}");
    assert_eq!(quad_res["archetype"], json!("quadruped"), "{quad_res}");
    assert_eq!(quad_res["bone_count"], json!(6), "{quad_res}");
    assert_eq!(quad_res["auto_smooth_deg"], json!(60.0), "{quad_res}");

    let wolf_paint = client.call_tool_json(
        "synthesize_material",
        json!({
            "character_preset": "timber_wolf",
            "resolution": 128,
            "embed_in_session": true
        }),
    );
    assert_eq!(wolf_paint["status"], json!("ok"), "{wolf_paint}");
    assert_eq!(
        wolf_paint["character_preset"],
        json!("timber_wolf"),
        "{wolf_paint}"
    );
    assert_eq!(wolf_paint["embedded_textures"], json!(4), "{wolf_paint}");
    assert_eq!(
        wolf_paint["facial_features_painted"],
        json!(true),
        "{wolf_paint}"
    );
    assert_eq!(wolf_paint["rig_preserved"], json!(true), "{wolf_paint}");
    assert!(
        wolf_paint["zones_painted"].as_u64().unwrap_or(0) >= 1,
        "expected timber_wolf painted zones: {wolf_paint}"
    );
    assert!(
        wolf_paint["coverage_ratio"].as_f64().unwrap_or(0.0) > 0.1,
        "{wolf_paint}"
    );
    let wolf_inspect = client.call_tool_json("rig_and_skin", json!({ "action": "inspect" }));
    assert_eq!(
        wolf_inspect["valid_for_current_revision"],
        json!(true),
        "{wolf_inspect}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase33_quad_retopo_compose_character_and_spring_chain_bake() {
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("mcp-phase33-quad-retopo-compose-spring");

    // 1. Verify strictly 50 MCP tools advertised.
    let tools_res = client.request("tools/list", json!({}));
    let tools = tools_res["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(tools.len(), 53, "MCP tool count must remain strictly 53");

    // 2. Build Heroic A-pose base with 22-bone hero_biped auto-rig.
    let base_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "resolution": 22,
            "auto_rig": true,
            "auto_rig_preset": "hero_biped"
        }),
    );
    assert_eq!(base_res["status"], json!("ok"), "{base_res}");
    assert_eq!(base_res["bone_count"], json!(22), "{base_res}");

    // 3. Convert to quad-dominant organic topology with automatic skin weight retransfer.
    let retopo_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "quad_retopo"
        }),
    );
    assert_eq!(retopo_res["status"], json!("ok"), "{retopo_res}");
    assert!(
        retopo_res["quad_ratio"].as_f64().unwrap_or(0.0) > 0.35,
        "expected quad_ratio > 0.35: {retopo_res}"
    );
    assert!(
        retopo_res["quad_count"].as_u64().unwrap_or(0) > 100,
        "expected quad_count > 100: {retopo_res}"
    );
    assert_eq!(
        retopo_res["weights_retransferred"],
        json!(true),
        "{retopo_res}"
    );
    assert_eq!(retopo_res["bones"], json!(22), "{retopo_res}");

    // 4. Paint multi-zone frontier_ranger PBR material (preserving the 22-bone rig).
    let paint_res = client.call_tool_json(
        "synthesize_material",
        json!({
            "character_preset": "frontier_ranger",
            "resolution": 128,
            "embed_in_session": true
        }),
    );
    assert_eq!(paint_res["status"], json!("ok"), "{paint_res}");
    assert_eq!(paint_res["rig_preserved"], json!(true), "{paint_res}");

    // 5. Author walk_cycle clip, smile morph target, and bake secondary spring chain clip.
    let clip_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2,
            "amplitude": 0.65
        }),
    );
    assert_eq!(clip_res["status"], json!("ok"), "{clip_res}");

    let morph_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_morph_target",
            "morph_name": "smile",
            "morph_preset": "smile",
            "strength": 0.75
        }),
    );
    assert_eq!(morph_res["status"], json!("ok"), "{morph_res}");

    let spring_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "bake_spring_chain",
            "clip_name": "walk_cycle",
            "bone_names": ["arm_l", "forearm_l", "hand_l"],
            "wind": [2.0, 0.0, 0.0],
            "output_clip_name": "walk_spring"
        }),
    );
    assert_eq!(spring_res["status"], json!("ok"), "{spring_res}");
    assert_eq!(
        spring_res["clip_name"],
        json!("walk_spring"),
        "{spring_res}"
    );
    assert_eq!(
        spring_res["source_clip_name"],
        json!("walk_cycle"),
        "{spring_res}"
    );
    assert_eq!(spring_res["total_clips"], json!(2), "{spring_res}");
    assert!(
        spring_res["keyframes"].as_u64().unwrap_or(0) > 0,
        "expected keyframes > 0: {spring_res}"
    );

    // 6. Export rigged hero_body.glb.
    let hero_body_glb = out_dir.join("hero_body.glb");
    let body_export = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": hero_body_glb.to_str().unwrap()
        }),
    );
    assert_eq!(body_export["status"], json!("ok"), "{body_export}");
    assert!(hero_body_glb.exists(), "hero_body.glb must exist");

    // 7. Extract skinned tunic.glb from remapped anatomical face roles without replacing body.
    let tunic_glb = out_dir.join("tunic.glb");
    let tunic_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "extract_garment_shell",
            "roles": ["$torso", "$pelvis"],
            "replace": false,
            "export_glb_path": tunic_glb.to_str().unwrap()
        }),
    );
    assert_eq!(tunic_res["status"], json!("ok"), "{tunic_res}");
    assert_eq!(tunic_res["weights_transferred"], json!(true), "{tunic_res}");
    assert_eq!(tunic_res["exported_skinned"], json!(true), "{tunic_res}");
    assert!(tunic_glb.exists(), "tunic.glb must exist");

    // 8. Generate surface-snapped alpha_cards hair and export hair.glb.
    let hair_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_hair",
            "hair_style": "swept_back",
            "geometry_mode": "alpha_cards",
            "snap_to_active": true,
            "replace": true,
            "texture_resolution": 64
        }),
    );
    assert_eq!(hair_res["status"], json!("ok"), "{hair_res}");
    assert_eq!(hair_res["is_alpha_masked"], json!(true), "{hair_res}");
    let hair_glb = out_dir.join("hair.glb");
    let hair_export = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": hair_glb.to_str().unwrap(),
            "asset_name": "hair"
        }),
    );
    assert!(hair_glb.exists(), "hair.glb must exist: {hair_export}");

    // 9. Build brushed_metal helmet.glb.
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_primitive",
        json!({
            "kind": "box",
            "size": [0.24, 0.24, 0.20]
        }),
    );
    client.call_tool_json(
        "transform_or_pattern",
        json!({
            "mode": "translate",
            "offset": [0.0, 0.0, 1.62]
        }),
    );
    client.call_tool_json("unwrap_and_pack_uvs", json!({ "mode": "smart" }));
    let helmet_mat = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "brushed_metal",
            "resolution": 64,
            "ao_samples": 4,
            "embed_in_session": true
        }),
    );
    assert_eq!(helmet_mat["status"], json!("ok"), "{helmet_mat}");
    let helmet_glb = out_dir.join("helmet.glb");
    let helmet_export = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": helmet_glb.to_str().unwrap(),
            "asset_name": "helmet"
        }),
    );
    assert!(
        helmet_glb.exists(),
        "helmet.glb must exist: {helmet_export}"
    );

    // 10. Compose unified multi-material skinned character into GLB + indexed MOLDPAK1.
    let dressed_glb = out_dir.join("dressed_hero.glb");
    let dressed_pack = out_dir.join("dressed_hero.moldpack");
    let compose_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "compose_character",
            "body_glb_path": hero_body_glb.to_str().unwrap(),
            "attachments": [
                {
                    "name": "tunic",
                    "glb_path": tunic_glb.to_str().unwrap()
                },
                {
                    "name": "helmet",
                    "glb_path": helmet_glb.to_str().unwrap(),
                    "rigid_bone_name": "head"
                },
                {
                    "name": "hair",
                    "glb_path": hair_glb.to_str().unwrap(),
                    "rigid_bone_name": "head",
                    "allow_self_intersections": true
                }
            ],
            "atlas_opaque_materials": true,
            "atlas_resolution": 256,
            "export_glb_path": dressed_glb.to_str().unwrap(),
            "export_moldpack_path": dressed_pack.to_str().unwrap()
        }),
    );
    assert_eq!(compose_res["status"], json!("ok"), "{compose_res}");
    assert_eq!(compose_res["part_count"], json!(4), "{compose_res}");
    assert_eq!(compose_res["draw_calls"], json!(2), "{compose_res}");
    assert_eq!(compose_res["opaque_slots"], json!(1), "{compose_res}");
    assert_eq!(compose_res["alpha_mask_slots"], json!(1), "{compose_res}");
    assert_eq!(compose_res["bones"], json!(22), "{compose_res}");
    assert_eq!(compose_res["clips"], json!(2), "{compose_res}");
    assert_eq!(compose_res["morph_targets"], json!(1), "{compose_res}");
    assert_eq!(compose_res["moldpack_flags"], json!(3), "{compose_res}");
    assert!(
        compose_res["glb_bytes"].as_u64().unwrap_or(0) > 0,
        "{compose_res}"
    );
    assert!(
        compose_res["moldpack_bytes"].as_u64().unwrap_or(0) > 0,
        "{compose_res}"
    );

    // 11. Verify exported dressed_hero.glb & dressed_hero.moldpack decode cleanly.
    let glb_bytes = std::fs::read(&dressed_glb).expect("read dressed_hero.glb");
    let glb_summary =
        mesh_model::character_skin::verify_skinned_glb(&glb_bytes).expect("verify dressed GLB");
    assert_eq!(glb_summary.joint_count, 22);
    assert_eq!(glb_summary.primitive_count, 2);
    assert_eq!(glb_summary.animation_count, 2);

    let pack_bytes = std::fs::read(&dressed_pack).expect("read dressed_hero.moldpack");
    let pack_index =
        mesh_model::moldpack::MoldPack::inspect_index(&pack_bytes).expect("inspect index");
    assert_eq!(pack_index.header.flags, 3);
    let decoded_pack =
        mesh_model::moldpack::MoldPack::from_bytes(&pack_bytes).expect("decode dressed moldpack");
    assert_eq!(decoded_pack.assets.len(), 1);
    let pack_skin = decoded_pack.assets[0].skin.as_ref().expect("composed skin");
    assert_eq!(pack_skin.bones.len(), 22);
    assert_eq!(pack_skin.clips.len(), 2);
    assert_eq!(pack_skin.morph_targets.len(), 1);
    assert!(!pack_skin.ragdoll_capsules.is_empty());

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_transactional_game_assets_undo_discard_and_geombin_v3_roundtrip() {
    let mut client = McpClient::spawn();
    let _ = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "wave2-transactional-test", "version": "0.1.0" }
        }),
    );
    client.send_notification("notifications/initialized", json!({}));

    let out_dir = temp_dir("wave2_transactional_assets");
    std::fs::create_dir_all(&out_dir).expect("create temp dir");

    // 1. Build rigged character base via new character_sculpt tool.
    let base = client.call_tool_json(
        "character_sculpt",
        json!({
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "resolution": 16,
            "auto_rig": true
        }),
    );
    assert_eq!(base["status"], json!("ok"), "{base}");

    // 2. Populate all transactional game-asset sidecar state:
    //    UVs, material, embedded procedural textures, LODs, collider, socket, ragdoll, clip, morph.
    let uv = client.call_tool_json("unwrap_and_pack_uvs", json!({ "mode": "smart" }));
    assert!(uv["current_revision"].is_u64(), "{uv}");

    let mat = client.call_tool_json(
        "assign_material",
        json!({
            "slot": 0,
            "name": "hero_armor",
            "base_color": [0.75, 0.25, 0.18, 1.0],
            "metallic": 0.6,
            "roughness": 0.35
        }),
    );
    assert_eq!(mat["slot"], json!(0), "{mat}");

    let synth = client.call_tool_json(
        "synthesize_material",
        json!({
            "preset": "brushed_metal",
            "slot": 0,
            "resolution": 64,
            "ao_samples": 4,
            "embed_in_session": true
        }),
    );
    assert_eq!(synth["status"], json!("ok"), "{synth}");

    let lods = client.call_tool_json(
        "generate_lods",
        json!({
            "ratios": [0.5]
        }),
    );
    assert_eq!(lods["lods"].as_array().map(Vec::len), Some(1), "{lods}");

    let coll = client.call_tool_json(
        "build_collision_hull",
        json!({
            "mode": "convex_hull"
        }),
    );
    assert!(coll["collider_count"].as_u64().unwrap_or(0) >= 1, "{coll}");

    let sock1 = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_socket",
            "socket_name": "weapon_r",
            "bone_name": "forearm_r",
            "world_position": [0.46, 0.02, 0.98]
        }),
    );
    assert_eq!(sock1["status"], json!("ok"), "{sock1}");

    let ragdoll = client.call_tool_json("rig_and_skin", json!({ "action": "fit_ragdoll" }));
    assert_eq!(ragdoll["status"], json!("ok"), "{ragdoll}");
    let expected_capsules = ragdoll["capsule_count"].as_u64().unwrap_or(0);
    assert!(expected_capsules > 0, "{ragdoll}");

    let clip = client.call_tool_json(
        "animate_character",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.2
        }),
    );
    assert_eq!(clip["status"], json!("ok"), "{clip}");

    let morph = client.call_tool_json(
        "morph_character",
        json!({
            "action": "add_morph_target",
            "morph_name": "inflate_puff",
            "morph_preset": "inflate",
            "strength": 0.25
        }),
    );
    assert_eq!(morph["status"], json!("ok"), "{morph}");

    let before_inspect = client.call_tool_json("rig_and_skin", json!({ "action": "inspect_rig" }));
    assert_eq!(before_inspect["has_rig"], json!(true), "{before_inspect}");
    assert_eq!(
        before_inspect["valid_for_current_revision"],
        json!(true),
        "{before_inspect}"
    );
    let base_socket_count = before_inspect["socket_count"].as_u64().unwrap_or(0);
    assert!(
        base_socket_count >= 1,
        "expected weapon_r socket (plus any default sockets): {before_inspect}"
    );
    assert_eq!(
        before_inspect["ragdoll_capsule_count"],
        json!(expected_capsules),
        "{before_inspect}"
    );
    assert_eq!(before_inspect["clip_count"], json!(1), "{before_inspect}");
    assert_eq!(
        before_inspect["morph_target_count"],
        json!(1),
        "{before_inspect}"
    );

    // 3. Undo/Redo must atomically revert and restore transactional sidecar edits!
    let sock2 = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_socket",
            "socket_name": "shield_l",
            "bone_name": "forearm_l",
            "world_position": [-0.46, 0.02, 0.98]
        }),
    );
    assert_eq!(sock2["status"], json!("ok"), "{sock2}");
    let after_sock2 = client.call_tool_json("rig_and_skin", json!({ "action": "inspect_rig" }));
    assert_eq!(
        after_sock2["socket_count"],
        json!(base_socket_count + 1),
        "{after_sock2}"
    );

    let _undone = client.call_tool_json("undo_redo", json!({ "action": "undo" }));
    let after_undo = client.call_tool_json("rig_and_skin", json!({ "action": "inspect_rig" }));
    assert_eq!(
        after_undo["socket_count"],
        json!(base_socket_count),
        "undo must revert socket sidecar: {after_undo}"
    );
    assert_eq!(
        after_undo["valid_for_current_revision"],
        json!(true),
        "character_skin must stay valid after undo: {after_undo}"
    );

    let _redone = client.call_tool_json("undo_redo", json!({ "action": "redo" }));
    let after_redo = client.call_tool_json("rig_and_skin", json!({ "action": "inspect_rig" }));
    assert_eq!(
        after_redo["socket_count"],
        json!(base_socket_count + 1),
        "redo must restore socket sidecar: {after_redo}"
    );
    assert_eq!(
        after_redo["valid_for_current_revision"],
        json!(true),
        "character_skin must stay valid after redo: {after_redo}"
    );

    // 4. prepare_edit + discard_edit must NOT leak sidecar mutations into published session!
    let prep = client.call_tool_json(
        "prepare_edit",
        json!({
            "commands": [
                {
                    "command": "set_game_assets",
                    "state": {}
                }
            ]
        }),
    );
    let token = prep["token"]
        .as_str()
        .expect("prepare_edit token")
        .to_owned();
    let _discarded = client.call_tool_json("discard_edit", json!({ "token": token }));
    let after_discard = client.call_tool_json("rig_and_skin", json!({ "action": "inspect_rig" }));
    assert_eq!(
        after_discard["socket_count"],
        json!(base_socket_count + 1),
        "discard_edit must preserve published sockets: {after_discard}"
    );
    assert_eq!(
        after_discard["ragdoll_capsule_count"],
        json!(expected_capsules),
        "discard_edit must preserve published ragdoll: {after_discard}"
    );
    assert_eq!(
        after_discard["clip_count"],
        json!(1),
        "discard_edit must preserve published clips: {after_discard}"
    );

    // 5. GEOMBIN1 v3 save_binary -> session reset -> load_binary must preserve ALL 9 sidecar fields!
    let gbin_path = out_dir.join("hero_full_v3.gbin");
    let saved = client.call_tool_json(
        "export_mesh",
        json!({
            "action": "save_binary",
            "path": gbin_path.to_str().unwrap()
        }),
    );
    assert_eq!(saved["encoding"], json!("binary_v3"), "{saved}");
    assert_eq!(saved["format_version"], json!(3), "{saved}");

    let _cleared = client.call_tool_json("rig_and_skin", json!({ "action": "clear" }));
    let empty_inspect = client.call_tool_json("rig_and_skin", json!({ "action": "inspect_rig" }));
    assert_eq!(empty_inspect["has_rig"], json!(false), "{empty_inspect}");

    // Also load in a brand-new MCP server process to prove zero residual in-memory state.
    let mut cold_client = McpClient::spawn();
    let _ = cold_client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "wave2-transactional-cold-load", "version": "0.1.0" }
        }),
    );
    cold_client.send_notification("notifications/initialized", json!({}));

    let loaded = cold_client.call_tool_json(
        "export_mesh",
        json!({
            "action": "load_binary",
            "path": gbin_path.to_str().unwrap(),
            "detail": "compact"
        }),
    );
    assert!(loaded["revision"].is_u64(), "{loaded}");

    let restored = cold_client.call_tool_json("rig_and_skin", json!({ "action": "inspect_rig" }));
    assert_eq!(restored["has_rig"], json!(true), "{restored}");
    assert_eq!(
        restored["valid_for_current_revision"],
        json!(true),
        "reloaded GEOMBIN1 v3 rig must be valid for current revision: {restored}"
    );
    assert_eq!(
        restored["bone_count"], before_inspect["bone_count"],
        "{restored}"
    );
    assert_eq!(
        restored["socket_count"],
        json!(base_socket_count + 1),
        "{restored}"
    );
    assert_eq!(
        restored["ragdoll_capsule_count"],
        json!(expected_capsules),
        "{restored}"
    );
    assert_eq!(restored["clip_count"], json!(1), "{restored}");
    assert_eq!(restored["morph_target_count"], json!(1), "{restored}");

    // Verify LODs, colliders, materials, and embedded textures survived GEOMBIN1 v3 reload via GLB export.
    let reloaded_glb = out_dir.join("reloaded_hero.glb");
    let glb_res = cold_client.call_tool_json(
        "export_mesh",
        json!({
            "action": "export_glb",
            "path": reloaded_glb.to_str().unwrap(),
            "include_lods": true,
            "include_colliders": true
        }),
    );
    assert!(reloaded_glb.exists(), "{glb_res}");
    assert!(
        glb_res["byte_length"].as_u64().unwrap_or(0) > 0,
        "reloaded GLB must be non-empty: {glb_res}"
    );
    assert_eq!(glb_res["material_count"], json!(1), "{glb_res}");
    assert_eq!(glb_res["embedded_textures"], json!(4), "{glb_res}");
    assert_eq!(glb_res["lod_count"], json!(2), "{glb_res}");
    assert_eq!(glb_res["collider_count"], json!(1), "{glb_res}");

    let (cold_status, cold_stderr) = cold_client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        cold_status.code(),
        Some(0),
        "expected clean exit code 0 for cold client; stderr={cold_stderr}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_character_split_tools_and_legacy_rig_and_skin_compat() {
    let mut client = McpClient::spawn();
    let _ = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "wave2-split-tools-test", "version": "0.1.0" }
        }),
    );
    client.send_notification("notifications/initialized", json!({}));

    // 1. Verify all 4 focused character tools are advertised and rig_and_skin schema is compact.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(tools.len(), 53, "expected 53 MCP tools");

    let mut by_name = std::collections::BTreeMap::new();
    for tool in tools {
        by_name.insert(tool["name"].as_str().unwrap().to_owned(), tool);
    }
    for name in [
        "character_sculpt",
        "rig_and_skin",
        "animate_character",
        "morph_character",
    ] {
        assert!(by_name.contains_key(name), "missing split tool {name}");
    }
    let rig_actions = by_name["rig_and_skin"]["inputSchema"]["properties"]["action"]["enum"]
        .as_array()
        .expect("rig_and_skin action enum");
    assert_eq!(
        rig_actions.len(),
        11,
        "rig_and_skin should advertise 11 focused rigging actions (not 26)"
    );
    let rig_schema_bytes = serde_json::to_string(by_name["rig_and_skin"])
        .unwrap()
        .len();
    assert!(
        rig_schema_bytes < 10_000,
        "rig_and_skin tool definition should stay lean (<10 KB), got {rig_schema_bytes} bytes"
    );

    // 2. Drive the full character workflow through the 4 focused tools directly.
    let sculpt = client.call_tool_json(
        "character_sculpt",
        json!({
            "action": "build_character_base",
            "archetype": "stylized",
            "pose": "a_pose",
            "resolution": 16,
            "auto_rig": true
        }),
    );
    assert_eq!(sculpt["status"], json!("ok"), "{sculpt}");

    let inspect = client.call_tool_json("rig_and_skin", json!({ "action": "inspect_rig" }));
    assert_eq!(inspect["has_rig"], json!(true), "{inspect}");

    let anim = client.call_tool_json(
        "animate_character",
        json!({
            "action": "add_procedural_clip",
            "anim_preset": "walk_cycle",
            "duration": 1.0
        }),
    );
    assert_eq!(anim["status"], json!("ok"), "{anim}");

    let pose = client.call_tool_json(
        "animate_character",
        json!({
            "action": "test_pose",
            "clip_name": "walk_cycle",
            "time": 0.25
        }),
    );
    assert_eq!(pose["status"], json!("ok"), "{pose}");

    let morph_l = client.call_tool_json(
        "morph_character",
        json!({
            "action": "add_morph_target",
            "morph_name": "smile_l",
            "morph_preset": "inflate",
            "strength": 0.2
        }),
    );
    assert_eq!(morph_l["status"], json!("ok"), "{morph_l}");

    let morph_r = client.call_tool_json(
        "morph_character",
        json!({
            "action": "mirror_morph",
            "source_morph_name": "smile_l",
            "morph_name": "smile_r"
        }),
    );
    assert_eq!(morph_r["status"], json!("ok"), "{morph_r}");

    let tested_morph = client.call_tool_json(
        "morph_character",
        json!({
            "action": "test_morph",
            "morph_weights": {
                "smile_l": 0.5,
                "smile_r": 0.5
            }
        }),
    );
    assert_eq!(tested_morph["status"], json!("ok"), "{tested_morph}");
    assert_eq!(
        tested_morph["action"],
        json!("test_morph"),
        "{tested_morph}"
    );

    // 3. Verify backward-compatible dispatch via legacy rig_and_skin tool name.
    let legacy_clip = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_procedural_clip",
            "clip_name": "legacy_idle",
            "anim_preset": "idle_breathe",
            "duration": 1.5
        }),
    );
    assert_eq!(legacy_clip["status"], json!("ok"), "{legacy_clip}");

    let legacy_morph = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_morph_target",
            "morph_name": "legacy_puff",
            "morph_preset": "inflate",
            "strength": 0.15
        }),
    );
    assert_eq!(legacy_morph["status"], json!("ok"), "{legacy_morph}");

    let legacy_inspect = client.call_tool_json("rig_and_skin", json!({ "action": "inspect" }));
    assert_eq!(legacy_inspect["clip_count"], json!(2), "{legacy_inspect}");
    assert_eq!(
        legacy_inspect["morph_target_count"],
        json!(3),
        "{legacy_inspect}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
}

#[test]
fn mcp_render_preview_custom_camera_focus_role_and_debug_overlays() {
    let png_magic: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    let decode_rgba = |bytes: &[u8]| -> (u32, u32, Vec<u8>) {
        assert!(bytes.len() > 64 && bytes.starts_with(&png_magic));
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        let mut reader = decoder.read_info().expect("valid png header");
        let mut buf = vec![0u8; reader.output_buffer_size().expect("png buffer size")];
        let info = reader.next_frame(&mut buf).expect("valid png frame");
        buf.truncate(info.buffer_size());
        (info.width, info.height, buf)
    };
    let diff_pixels = |a: &[u8], b: &[u8]| -> usize {
        assert_eq!(a.len(), b.len());
        a.as_chunks::<4>()
            .0
            .iter()
            .zip(b.as_chunks::<4>().0.iter())
            .filter(|(pa, pb)| {
                pa[0].abs_diff(pb[0]) > 4 || pa[1].abs_diff(pb[1]) > 4 || pa[2].abs_diff(pb[2]) > 4
            })
            .count()
    };

    let mut client = McpClient::spawn();
    let out_dir = temp_dir("mcp-render-camera-overlays");

    // 0. Verify render_preview schema advertises all 6 new parameters.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools/list array");
    let rp = tools
        .iter()
        .find(|t| t["name"] == "render_preview")
        .expect("render_preview tool definition");
    let props = rp["inputSchema"]["properties"]
        .as_object()
        .expect("render_preview properties");
    for key in [
        "camera_eye",
        "camera_target",
        "focus_role",
        "show_bones",
        "show_colliders",
        "show_sockets",
    ] {
        assert!(
            props.contains_key(key),
            "render_preview schema missing parameter {key}"
        );
    }

    // 1. Author an asymmetric box with an inset+extruded pocket so $top/$cap differs from full bounds.
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [4.0, 2.0, 2.0] }),
    );
    client.call_tool_json("inset_faces", json!({ "target": "$top", "distance": 0.55 }));
    client.call_tool_json(
        "extrude_faces",
        json!({ "target": "$cap", "distance": -0.6 }),
    );

    let base_path = out_dir.join("base.png");
    let base_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "path": base_path.to_str().unwrap()
        }),
    );
    assert_ne!(base_resp["isError"], true, "{base_resp}");
    let (_, _, base_rgba) = decode_rgba(&std::fs::read(&base_path).unwrap());

    // 2. Custom camera_eye + camera_target (perspective).
    let custom_cam_path = out_dir.join("custom_cam.png");
    let custom_cam_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "perspective": true,
            "camera_eye": [-3.0, 2.5, 3.2],
            "camera_target": [0.5, 0.0, 0.3],
            "path": custom_cam_path.to_str().unwrap()
        }),
    );
    assert_ne!(custom_cam_resp["isError"], true, "{custom_cam_resp}");
    let (_, _, custom_cam_rgba) = decode_rgba(&std::fs::read(&custom_cam_path).unwrap());
    assert!(
        diff_pixels(&base_rgba, &custom_cam_rgba) > 400,
        "expected camera_eye+camera_target to visibly change MCP render_preview"
    );

    // 3. focus_role zooming tightly into "$cap".
    let focus_path = out_dir.join("focus_cap.png");
    let focus_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "focus_role": "$cap",
            "path": focus_path.to_str().unwrap()
        }),
    );
    assert_ne!(focus_resp["isError"], true, "{focus_resp}");
    let (_, _, focus_rgba) = decode_rgba(&std::fs::read(&focus_path).unwrap());
    assert!(
        diff_pixels(&base_rgba, &focus_rgba) > 300,
        "expected focus_role='$cap' to visibly zoom into local feature"
    );

    // Coincident camera_eye and camera_target must return an MCP tool error.
    let bad_cam = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "size": 128,
            "camera_eye": [1.0, 1.0, 1.0],
            "camera_target": [1.0, 1.0, 1.0]
        }),
    );
    assert_eq!(bad_cam["isError"], true, "{bad_cam}");

    // 4. Build a rigged character with collider + ragdoll + socket and verify 3D debug overlays.
    let base_char = client.call_tool_json(
        "character_sculpt",
        json!({
            "action": "build_character_base",
            "archetype": "stylized",
            "resolution": 16
        }),
    );
    assert_eq!(base_char["status"], json!("ok"), "{base_char}");
    let rigged = client.call_tool_json(
        "rig_and_skin",
        json!({ "action": "auto_rig", "preset": "biped" }),
    );
    assert_eq!(rigged["status"], json!("ok"), "{rigged}");
    let ragdoll = client.call_tool_json("rig_and_skin", json!({ "action": "fit_ragdoll" }));
    assert_eq!(ragdoll["status"], json!("ok"), "{ragdoll}");
    let socket = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "add_socket",
            "socket_name": "weapon_r",
            "bone_name": "forearm_r",
            "world_position": [0.46, 0.02, 0.98]
        }),
    );
    assert_eq!(socket["status"], json!("ok"), "{socket}");
    let col = client.call_tool_json(
        "build_collision_hull",
        json!({ "mode": "convex_hull", "name_prefix": "hero_col" }),
    );
    assert_ne!(col["isError"], true, "{col}");

    let char_base_path = out_dir.join("char_base.png");
    let char_base_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "path": char_base_path.to_str().unwrap()
        }),
    );
    assert_ne!(char_base_resp["isError"], true, "{char_base_resp}");
    let (_, _, char_base_rgba) = decode_rgba(&std::fs::read(&char_base_path).unwrap());

    let char_overlay_path = out_dir.join("char_overlays.png");
    let char_overlay_resp = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "view": "three_quarter",
            "size": 160,
            "annotate": false,
            "show_bones": true,
            "show_colliders": true,
            "show_sockets": true,
            "path": char_overlay_path.to_str().unwrap()
        }),
    );
    assert_ne!(char_overlay_resp["isError"], true, "{char_overlay_resp}");
    let (_, _, char_overlay_rgba) = decode_rgba(&std::fs::read(&char_overlay_path).unwrap());
    let overlay_diff = diff_pixels(&char_base_rgba, &char_overlay_rgba);
    assert!(
        overlay_diff > 200,
        "expected show_bones+show_colliders+show_sockets to visibly draw overlays, diff={overlay_diff}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
}

#[test]
fn mcp_tier12_voxel_remesh_vhacd_auto_clamp_bevel_and_lscm_uv1() {
    let mut client = McpClient::spawn();
    let _ = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "tier12-wireup-test", "version": "0.1.0" }
        }),
    );
    client.send_notification("notifications/initialized", json!({}));

    // 1. Build a 1x1x1 box and run bevel_edges with an intentionally oversized width (5.0)
    //    using auto_clamp=true -> clamps cleanly below 0.5 and stays watertight.
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [1.0, 1.0, 1.0] }),
    );
    let bevel = client.call_tool_json(
        "bevel_edges",
        json!({
            "width": 5.0,
            "segments": 1,
            "auto_clamp": true
        }),
    );
    assert_eq!(bevel["clamped"], json!(true), "{bevel}");
    assert!(
        bevel["applied_width"].as_f64().unwrap_or(5.0) < 0.5,
        "expected oversized bevel width to be auto-clamped < 0.5: {bevel}"
    );

    // 2. Unwrap UV0 with sparse LSCM (mode='lscm', channel=0), then generate independent
    //    lightmap UV1 (mode='lscm', channel=1) with 0 overlaps & 0 flips.
    let uv0 = client.call_tool_json(
        "unwrap_and_pack_uvs",
        json!({
            "mode": "lscm",
            "channel": 0,
            "auto_seam_dihedral_deg": 45.0,
            "margin": 0.01
        }),
    );
    assert_eq!(uv0["mode"], json!("lscm"), "{uv0}");
    assert_eq!(uv0["channel"], json!(0), "{uv0}");
    assert_eq!(uv0["uv_report"]["overlap_count"], json!(0), "{uv0}");
    assert_eq!(
        uv0["uv_report"]["flipped_triangle_count"],
        json!(0),
        "{uv0}"
    );

    let uv1 = client.call_tool_json(
        "unwrap_and_pack_uvs",
        json!({
            "mode": "lscm",
            "channel": 1,
            "auto_seam_dihedral_deg": 45.0,
            "margin": 0.02
        }),
    );
    assert_eq!(uv1["mode"], json!("lscm"), "{uv1}");
    assert_eq!(uv1["channel"], json!(1), "{uv1}");
    assert_eq!(uv1["uv_report"]["channel"], json!(1), "{uv1}");
    assert_eq!(uv1["uv_report"]["overlap_count"], json!(0), "{uv1}");
    assert_eq!(
        uv1["uv_report"]["flipped_triangle_count"],
        json!(0),
        "{uv1}"
    );

    // 3. Carve a concave doorway arch via Boolean difference and fit clipped-mesh VHACD colliders.
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [3.0, 0.8, 2.4] }),
    );
    client.call_tool_json(
        "boolean_op",
        json!({
            "operation": "difference",
            "tool": {
                "kind": "box",
                "size": [1.2, 1.4, 1.6],
                "center": [0.0, 0.0, -0.4]
            }
        }),
    );
    let vhacd = client.call_tool_json(
        "build_collision_hull",
        json!({
            "mode": "vhacd",
            "max_parts": 8,
            "max_concavity": 0.02,
            "resolution_splits": 8,
            "name_prefix": "arch"
        }),
    );
    assert_eq!(vhacd["mode"], json!("vhacd"), "{vhacd}");
    assert!(
        vhacd["collider_count"].as_u64().unwrap_or(0) >= 2,
        "concave doorway arch should decompose into >= 2 VHACD hulls: {vhacd}"
    );

    // 4. Voxel Mesh-to-SDF shrinkwrap remesh with inward shelling (shell_thickness > 0).
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "box", "size": [2.0, 2.0, 2.0] }),
    );
    let remeshed = client.call_tool_json(
        "remesh_mesh",
        json!({
            "mode": "voxel_shrinkwrap",
            "resolution": 24,
            "offset": 0.05,
            "shell_thickness": 0.25
        }),
    );
    assert_eq!(remeshed["status"], json!("ok"), "{remeshed}");
    assert_eq!(remeshed["mode"], json!("voxel_shrinkwrap"), "{remeshed}");
    assert!(
        remeshed["stats"]["output_triangles"].as_u64().unwrap_or(0) >= 100,
        "expected watertight voxel shell mesh: {remeshed}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
}

#[test]
fn mcp_wave_a_voxel_heat_material_graph_and_skinned_lods() {
    let mut client = McpClient::spawn();
    let init = client.request(
        "initialize",
        json!({
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": { "name": "wave-a-wireup", "version": "0.1.0" }
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-03-26");
    client.send_notification("notifications/initialized", json!({}));

    // 0. Tool surface stays cleanly pinned at 53 curated tools.
    let listed = client.request("tools/list", json!({}));
    let tools = listed["result"]["tools"]
        .as_array()
        .expect("tools/list array");
    assert_eq!(tools.len(), 53, "expected 53 MCP tools");

    // 1. Build a watertight stylized humanoid base and bind with volumetric geodesic voxel_heat!
    let base = client.call_tool_json(
        "character_sculpt",
        json!({
            "action": "build_character_base",
            "archetype": "stylized",
            "pose": "a_pose",
            "resolution": 16,
            "auto_rig": false
        }),
    );
    assert_eq!(base["status"], json!("ok"), "{base}");

    let rigged = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "auto_rig",
            "preset": "biped",
            "binding": "voxel_heat",
            "voxel_resolution": 20,
            "diffusion_iterations": 24
        }),
    );
    assert_eq!(rigged["status"], json!("ok"), "{rigged}");
    assert_eq!(rigged["binding"], json!("voxel_heat"), "{rigged}");
    assert_eq!(rigged["bone_count"], json!(13), "{rigged}");

    // 2. Verify FABRIK multi-bone IK on animate_character.
    let fabrik = client.call_tool_json(
        "animate_character",
        json!({
            "action": "solve_fabrik_ik",
            "positions": [
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
                [0.0, 0.0, 2.0],
                [0.0, 0.0, 3.0]
            ],
            "target": [1.5, 0.5, 1.8],
            "max_iters": 32,
            "tolerance": 0.005
        }),
    );
    assert_eq!(fabrik["status"], json!("ok"), "{fabrik}");
    assert_eq!(fabrik["reached"], json!(true), "{fabrik}");

    // 3. Evaluate a composable MaterialGraph DAG via synthesize_material while preserving the rig!
    let graph = mesh_model::game::worn_painted_armor_graph();
    let synth = client.call_tool_json(
        "synthesize_material",
        json!({
            "material_graph": serde_json::to_value(&graph).unwrap(),
            "material_name": "graph_armor",
            "resolution": 64,
            "ao_samples": 4,
            "dilation_px": 2
        }),
    );
    assert_eq!(synth["status"], json!("ok"), "{synth}");
    assert_eq!(synth["mode"], json!("material_graph"), "{synth}");
    assert_eq!(synth["embedded_in_session"], json!(true), "{synth}");
    assert_eq!(synth["rig_preserved"], json!(true), "{synth}");
    assert!(
        synth["textures"]["albedo"]["byte_length"]
            .as_u64()
            .unwrap_or(0)
            > 100,
        "expected non-empty synthesized albedo PNG: {synth}"
    );

    // 4. Generate LODs on the rigged character — automatically preserves normalized skin weights!
    let lods = client.call_tool_json(
        "generate_lods",
        json!({
            "ratios": [0.6],
            "preserve_seams": false
        }),
    );
    assert_eq!(lods["skin_preserved"], json!(true), "{lods}");
    assert_eq!(lods["method"], json!("skinned_qem"), "{lods}");
    let src_tris = lods["source_triangles"].as_u64().unwrap();
    let lod1 = &lods["lods"][0];
    assert_eq!(lod1["skinned"], json!(true), "{lods}");
    assert!(
        lod1["actual_triangles"].as_u64().unwrap() < src_tris,
        "expected skinned LOD1 to reduce triangles below {src_tris}: {lods}"
    );
    assert!(
        lod1["skin_vertices"].as_u64().unwrap_or(0) > 0,
        "expected valid skin weights on LOD1: {lods}"
    );

    // 5. Verify bake_pbr_maps with ssaa_2x2=true!
    let baked = client.call_tool_json(
        "bake_pbr_maps",
        json!({
            "resolution": 64,
            "ssaa_2x2": true,
            "ao_samples": 4,
            "dilation_px": 2
        }),
    );
    assert_eq!(baked["ssaa_2x2"], json!(true), "{baked}");
    assert!(
        baked["maps"]["normal_bytes"].as_u64().unwrap_or(0) > 100,
        "expected non-empty SSAA normal PNG: {baked}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
}

#[test]
fn mcp_transactional_scene_graph_navmesh_nurbs_and_variants() {
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("scene-graph-navmesh-nurbs-variants");

    // 0. MCP tool surface remains pinned at 53 curated tools.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools/list array");
    assert_eq!(tools.len(), 53, "expected exactly 53 MCP tools");

    // 1. Transactional SceneGraph on assemble_parts: upsert_node -> apply_mate -> render_preview
    //    -> undo -> redo -> GEOMBIN1 save/reset/load roundtrip.
    let base_node = client.call_tool_json(
        "assemble_parts",
        json!({
            "action": "upsert_node",
            "node_name": "base",
            "source": "primitive",
            "primitive": { "kind": "box", "size": [2.0, 2.0, 1.0] },
            "translation": [0.0, 0.0, 0.0]
        }),
    );
    assert_eq!(base_node["status"], json!("ok"), "{base_node}");
    assert_eq!(base_node["node_count"].as_u64(), Some(1), "{base_node}");

    let cap_node = client.call_tool_json(
        "assemble_parts",
        json!({
            "action": "upsert_node",
            "node_name": "cap",
            "source": "primitive",
            "primitive": { "kind": "box", "size": [1.0, 1.0, 0.4] },
            "translation": [0.0, 0.0, 0.0]
        }),
    );
    assert_eq!(cap_node["status"], json!("ok"), "{cap_node}");
    assert_eq!(cap_node["node_count"].as_u64(), Some(2), "{cap_node}");

    let mated = client.call_tool_json(
        "assemble_parts",
        json!({
            "action": "apply_mate",
            "node_name": "cap",
            "mate": {
                "kind": "face_to_face",
                "target_node": "base",
                "source_normal": [0.0, 0.0, -1.0],
                "target_face_point": [0.0, 0.0, 0.5],
                "target_face_normal": [0.0, 0.0, 1.0],
                "gap": 0.1
            }
        }),
    );
    assert_eq!(mated["status"], json!("ok"), "{mated}");
    let mated_z = mated["world_transform"]["translation"][2]
        .as_f64()
        .expect("mated cap world z");
    assert!(
        (mated_z - 0.8).abs() < 1e-3,
        "expected cap world z ~= 0.8 after FaceToFace mate, got {mated_z}: {mated}"
    );

    let status = client.call_tool_json("inspect_scene", json!({ "view": "status" }));
    assert_eq!(
        status["game_assets"]["scene_nodes"].as_u64(),
        Some(2),
        "{status}"
    );

    // render_preview(source="assembly") falls back to transactional scene_graph when no cached assembly exists.
    let sg_preview = client.call_tool(
        "render_preview",
        json!({
            "source": "assembly",
            "format": "png",
            "view": "three_quarter",
            "size": 128,
            "annotate": false
        }),
    );
    assert_ne!(
        sg_preview["isError"], true,
        "scene_graph assembly preview failed: {sg_preview}"
    );

    // Undo reverts the mate; redo restores it.
    client.call_tool_json("undo_redo", json!({ "action": "undo" }));
    let after_undo = client.call_tool_json("assemble_parts", json!({ "action": "list_nodes" }));
    let undone_z = after_undo["world_transforms"]["cap"]["translation"][2]
        .as_f64()
        .expect("undone cap z");
    assert!(
        undone_z.abs() < 1e-3,
        "expected undo to restore cap z ~= 0.0, got {undone_z}: {after_undo}"
    );

    client.call_tool_json("undo_redo", json!({ "action": "redo" }));
    let after_redo = client.call_tool_json("assemble_parts", json!({ "action": "list_nodes" }));
    let redone_z = after_redo["world_transforms"]["cap"]["translation"][2]
        .as_f64()
        .expect("redone cap z");
    assert!(
        (redone_z - 0.8).abs() < 1e-3,
        "expected redo to restore cap z ~= 0.8, got {redone_z}: {after_redo}"
    );

    // GEOMBIN1 checkpoint roundtrip preserves SceneGraph nodes & solved mate.
    let bin_path = out_dir.join("scene_graph_checkpoint.geombin");
    client.call_tool_json(
        "export_mesh",
        json!({ "action": "save_binary", "path": bin_path.to_str().unwrap() }),
    );
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let after_reset = client.call_tool_json("assemble_parts", json!({ "action": "list_nodes" }));
    assert_eq!(after_reset["node_count"].as_u64(), Some(0), "{after_reset}");

    client.call_tool_json(
        "export_mesh",
        json!({ "action": "load_binary", "path": bin_path.to_str().unwrap() }),
    );
    let after_load = client.call_tool_json("assemble_parts", json!({ "action": "list_nodes" }));
    assert_eq!(after_load["node_count"].as_u64(), Some(2), "{after_load}");
    let loaded_z = after_load["world_transforms"]["cap"]["translation"][2]
        .as_f64()
        .expect("loaded cap z");
    assert!(
        (loaded_z - 0.8).abs() < 1e-3,
        "expected GEOMBIN1 roundtrip to preserve cap z ~= 0.8, got {loaded_z}: {after_load}"
    );

    // 2. build_scene world compiler: bake_navmesh + bake_trimesh_bvh + bake_chunk_hlod + MOLDPAK1!
    let world_pack_path = out_dir.join("compiled_world.moldpack");
    let world_scene = client.call_tool_json(
        "build_scene",
        json!({
            "name": "arena",
            "assets": [
                {
                    "name": "floor",
                    "source": "primitive",
                    "primitive": { "kind": "box", "size": [12.0, 12.0, 0.5] }
                },
                {
                    "name": "pillar",
                    "source": "primitive",
                    "primitive": { "kind": "box", "size": [1.0, 1.0, 2.5] }
                }
            ],
            "placements": [
                { "name": "floor_0", "asset": "floor", "layer": "terrain", "translation": [0.0, 0.0, -0.25] },
                { "name": "pillar_0", "asset": "pillar", "layer": "props", "translation": [3.0, 0.0, 1.25] },
                { "name": "pillar_1", "asset": "pillar", "layer": "props", "translation": [-3.0, 0.0, 1.25] }
            ],
            "bake_navmesh": true,
            "bake_trimesh_bvh": true,
            "bake_chunk_hlod": true,
            "navmesh_cell_size": 0.5,
            "hlod_target_triangles": 32,
            "export_moldpack_path": world_pack_path.to_str().unwrap()
        }),
    );
    assert_eq!(world_scene["status"], json!("ok"), "{world_scene}");
    assert!(
        world_scene["world_compiler"]["trimesh_bvh"]["triangles"]
            .as_u64()
            .unwrap_or(0)
            > 0,
        "expected non-empty trimesh_bvh: {world_scene}"
    );
    assert!(
        world_scene["world_compiler"]["navmesh"]["polygons"]
            .as_u64()
            .unwrap_or(0)
            > 0,
        "expected non-empty navmesh: {world_scene}"
    );
    assert!(
        world_scene["world_compiler"]["chunk_hlod"]["triangles"]
            .as_u64()
            .unwrap_or(0)
            > 0,
        "expected non-empty chunk_hlod: {world_scene}"
    );
    assert_eq!(
        world_scene["moldpack"]["has_world_physics_nav"],
        json!(true),
        "expected MOLDPAK_FLAG_WORLD_PHYSICS_NAV set: {world_scene}"
    );

    // 3. sweep_profile(mode="bishop_3d") along a 72-station 3D helix (> old 64-station cap).
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let helix_points: Vec<Value> = (0..72)
        .map(|i| {
            let t = (i as f64) / 71.0;
            let angle = t * std::f64::consts::TAU * 2.0;
            json!([angle.cos() * 1.2, angle.sin() * 1.2, t * 4.0])
        })
        .collect();
    let scale_curve: Vec<f64> = (0..72).map(|i| 1.0 - 0.3 * (i as f64) / 71.0).collect();
    let twist_curve_rad: Vec<f64> = (0..72).map(|i| 1.57 * (i as f64) / 71.0).collect();
    let bishop = client.call_tool_json(
        "sweep_profile",
        json!({
            "mode": "bishop_3d",
            "profile": { "kind": "circle", "radius": 0.14, "segments": 10 },
            "path": helix_points,
            "capped": true,
            "scale_curve": scale_curve,
            "twist_curve_rad": twist_curve_rad
        }),
    );
    assert_eq!(bishop["mode"], json!("bishop_3d"), "{bishop}");
    assert_eq!(bishop["path_points"].as_u64(), Some(72), "{bishop}");

    // 4. loft_sections: nurbs_surface, coons_patch, and bridge_unmatched.
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let nurbs = client.call_tool_json(
        "loft_sections",
        json!({
            "mode": "nurbs_surface",
            "control_grid": [
                [[0.0, 0.0, 0.0], [0.0, 1.0, 0.2], [0.0, 2.0, 0.0]],
                [[1.0, 0.0, 0.3], [1.0, 1.0, 0.8], [1.0, 2.0, 0.3]],
                [[2.0, 0.0, 0.0], [2.0, 1.0, 0.2], [2.0, 2.0, 0.0]]
            ],
            "u_steps": 8,
            "v_steps": 8,
            "thickness": 0.15
        }),
    );
    assert_eq!(nurbs["mode"], json!("nurbs_surface"), "{nurbs}");

    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let coons = client.call_tool_json(
        "loft_sections",
        json!({
            "mode": "coons_patch",
            "boundary_curves": {
                "u0": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.3], [2.0, 0.0, 0.0]],
                "u1": [[0.0, 2.0, 0.0], [1.0, 2.0, 0.3], [2.0, 2.0, 0.0]],
                "v0": [[0.0, 0.0, 0.0], [0.0, 1.0, 0.2], [0.0, 2.0, 0.0]],
                "v1": [[2.0, 0.0, 0.0], [2.0, 1.0, 0.2], [2.0, 2.0, 0.0]]
            },
            "u_steps": 6,
            "v_steps": 6
        }),
    );
    assert_eq!(coons["mode"], json!("coons_patch"), "{coons}");

    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let bridged = client.call_tool_json(
        "loft_sections",
        json!({
            "mode": "bridge_unmatched",
            "loop_a": [[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 1.0, 0.0], [-1.0, 1.0, 0.0]],
            "loop_b": [
                [0.8, 0.0, 1.5], [0.4, 0.69, 1.5], [-0.4, 0.69, 1.5],
                [-0.8, 0.0, 1.5], [-0.4, -0.69, 1.5], [0.4, -0.69, 1.5]
            ],
            "segments": 2
        }),
    );
    assert_eq!(bridged["mode"], json!("bridge_unmatched"), "{bridged}");

    // 5. Expanded explore_variants: build_primitive + assign_material (full PBR) + remesh_mesh
    //    + generate_lods + build_collision_hull + render_preview(token, shading="material").
    client.call_tool_json("undo_redo", json!({ "action": "reset" }));
    let explored_raw = client.call_tool(
        "explore_variants",
        json!({
            "tile_size": 160,
            "variants": [
                {
                    "name": "copper_crate",
                    "steps": [
                        { "op": "build_primitive", "kind": "box", "size": [1.4, 1.4, 1.4] },
                        { "op": "remesh_mesh", "mode": "isotropic", "target_edge_length": 0.45, "iterations": 2 },
                        {
                            "op": "assign_material",
                            "name": "aged_copper",
                            "base_color": [0.85, 0.42, 0.24, 1.0],
                            "metallic": 0.85,
                            "roughness": 0.35
                        },
                        { "op": "generate_lods", "ratios": [0.5] },
                        { "op": "build_collision_hull", "mode": "box" }
                    ]
                },
                {
                    "name": "cobalt_pillar",
                    "steps": [
                        { "op": "build_primitive", "kind": "cylinder", "radius": 0.6, "height": 2.0, "segments": 16 },
                        {
                            "op": "assign_material",
                            "name": "cobalt_steel",
                            "base_color": [0.18, 0.36, 0.78, 1.0],
                            "metallic": 0.9,
                            "roughness": 0.25
                        },
                        { "op": "generate_lods", "ratios": [0.5] },
                        { "op": "build_collision_hull", "mode": "convex_hull" }
                    ]
                }
            ]
        }),
    );
    assert_ne!(
        explored_raw["isError"], true,
        "explore_variants failed: {explored_raw}"
    );
    let explored_content = explored_raw["content"]
        .as_array()
        .expect("explore_variants content array");
    assert_eq!(explored_content[0]["type"], json!("image"));
    let explored: Value = serde_json::from_str(
        explored_content
            .iter()
            .find(|b| b["type"] == "text")
            .and_then(|b| b["text"].as_str())
            .expect("explore_variants text metadata"),
    )
    .expect("valid explore_variants JSON");
    assert_eq!(explored["valid_count"].as_u64(), Some(2), "{explored}");
    let v0 = &explored["variants"][0];
    let v1 = &explored["variants"][1];
    assert_eq!(v0["material_count"].as_u64(), Some(1), "{explored}");
    assert_eq!(v0["lod_count"].as_u64(), Some(1), "{explored}");
    assert_eq!(v0["collider_count"].as_u64(), Some(1), "{explored}");
    assert_eq!(v1["material_count"].as_u64(), Some(1), "{explored}");
    assert_eq!(v1["lod_count"].as_u64(), Some(1), "{explored}");
    assert_eq!(v1["collider_count"].as_u64(), Some(1), "{explored}");

    let tok0 = v0["token"].as_str().expect("variant 0 token");
    let mat_preview = client.call_tool(
        "render_preview",
        json!({
            "token": tok0,
            "shading": "material",
            "format": "png",
            "size": 128,
            "annotate": false
        }),
    );
    assert_ne!(
        mat_preview["isError"], true,
        "variant material preview failed: {mat_preview}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_phase34_motion_library_and_cross_proportion_retarget() {
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("mcp-phase34-motion-library-retarget");

    // 1. Verify strictly 50 MCP tools advertised.
    let tools_res = client.request("tools/list", json!({}));
    let tools = tools_res["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(tools.len(), 53, "MCP tool count must remain strictly 53");

    // 2. Build Heroic 1.80 m 22-bone HeroBiped and add all 8 new motion presets.
    let hero_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "height": 1.80,
            "resolution": 18,
            "auto_rig": true,
            "auto_rig_preset": "hero_biped"
        }),
    );
    assert_eq!(hero_res["status"], json!("ok"), "{hero_res}");
    assert_eq!(hero_res["bone_count"], json!(22), "{hero_res}");

    let motion_presets = [
        ("run_cycle", 0.8),
        ("jump_land", 1.1),
        ("crouch_idle", 1.6),
        ("dodge_roll", 1.0),
        ("sword_slash", 0.9),
        ("bow_draw", 1.4),
        ("hit_react", 0.7),
        ("death_collapse", 1.3),
    ];
    for (idx, (preset, duration)) in motion_presets.iter().enumerate() {
        let clip_res = client.call_tool_json(
            "rig_and_skin",
            json!({
                "action": "add_procedural_clip",
                "anim_preset": preset,
                "duration": duration,
                "amplitude": 0.85
            }),
        );
        assert_eq!(clip_res["status"], json!("ok"), "{preset}: {clip_res}");
        assert_eq!(clip_res["clip_name"], json!(preset), "{preset}: {clip_res}");
        assert_eq!(
            clip_res["clip_count"],
            json!(idx + 1),
            "{preset}: {clip_res}"
        );
        assert_eq!(
            clip_res["all_keys_valid"],
            json!(true),
            "{preset}: {clip_res}"
        );
    }

    // Export hero_motions.glb and verify 8 animations.
    let hero_motions_glb = out_dir.join("hero_motions.glb");
    let hero_export = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": hero_motions_glb.to_str().unwrap()
        }),
    );
    assert_eq!(hero_export["status"], json!("ok"), "{hero_export}");
    assert_eq!(hero_export["bone_count"], json!(22), "{hero_export}");
    assert_eq!(hero_export["clip_count"], json!(8), "{hero_export}");
    let hero_bytes = std::fs::read(&hero_motions_glb).expect("read hero_motions.glb");
    let hero_summary =
        mesh_model::character_skin::verify_skinned_glb(&hero_bytes).expect("verify hero GLB");
    assert_eq!(hero_summary.joint_count, 22);
    assert_eq!(hero_summary.animation_count, 8);

    // 3. Build Stout 1.40 m 22-bone HeroBiped and retarget run_cycle + sword_slash.
    let stout_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "build_character_base",
            "archetype": "stout",
            "pose": "a_pose",
            "height": 1.40,
            "resolution": 18,
            "auto_rig": true,
            "auto_rig_preset": "hero_biped"
        }),
    );
    assert_eq!(stout_res["status"], json!("ok"), "{stout_res}");
    assert_eq!(stout_res["bone_count"], json!(22), "{stout_res}");

    let stout_run = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "retarget_clip",
            "source_glb_path": hero_motions_glb.to_str().unwrap(),
            "clip_name": "run_cycle"
        }),
    );
    assert_eq!(stout_run["status"], json!("ok"), "{stout_run}");
    assert_eq!(stout_run["clip_name"], json!("run_cycle"), "{stout_run}");
    assert_eq!(stout_run["matched_bones"], json!(22), "{stout_run}");
    assert_eq!(
        stout_run["skipped_source_bones"].as_array().map(Vec::len),
        Some(0),
        "{stout_run}"
    );
    assert!(
        stout_run["root_height_scale"].as_f64().unwrap_or(1.0) < 0.85,
        "expected root_height_scale < 0.85 for 1.40m Stout vs 1.80m Heroic: {stout_run}"
    );
    assert_eq!(stout_run["total_clips"], json!(1), "{stout_run}");

    let stout_slash = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "retarget_clip",
            "source_glb_path": hero_motions_glb.to_str().unwrap(),
            "clip_name": "sword_slash"
        }),
    );
    assert_eq!(stout_slash["status"], json!("ok"), "{stout_slash}");
    assert_eq!(
        stout_slash["clip_name"],
        json!("sword_slash"),
        "{stout_slash}"
    );
    assert_eq!(stout_slash["matched_bones"], json!(22), "{stout_slash}");
    assert!(
        stout_slash["root_height_scale"].as_f64().unwrap_or(1.0) < 0.85,
        "expected root_height_scale < 0.85 for 1.40m Stout vs 1.80m Heroic: {stout_slash}"
    );
    assert_eq!(stout_slash["total_clips"], json!(2), "{stout_slash}");

    let stout_retargeted_glb = out_dir.join("stout_retargeted.glb");
    let stout_export = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "export_skinned_glb",
            "path": stout_retargeted_glb.to_str().unwrap()
        }),
    );
    assert_eq!(stout_export["status"], json!("ok"), "{stout_export}");
    assert_eq!(stout_export["bone_count"], json!(22), "{stout_export}");
    assert_eq!(stout_export["clip_count"], json!(2), "{stout_export}");
    let stout_bytes = std::fs::read(&stout_retargeted_glb).expect("read stout_retargeted.glb");
    let stout_summary =
        mesh_model::character_skin::verify_skinned_glb(&stout_bytes).expect("verify stout GLB");
    assert_eq!(stout_summary.joint_count, 22);
    assert_eq!(stout_summary.animation_count, 2);

    // 4. Build Heroic 13-bone Biped and retarget all 8 clips in one call (cross-tier).
    let biped_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "build_character_base",
            "archetype": "heroic",
            "pose": "a_pose",
            "height": 1.80,
            "resolution": 18,
            "auto_rig": true,
            "auto_rig_preset": "biped"
        }),
    );
    assert_eq!(biped_res["status"], json!("ok"), "{biped_res}");
    assert_eq!(biped_res["bone_count"], json!(13), "{biped_res}");

    let retarget_all_res = client.call_tool_json(
        "rig_and_skin",
        json!({
            "action": "retarget_clip",
            "source_glb_path": hero_motions_glb.to_str().unwrap(),
            "retarget_all": true
        }),
    );
    assert_eq!(
        retarget_all_res["status"],
        json!("ok"),
        "{retarget_all_res}"
    );
    let retargeted_clips = retarget_all_res["retargeted_clips"]
        .as_array()
        .expect("retargeted_clips array");
    assert_eq!(retargeted_clips.len(), 8, "{retarget_all_res}");
    assert_eq!(
        retarget_all_res["matched_bones"],
        json!(13),
        "{retarget_all_res}"
    );
    assert_eq!(
        retarget_all_res["skipped_source_bones"]
            .as_array()
            .map(Vec::len),
        Some(9),
        "{retarget_all_res}"
    );
    assert_eq!(
        retarget_all_res["total_clips"],
        json!(8),
        "{retarget_all_res}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn mcp_gameplay_readability_audit_and_surface_detail_stamping() {
    let mut client = McpClient::spawn();
    let out_dir = temp_dir("gameplay-audit-surface-detail");

    // 0. MCP tool surface remains pinned at 53 curated tools.
    let tools_resp = client.request("tools/list", json!({}));
    let tools = tools_resp["result"]["tools"]
        .as_array()
        .expect("tools/list array");
    assert_eq!(tools.len(), 53, "expected exactly 53 MCP tools");

    // 1. Build a curved cylinder and stamp 6 tangent-aligned rivets via deform_mesh(mode="stamp_surface_details").
    client.call_tool_json(
        "build_primitive",
        json!({ "kind": "cylinder", "radius": 0.9, "height": 2.0, "segments": 20 }),
    );
    let ring_pts: Vec<Value> = (0..6)
        .map(|i| {
            let a = std::f64::consts::TAU * (i as f64) / 6.0;
            json!([a.cos() * 0.95, a.sin() * 0.95, 0.2])
        })
        .collect();
    let stamped = client.call_tool_json(
        "deform_mesh",
        json!({
            "mode": "stamp_surface_details",
            "stamp_kind": "rivet",
            "placement": {
                "kind": "world_points",
                "points": ring_pts,
                "tangent_hint": [0.0, 0.0, 1.0]
            },
            "scale": 0.12,
            "height": 0.04,
            "selection_name": "barrel_rivets"
        }),
    );
    assert_eq!(stamped["mode"], json!("stamp_surface_details"), "{stamped}");
    assert_eq!(stamped["placed_count"].as_u64(), Some(6), "{stamped}");
    assert_eq!(
        stamped["selection_name"],
        json!("barrel_rivets"),
        "{stamped}"
    );

    // Assign high-contrast brass material to the auto-registered $barrel_rivets selection!
    let brass = client.call_tool_json(
        "assign_material",
        json!({
            "target": "$barrel_rivets",
            "name": "bright_brass",
            "base_color": [0.92, 0.78, 0.35, 1.0],
            "metallic": 0.85,
            "roughness": 0.28
        }),
    );
    assert!(
        brass["assigned_faces"].as_u64().unwrap_or(0) > 0,
        "expected assigned_faces > 0 on $barrel_rivets: {brass}"
    );

    // 2. Render preview with gameplay_audit=true and save baseline PNG.
    let base_png = out_dir.join("baseline.png");
    let preview_a = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "material",
            "size": 128,
            "annotate": false,
            "gameplay_audit": true,
            "camera_distance": 8.0,
            "fov_deg": 45.0,
            "path": base_png.to_str().unwrap()
        }),
    );
    assert_ne!(preview_a["isError"], true, "preview A failed: {preview_a}");
    let meta_a: Value = serde_json::from_str(
        preview_a["content"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["type"] == "text")
            .unwrap()["text"]
            .as_str()
            .unwrap(),
    )
    .expect("meta A JSON");
    let audit = &meta_a["gameplay_audit"];
    assert_eq!(audit["views"].as_array().map(Vec::len), Some(3), "{audit}");
    assert!(
        audit["mean_silhouette_coverage"].as_f64().unwrap_or(0.0) > 0.01,
        "expected non-zero silhouette coverage: {audit}"
    );
    assert!(
        audit["mean_distinctiveness"].as_f64().unwrap_or(0.0) > 1.0,
        "expected distinctiveness > 1.0: {audit}"
    );

    // 3. Visual diff against baseline PNG (identical render -> PSNR="inf", SSIM=1.0, heatmap written).
    let hm_png = out_dir.join("heatmap.png");
    let preview_b = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "material",
            "size": 128,
            "annotate": false,
            "baseline_png_path": base_png.to_str().unwrap(),
            "heatmap_png_path": hm_png.to_str().unwrap()
        }),
    );
    assert_ne!(preview_b["isError"], true, "preview B failed: {preview_b}");
    let meta_b: Value = serde_json::from_str(
        preview_b["content"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["type"] == "text")
            .unwrap()["text"]
            .as_str()
            .unwrap(),
    )
    .expect("meta B JSON");
    let diff = &meta_b["visual_diff"];
    assert_eq!(diff["identical"], json!(true), "{diff}");
    assert_eq!(diff["psnr_db"], json!("inf"), "{diff}");
    assert_eq!(diff["ssim"].as_f64(), Some(1.0), "{diff}");
    assert!(hm_png.exists(), "expected heatmap PNG written to disk");

    // 4. Concept-art lookdev alignment + palette extraction via render_preview.
    let preview_c = client.call_tool(
        "render_preview",
        json!({
            "format": "png",
            "shading": "material",
            "size": 128,
            "annotate": false,
            "reference_png_path": base_png.to_str().unwrap(),
            "extract_palette_colors": 4
        }),
    );
    assert_ne!(preview_c["isError"], true, "preview C failed: {preview_c}");
    let meta_c: Value = serde_json::from_str(
        preview_c["content"]
            .as_array()
            .unwrap()
            .iter()
            .find(|b| b["type"] == "text")
            .unwrap()["text"]
            .as_str()
            .unwrap(),
    )
    .expect("meta C JSON");
    let lookdev = &meta_c["lookdev_alignment"];
    assert!(
        lookdev["overall_alignment_score"].as_f64().unwrap_or(0.0) >= 99.0,
        "self-reference lookdev alignment expected >= 99.0: {lookdev}"
    );
    let palette = &meta_c["extracted_palette"];
    assert_eq!(
        palette["swatches"].as_array().map(Vec::len),
        Some(4),
        "expected 4 extracted swatches: {palette}"
    );
    assert_eq!(
        palette["color_ramp_stops"].as_array().map(Vec::len),
        Some(4),
        "expected 4 color_ramp_stops: {palette}"
    );
    assert_eq!(
        palette["material_graph_stops"].as_array().map(Vec::len),
        Some(4),
        "expected 4 material_graph_stops: {palette}"
    );

    let (exit_status, stderr_text) = client.close_and_wait(std::time::Duration::from_secs(5));
    assert_eq!(
        exit_status.code(),
        Some(0),
        "expected clean exit code 0; stderr={stderr_text}"
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}
