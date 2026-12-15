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
fn explicit_png_export_is_self_contained_and_preserves_source() {
    let root = std::env::temp_dir().join(format!(
        "mesh-textured-export-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let png_path = root.join("pixel.png");
    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png_bytes, 1, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&[30, 60, 90, 255])
            .unwrap();
    }
    std::fs::write(&png_path, png_bytes).unwrap();
    let bad_path = root.join("bad.png");
    std::fs::write(&bad_path, b"not a PNG").unwrap();
    let mut client = Client::reference();
    assert_eq!(client.send(json!({"command":"apply","request_id":"box","expected_revision":0,"commands":box_commands()}))["ok"], true);
    let source = client.send(json!({"command":"get_mesh"}));
    let history = client.send(json!({"command":"history"}));
    let options = json!({"pipeline":{"target_triangles":12,"max_error":1.0,"lod":{"method":"qem"},"limits":{"minimum_triangle_shape":0.0}},"export":{"materials":{"0":{"base_color":[1,1,1,1],"metallic":0,"roughness":0.5,"double_sided":false,"base_color_texture":{"uri":"authored.png"}}}}});
    let output = root.join("accepted.glb");
    let request = json!({"command":"export_quality_lod","expected_revision":1,"path":output,"options":options,"texture_files":{"authored.png":png_path}});
    let response = client.send(request.clone());
    assert_eq!(response["ok"], true, "{response}");
    assert_eq!(response["result"]["exported"], true, "{response}");
    assert_eq!(
        response["result"]["result"]["export_fidelity"]["checked_images"],
        1
    );
    let mismatches = response["result"]["result"]["export_fidelity"]["mismatches"]
        .as_object()
        .unwrap();
    assert!(mismatches.values().all(|n| n.as_u64() == Some(0)));
    let bytes = std::fs::read(&output).unwrap();
    let json_length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&bytes[20..20 + json_length]).unwrap();
    assert!(gltf["images"][0].get("uri").is_none());
    assert!(gltf["images"][0]["bufferView"].is_number());
    let checked =
        client.send(json!({"command":"verify_export","request":{"checker":"glb","path":output}}));
    assert_eq!(checked["ok"], true, "{checked}");
    assert_eq!(checked["result"]["report"]["ok"], true, "{checked}");
    assert_eq!(client.send(request.clone())["ok"], false);
    assert_eq!(std::fs::read(&output).unwrap(), bytes);
    for (name, input) in [
        ("bad", bad_path),
        ("missing", root.join("missing.png")),
        ("directory", root.clone()),
    ] {
        let path = root.join(format!("{name}.glb"));
        let mut failed = request.clone();
        failed["path"] = json!(path);
        failed["texture_files"]["authored.png"] = json!(input);
        assert_eq!(client.send(failed)["ok"], false);
        assert!(!path.exists());
    }
    assert_eq!(client.send(json!({"command":"get_mesh"})), source);
    assert_eq!(client.send(json!({"command":"history"})), history);
    std::fs::remove_dir_all(root).unwrap();
}
