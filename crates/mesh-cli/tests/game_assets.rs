//! Game assets through the public GPU-default JSONL protocol.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    revision: u64,
}
impl Client {
    fn new(reference: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mesh-cli"));
        command.arg("run");
        if reference {
            command.arg("--reference");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            revision: 0,
        }
    }
    fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        let r: Value = serde_json::from_str(&line).unwrap();
        if r["ok"] == true
            && let Some(v) = r["result"]["current_revision"]
                .as_u64()
                .or_else(|| r["result"]["revision"].as_u64())
        {
            self.revision = v;
        }
        r
    }
    fn ok(&mut self, request: Value) -> Value {
        let r = self.send(request);
        assert_eq!(r["ok"], true, "{r}");
        r["result"].clone()
    }
    fn apply(&mut self, id: &str, commands: Value) -> Value {
        self.ok(json!({"command":"apply","request_id":id,"expected_revision":self.revision,"commands":commands}))
    }
    fn inspect(&mut self) -> Value {
        self.ok(json!({"command":"inspect"}))
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn game_kit_api_exports_and_preserves_attributes() {
    let mut c = Client::new(false);
    let caps = c.ok(json!({"command":"capabilities"}));
    assert!(caps["game_assets"]["contracts"]["stitch_mesh"].is_object());
    let schema = c.ok(json!({"command":"schema"}));
    assert!(schema["game_contracts"]["solidify"].is_object());
    let program: Value = serde_json::from_str(include_str!(
        "../../../artifacts/game-assets/kit-program.json"
    ))
    .unwrap();
    c.apply(
        "kit",
        json!([{"command":"define_program","program":program}]),
    );
    let before = c.inspect();
    assert_eq!(before["mesh"]["components"], 4);
    assert_eq!(before["mesh"]["boundary_edges"], 0);
    let mesh = c.ok(json!({"command":"get_mesh"}))["mesh"].clone();
    assert!(
        !mesh["game_attributes"]["uv1"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    let frames = c.ok(json!({"command":"shading_frames"}));
    assert_eq!(
        frames["normals"].as_array().unwrap().len(),
        before["mesh"]["triangles"].as_u64().unwrap() as usize
    );
    let proxies = c.ok(json!({"command":"collision_proxies","min_thickness":0.1}));
    assert_eq!(proxies["meshes"].as_array().unwrap().len(), 4);
    let path = std::env::temp_dir().join(format!("geometry-game-{}.glb", std::process::id()));
    c.ok(json!({"command":"export_glb","path":path,"options":{"materials":{"0":{"base_color":[0.2,0.4,0.6,1],"metallic":0.1,"roughness":0.5,"double_sided":false}},"pivot":[0,0,0]}}));
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    std::fs::remove_file(&path).unwrap();
    let native = path.with_extension("json");
    c.ok(json!({"command":"save","path":native}));
    c.ok(json!({"command":"undo","expected_revision":c.revision}));
    c.ok(json!({"command":"load","path":native,"expected_revision":c.revision}));
    assert_eq!(c.ok(json!({"command":"get_mesh"}))["mesh"], mesh);
    std::fs::remove_file(native).unwrap();
    let bad=c.send(json!({"command":"apply","request_id":"bad","expected_revision":c.revision,"commands":[{"command":"set_parameters","values":{"wall_height":-1}}]}));
    assert_eq!(bad["ok"], false);
    assert_eq!(c.ok(json!({"command":"get_mesh"}))["mesh"], mesh);
}
#[test]
fn lod_api_reports_real_reduction_without_replacing_document() {
    let mut c = Client::new(true);
    let program: Value = serde_json::from_str(include_str!(
        "../../../artifacts/game-assets/rock-program.json"
    ))
    .unwrap();
    c.apply(
        "rock",
        json!([{"command":"define_program","program":program}]),
    );
    let before = c.ok(json!({"command":"get_mesh"}));
    let r = c.ok(json!({"command":"generate_lods","targets":[60,40],"max_error":0.5}));
    for lod in r["lods"].as_array().unwrap() {
        assert_eq!(lod["target_reached"], true);
        assert!(lod["collapsed_edges"].as_u64().unwrap() > 0);
    }
    assert_eq!(before, c.ok(json!({"command":"get_mesh"})));
}
