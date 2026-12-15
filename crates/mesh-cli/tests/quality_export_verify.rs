use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl Client {
    fn reference() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
            .args(["run", "--reference"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
        }
    }
    fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn box_commands() -> Value {
    json!([{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}}])
}
#[test]
fn saved_glb_verification_is_read_only_and_detects_attribute_corruption() {
    let root = std::env::temp_dir().join(format!(
        "mesh-quality-verify-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let mut client = Client::reference();
    assert_eq!(client.send(json!({"command":"apply","request_id":"box","expected_revision":0,"commands":box_commands()}))["ok"], true);
    let source = client.send(json!({"command":"get_mesh"}));
    let history = client.send(json!({"command":"history"}));
    let options = json!({"pipeline":{"target_triangles":12,"max_error":1.0,"lod":{"method":"qem"},"limits":{"minimum_triangle_shape":0.0}},"export":{}});
    let output = root.join("accepted.glb");
    let exported = client.send(json!({"command":"export_quality_lod","expected_revision":1,"path":output,"options":options}));
    assert_eq!(exported["result"]["exported"], true, "{exported}");
    let bytes = std::fs::read(&output).unwrap();
    let request = json!({"command":"verify_quality_lod_export","expected_revision":1,"path":output,"options":options});
    let verified = client.send(request.clone());
    assert_eq!(verified["ok"], true, "{verified}");
    assert_eq!(verified["result"]["verified"], true, "{verified}");
    assert_eq!(verified["result"]["read_only"], true);
    assert_eq!(verified["result"]["document_changed"], false);
    assert_eq!(verified["result"]["bytes_read"], bytes.len());
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    let accessor = gltf["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"]
        .as_u64()
        .unwrap() as usize;
    let view = gltf["accessors"][accessor]["bufferView"].as_u64().unwrap() as usize;
    let offset = 20
        + json_len
        + 8
        + gltf["bufferViews"][view]["byteOffset"]
            .as_u64()
            .unwrap_or(0) as usize
        + gltf["accessors"][accessor]["byteOffset"]
            .as_u64()
            .unwrap_or(0) as usize;
    let mut corrupted = bytes.clone();
    let uv = f32::from_le_bytes(corrupted[offset..offset + 4].try_into().unwrap());
    corrupted[offset..offset + 4].copy_from_slice(&(uv + 0.125).to_le_bytes());
    let corrupt_path = root.join("corrupt.glb");
    std::fs::write(&corrupt_path, &corrupted).unwrap();
    let generic = client
        .send(json!({"command":"verify_export","request":{"checker":"glb","path":corrupt_path}}));
    assert_eq!(generic["result"]["report"]["ok"], true, "{generic}");
    let mut changed = request.clone();
    changed["path"] = json!(corrupt_path);
    let rejected = client.send(changed);
    assert_eq!(rejected["ok"], true, "{rejected}");
    assert_eq!(rejected["result"]["verified"], false, "{rejected}");
    assert_eq!(std::fs::read(&corrupt_path).unwrap(), corrupted);
    let mut stale = request.clone();
    stale["expected_revision"] = json!(0);
    stale["path"] = json!(root.join("missing.glb"));
    let rejected = client.send(stale);
    assert_eq!(
        rejected["diagnostic"]["code"], "stale_revision",
        "{rejected}"
    );
    let malformed = root.join("malformed.glb");
    std::fs::write(&malformed, b"not GLB").unwrap();
    let oversized = root.join("oversized.glb");
    std::fs::File::create(&oversized)
        .unwrap()
        .set_len(64 * 1024 * 1024 + 1)
        .unwrap();
    for path in [root.join("missing.glb"), root.clone(), malformed, oversized] {
        let mut failed = request.clone();
        failed["path"] = json!(path);
        assert_eq!(client.send(failed)["ok"], false);
    }
    let described = client
        .send(json!({"command":"describe_command","command_name":"verify_quality_lod_export"}));
    assert_eq!(described["ok"], true, "{described}");
    assert_eq!(described["result"]["execution"]["read_only"], true);
    assert!(
        described["result"]["result_payload_schema"].is_object(),
        "{described}"
    );
    let alias =
        client.send(json!({"command":"describe_command","name":"verify_quality_lod_export"}));
    assert_eq!(alias, described);
    let schema = client.send(json!({"command":"schema"}));
    assert!(schema["result"]["schemas"]["quality_lod_export_verification"].is_object());
    assert_eq!(client.send(json!({"command":"get_mesh"})), source);
    assert_eq!(client.send(json!({"command":"history"})), history);
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn optional_uv_policy_gates_export_and_saved_verification_without_changing_source() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "cli-quality-export-uv-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&root).unwrap();
    let mut client = Client::reference();
    let applied = client.send(json!({"command":"apply","request_id":"uv-grid","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"game","parameters":{"kind":"create","surface":{"kind":"grid","size":[4,4],"divisions":[4,4]},"origin":[0,0,0],"material":0}}}]}));
    assert_eq!(applied["ok"], true, "{applied}");
    let before = client.send(json!({"command":"inspect"}));
    let source = client.send(json!({"command":"get_mesh"}));
    let history = client.send(json!({"command":"history"}));
    assert_eq!(
        source["result"]["mesh"]["faces"].as_object().unwrap().len(),
        16
    );
    let legacy = json!({"pipeline":{"target_triangles":30,"max_error":10.0,"lod":{"method":"qem"},"limits":{"minimum_triangle_shape":0.0}},"export":{}});
    let mut passing = legacy.clone();
    passing["uv_quality"] = json!({"channel":0,"texture_size":[512,512],"limits":{"minimum_texels_per_unit":1},"hotspot_limit":4});
    let mut failing = passing.clone();
    failing["uv_quality"]["limits"]["minimum_texels_per_unit"] = json!(1000000);
    let rejected_path = root.join("rejected.glb");
    let rejected = client.send(json!({"command":"export_quality_lod","expected_revision":1,"path":rejected_path,"options":failing}));
    assert_eq!(rejected["ok"], true, "{rejected}");
    assert_eq!(rejected["result"]["exported"], false, "{rejected}");
    assert_eq!(rejected["result"]["bytes_written"], 0);
    assert!(rejected["result"]["path"].is_null());
    let report = &rejected["result"]["result"];
    assert_eq!(report["pipeline"]["accepted"], true, "{rejected}");
    assert_eq!(report["uv_quality"]["passed"], false);
    // The grid starts with 32 triangles: the gate assesses the reduced candidate,
    // including all 30 final triangles, without a named selection.
    assert_eq!(report["uv_quality"]["triangle_count"], 30);
    assert_eq!(report["uv_quality"]["options"]["hotspot_limit"], 4);
    assert_eq!(report["export_failures"], json!(["uv_quality"]));
    assert!(report["export_check"].is_null());
    assert!(report["export_fidelity"].is_null());
    assert!(!rejected_path.exists());

    let accepted_path = root.join("accepted.glb");
    let accepted = client.send(json!({"command":"export_quality_lod","expected_revision":1,"path":accepted_path,"options":passing}));
    assert_eq!(accepted["ok"], true, "{accepted}");
    assert_eq!(accepted["result"]["exported"], true, "{accepted}");
    assert_eq!(accepted["result"]["result"]["uv_quality"]["passed"], true);
    assert_eq!(
        accepted["result"]["result"]["uv_quality"]["triangle_count"],
        30
    );
    assert_eq!(
        accepted["result"]["result"]["export_fidelity"]["passed"],
        true
    );
    let bytes = std::fs::read(&accepted_path).unwrap();
    for (options, expected) in [(passing, true), (failing, false), (legacy.clone(), true)] {
        let verified = client.send(json!({"command":"verify_quality_lod_export","expected_revision":1,"path":accepted_path,"options":options}));
        assert_eq!(verified["ok"], true, "{verified}");
        assert_eq!(verified["result"]["verified"], expected, "{verified}");
        assert_eq!(verified["result"]["read_only"], true);
        assert_eq!(verified["result"]["document_changed"], false);
        if !expected {
            assert_eq!(verified["result"]["result"]["uv_quality"]["passed"], false);
            assert_eq!(
                verified["result"]["result"]["export_failures"],
                json!(["uv_quality"])
            );
        }
        assert_eq!(std::fs::read(&accepted_path).unwrap(), bytes);
    }
    let legacy_path = root.join("legacy.glb");
    let omitted = client.send(json!({"command":"export_quality_lod","expected_revision":1,"path":legacy_path,"options":legacy}));
    assert_eq!(omitted["result"]["exported"], true, "{omitted}");
    assert!(omitted["result"]["result"].get("uv_quality").is_none());
    assert_eq!(std::fs::read(legacy_path).unwrap(), bytes);
    assert_eq!(client.send(json!({"command":"inspect"})), before);
    assert_eq!(client.send(json!({"command":"get_mesh"})), source);
    assert_eq!(client.send(json!({"command":"history"})), history);
    std::fs::remove_dir_all(root).unwrap();
}
