//! Reference JSONL acceptance for independently editable local source documents.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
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
    fn ok(&mut self, request: Value) -> Value {
        let response = self.send(request);
        assert_eq!(response["ok"], true, "{response}");
        response["result"].clone()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn program() -> Value {
    json!({"version":1,"parameters":{"width":{"value":2.,"min":0.5,"max":4.}},"steps":[
        {"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}
    ]})
}
fn instances() -> Value {
    json!([
        {"name":"shell_instance","part":"shell","placement":{"kind":"frame","frame":{"translation":[10.,0.,0.],"rotation":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]}}},
        {"name":"trim_left","part":"trim","placement":{"kind":"frame","frame":{"translation":[10.75,0.,0.],"rotation":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]}}},
        {"name":"trim_right","part":"trim","placement":{"kind":"frame","frame":{"translation":[9.25,0.,0.],"rotation":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]}}}
    ])
}
fn create(c: &mut Client) -> Value {
    c.ok(json!({"command":"asset_begin","expected_revision":0}));
    c.ok(
        json!({"command":"asset_apply","request_id":"sources","expected_revision":0,"commands":[
            {"command":"define_part","name":"shell","program":program()},
            {"command":"define_part","name":"trim","program":program()},
            {"command":"set_instances","instances":instances()}
        ]}),
    )
}
fn target() -> Value {
    json!({"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6})
}
fn mesh(c: &mut Client, part: &str) -> Value {
    c.ok(json!({"command":"asset_get_mesh","part":part}))
}
fn assert_local_bounds(snapshot: &Value, width: f64) {
    let vertices = snapshot["mesh"]["vertices"].as_object().unwrap();
    let x: Vec<_> = vertices.values().map(|p| p[0].as_f64().unwrap()).collect();
    assert_eq!(x.iter().copied().fold(f64::INFINITY, f64::min), -width / 2.);
    assert_eq!(
        x.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        width / 2.
    );
    assert_eq!(
        snapshot["triangulation"]["positions"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    assert_eq!(
        snapshot["triangulation"]["triangles"]
            .as_array()
            .unwrap()
            .len(),
        12
    );
    assert_eq!(
        snapshot["triangulation"]["triangle_faces"]
            .as_array()
            .unwrap()
            .len(),
        12
    );
}
fn assert_schema_refs(value: &Value, root: &Value) {
    match value {
        Value::Object(fields) => {
            if let Some(reference) = fields.get("$ref").and_then(Value::as_str) {
                assert!(
                    reference.starts_with('#'),
                    "unexpected reference {reference}"
                );
                assert!(
                    root.pointer(&reference[1..]).is_some(),
                    "unresolved reference {reference}"
                );
            }
            for value in fields.values() {
                assert_schema_refs(value, root);
            }
        }
        Value::Array(values) => {
            for value in values {
                assert_schema_refs(value, root);
            }
        }
        _ => {}
    }
}
#[test]
fn local_parts_reference_discovery_scopes_ids_and_keeps_edits_atomic() {
    let mut c = Client::reference();
    let before = c.ok(json!({"command":"capabilities"}));
    assert_eq!(before["local_parts"]["active"], false);
    for name in [
        "asset_begin",
        "asset_inspect",
        "asset_apply",
        "asset_preview",
        "asset_get_mesh",
        "asset_resolve_target",
        "asset_assemble",
        "asset_export_glb",
        "asset_save",
        "asset_load",
        "asset_undo",
        "asset_redo",
    ] {
        let description = c.ok(json!({"command":"describe_command","command_name":name}));
        assert_eq!(
            description["request_schema"]["properties"]["command"]["const"],
            name
        );
        assert!(description["result_payload_schema"].is_object(), "{name}");
        for field in ["request_schema", "result_payload_schema"] {
            assert_schema_refs(&description[field], &description[field]);
        }
        assert_eq!(
            description["result_payload_scope"],
            "complete result object"
        );
        assert_eq!(
            description["execution"]["part_geometry"],
            "ordinary_polygon_mesh"
        );
    }
    let created = create(&mut c);
    assert_eq!(created["revision"], 1);
    assert_eq!(created["receipt"]["backend"], "explicit-reference");
    let inspected = c.ok(json!({"command":"asset_inspect"}));
    let inspected_program: mesh_document::program::Program =
        serde_json::from_value(inspected["parts"]["shell"]["program"].clone()).unwrap();
    let authored_program: mesh_document::program::Program =
        serde_json::from_value(program()).unwrap();
    assert_eq!(inspected_program, authored_program);
    assert!(
        !inspected["parts"]["shell"]["outputs"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    assert!(inspected["parts"]["shell"]["selections"].is_object());
    assert!(inspected["parts"]["shell"]["components"].is_object());
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(caps["local_parts"]["active"], true);
    assert_eq!(caps["asset_id"], created["asset_id"]);
    assert!(caps.get("document_id").is_none());
    let operation = c.ok(json!({"command":"describe_operation","operation":"primitive"}));
    assert_eq!(operation["asset_scope"]["geometry"], "ordinary_part_local");
    let schema = c.ok(json!({"command":"schema"}));
    assert!(
        schema["schemas"]["request"]["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["properties"]["command"]["const"] == "asset_apply")
    );
    let shell = mesh(&mut c, "shell");
    let trim = mesh(&mut c, "trim");
    assert_eq!(
        shell["mesh"], trim["mesh"],
        "sources overlap exactly in independent local domains"
    );
    assert_ne!(shell["document_id"], trim["document_id"]);
    assert_local_bounds(&shell, 2.);
    for part in ["shell", "trim"] {
        let resolved = c.ok(json!({"command":"asset_resolve_target","expected_revision":1,"part":part,"target":target()}));
        assert_eq!(resolved["part"], part);
        assert_eq!(resolved["asset_id"], shell["asset_id"]);
        assert_eq!(resolved["resolution"]["candidate_count"], 6);
        assert_eq!(
            &resolved["resolution"]["document_id"],
            if part == "shell" {
                &shell["document_id"]
            } else {
                &trim["document_id"]
            }
        );
    }
    let edit = json!({"command":"asset_apply","request_id":"width","expected_revision":1,"commands":[
        {"command":"edit_part","part":"trim","commands":[{"command":"set_parameters","values":{"width":1.}}]}
    ]});
    let changed = c.ok(edit.clone());
    assert_eq!(changed["revision"], 2);
    let recovered = c.ok(edit.clone());
    assert_eq!(recovered["receipt"]["replayed"], true);
    assert_eq!(recovered["revision"], 2);
    let mut replay = edit;
    replay["expected_revision"] = json!(2);
    let replayed = c.ok(replay);
    assert_eq!(replayed["receipt"]["replayed"], true);
    assert_eq!(replayed["revision"], 2);
    let edited_trim = mesh(&mut c, "trim");
    assert_eq!(mesh(&mut c, "shell")["mesh"], shell["mesh"]);
    assert_local_bounds(&edited_trim, 1.);
    assert_eq!(edited_trim["document_id"], trim["document_id"]);
    let inspected_edit = c.ok(json!({"command":"asset_inspect"}));
    assert_eq!(
        inspected_edit["parts"]["trim"]["program"]["parameters"]["width"]["value"],
        1.
    );
    assert_eq!(
        inspected_edit["parts"]["shell"]["program"]["parameters"]["width"]["value"],
        2.
    );
    assert!(
        edited_trim["part_revision"].as_u64().unwrap() > trim["part_revision"].as_u64().unwrap()
    );
    let stale = c.send(json!({"command":"asset_resolve_target","expected_revision":1,"part":"trim","target":target()}));
    assert_eq!(stale["diagnostic"]["code"], "stale_revision");
    assert_eq!(stale["revision"], 2);
    let failed = c.send(json!({"command":"asset_apply","request_id":"atomic","expected_revision":2,"commands":[
        {"command":"edit_part","part":"trim","commands":[{"command":"set_parameters","values":{"width":3.}}]},
        {"command":"edit_part","part":"shell","commands":[{"command":"set_parameters","values":{"width":100.}}]}
    ]}));
    assert_eq!(failed["ok"], false, "{failed}");
    assert_eq!(failed["diagnostic"]["code"], "asset_part_failed");
    assert_eq!(failed["diagnostic"]["part"], "shell");
    assert_eq!(failed["revision"], 2);
    assert_eq!(mesh(&mut c, "trim")["mesh"], edited_trim["mesh"]);
    assert_eq!(mesh(&mut c, "shell")["mesh"], shell["mesh"]);
    for request in [
        json!({"command":"inspect"}),
        json!({"command":"get_mesh"}),
        json!({"command":"apply","request_id":"wrong","expected_revision":0,"commands":[]}),
        json!({"command":"precise_begin","expected_revision":0}),
        json!({"command":"load","expected_revision":0,"path":"missing.json"}),
        json!({"command":"precise_load","expected_revision":0,"path":"missing.json"}),
    ] {
        let response = c.send(request);
        assert_eq!(response["ok"], false);
        assert!(
            response["error"]
                .as_str()
                .unwrap()
                .contains("asset document active")
        );
        assert_eq!(response["revision"], 2);
    }
    assert_eq!(c.ok(json!({"command":"asset_inspect"}))["revision"], 2);
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts/local")
            .join(format!(
                "local-parts-cli-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[test]
fn local_parts_native_roundtrip_reuses_meshes_and_preserves_placements_in_glb() {
    let scratch = Scratch::new();
    let native = scratch.0.join("asset.json");
    let glb = scratch.0.join("asset.glb");
    let mut c = Client::reference();
    create(&mut c);
    let initial = c.ok(json!({"command":"asset_assemble"}));
    assert_eq!(initial["assembly"]["parts"].as_object().unwrap().len(), 2);
    assert_eq!(
        initial["assembly"]["instances"].as_array().unwrap().len(),
        3
    );
    assert_eq!(
        initial["assembly"]["instances"][1]["frame"]["translation"],
        json!([10.75, 0., 0.])
    );
    c.ok(json!({"command":"asset_save","path":native}));
    let mut reopened = Client::reference();
    let loaded = reopened.ok(json!({"command":"asset_load","expected_revision":0,"path":native}));
    assert_eq!(loaded["asset_id"], initial["asset_id"]);
    assert_eq!(loaded["revision"], 1);
    assert_eq!(reopened.ok(json!({"command":"asset_assemble"})), initial);
    assert_eq!(mesh(&mut reopened, "trim"), mesh(&mut c, "trim"));
    let exported = reopened.ok(json!({"command":"asset_export_glb","path":glb}));
    assert_eq!(exported["parts"], 2);
    assert_eq!(exported["instances"], 3);
    assert_eq!(exported["executor"], "cpu_export");
    let bytes = std::fs::read(glb).unwrap();
    assert_eq!(&bytes[..4], b"glTF");
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf: Value = serde_json::from_slice(&bytes[20..20 + json_len]).unwrap();
    assert_eq!(gltf["meshes"].as_array().unwrap().len(), 2);
    let nodes = gltf["nodes"].as_array().unwrap();
    let left = nodes.iter().find(|n| n["name"] == "trim_left").unwrap();
    let right = nodes.iter().find(|n| n["name"] == "trim_right").unwrap();
    assert_eq!(left["mesh"], right["mesh"]);
    assert_eq!(left["matrix"][12], 10.75);
    assert_eq!(right["matrix"][12], 9.25);
    reopened.ok(json!({"command":"asset_apply","request_id":"after-load","expected_revision":1,"commands":[
        {"command":"edit_part","part":"trim","commands":[{"command":"set_parameters","values":{"width":1.}}]}
    ]}));
    assert_local_bounds(&mesh(&mut reopened, "trim"), 1.);
    reopened.ok(json!({"command":"asset_undo","expected_revision":2}));
    assert_local_bounds(&mesh(&mut reopened, "trim"), 2.);
    let revision = reopened.ok(json!({"command":"asset_inspect"}))["revision"]
        .as_u64()
        .unwrap();
    reopened.ok(json!({"command":"asset_redo","expected_revision":revision}));
    assert_local_bounds(&mesh(&mut reopened, "trim"), 1.);
    assert_eq!(
        reopened.ok(json!({"command":"asset_inspect"}))["instances"],
        instances()
    );
}

#[test]
fn local_parts_entry_rejects_existing_sources_precise_state_and_pending_previews() {
    let mut ordinary = Client::reference();
    ordinary.ok(json!({"command":"apply","request_id":"ordinary","expected_revision":0,"commands":[{"command":"define_program","program":program()}]}));
    let before = ordinary.ok(json!({"command":"get_mesh"}));
    for command in ["asset_begin", "asset_load"] {
        let mut request = json!({"command":command,"expected_revision":1});
        if command == "asset_load" {
            request["path"] = json!("missing.json");
        }
        let response = ordinary.send(request);
        assert_eq!(response["ok"], false);
        assert!(
            response["error"]
                .as_str()
                .unwrap()
                .contains("empty ordinary session")
        );
    }
    assert_eq!(ordinary.ok(json!({"command":"get_mesh"})), before);
    let mut precise = Client::reference();
    precise.ok(json!({"command":"precise_begin","expected_revision":0}));
    let response = precise.send(json!({"command":"asset_begin","expected_revision":0}));
    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("precise document active")
    );
    let mut preview = Client::reference();
    let pending = preview.ok(json!({"command":"prepare","request_id":"pending","expected_revision":0,"commands":[{"command":"define_program","program":program()}]}));
    let response = preview.send(json!({"command":"asset_begin","expected_revision":0}));
    assert_eq!(response["ok"], false);
    assert!(
        response["error"]
            .as_str()
            .unwrap()
            .contains("pending previews")
    );
    preview.ok(json!({"command":"commit","token":pending["token"]}));
}

fn expression(name: &str) -> Value {
    json!({"kind":"reference","name":name})
}
fn literal(value: f64) -> Value {
    json!({"kind":"literal","value":value})
}
fn parametric_definition() -> Value {
    json!({
        "parameters":{"width":{"value":2.,"min":0.5,"max":10.}},
        "derived":{
            "double":{"kind":"multiply","left":expression("width"),"right":literal(2.)},
            "top":{"kind":"add","left":expression("width"),"right":literal(1.)}
        },
        "bindings":[
            {"kind":"part_parameter","part":"shell","parameter":"width","value":expression("width")},
            {"kind":"instance_translation","instance":"trim_left","value":[expression("double"),literal(0.),literal(0.)],"tolerance":1e-6},
            {"kind":"socket_translation","part":"shell","socket":"top","value":[literal(0.),literal(0.),expression("top")],"tolerance":1e-6}
        ]
    })
}
fn create_parametric(c: &mut Client) -> Value {
    c.ok(json!({"command":"asset_begin","expected_revision":0}));
    let mut placed = instances();
    placed[1]["placement"]["frame"]["translation"][0] = json!(4.);
    placed.as_array_mut().unwrap().push(json!({
        "name":"snapped","part":"trim",
        "placement":{"kind":"snap","target_instance":"shell_instance","target_socket":"top","source_socket":"origin"}
    }));
    c.ok(json!({"command":"asset_apply","request_id":"parametric-sources","expected_revision":0,"commands":[
        {"command":"define_part","name":"shell","program":program(),"sockets":{"top":{"translation":[0.,0.,0.],"rotation":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]}}},
        {"command":"define_part","name":"trim","program":program(),"sockets":{"origin":{"translation":[0.,0.,0.],"rotation":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]}}},
        {"command":"set_instances","instances":placed},
        {"command":"set_parametric","definition":parametric_definition()}
    ]}))
}
fn shared_update(value: f64) -> Value {
    json!({"command":"set_asset_parameters","values":{"width":value}})
}
fn assembled_translation(assembly: &Value, instance: &str) -> Value {
    assembly["assembly"]["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["name"] == instance)
        .unwrap()["frame"]["translation"]
        .clone()
}

#[test]
fn parametric_assets_discover_preview_and_update_only_affected_sources() {
    let scratch = Scratch::new();
    let native = scratch.0.join("preview-before.json");
    let native_after = scratch.0.join("preview-after.json");
    let mut c = Client::reference();
    create_parametric(&mut c);
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(caps["local_parts"]["preview_permitted"], true);
    assert_eq!(
        caps["local_parts"]["parametric"]["capability"],
        "parametric_local_parts_v1"
    );
    let description = c.ok(json!({"command":"describe_command","command_name":"asset_preview"}));
    assert_eq!(description["execution"]["read_only"], true);
    assert_eq!(description["execution"]["published"], false);
    assert_eq!(description["asset_scope"]["permitted"], true);
    assert!(
        description["request_schema"]["properties"]
            .get("request_id")
            .is_none()
    );
    for field in ["request_schema", "result_payload_schema"] {
        assert_schema_refs(&description[field], &description[field]);
    }
    let prepare = c.ok(json!({"command":"describe_command","command_name":"prepare"}));
    assert_eq!(prepare["asset_scope"]["permitted"], false);
    let apply = c.ok(json!({"command":"describe_command","command_name":"asset_apply"}));
    let shape = apply["request_schema"].to_string();
    for expected in [
        "set_parametric",
        "set_asset_parameters",
        "socket_translation",
        "tolerance",
    ] {
        assert!(shape.contains(expected), "missing {expected}");
    }
    let schema = c.ok(json!({"command":"schema"}));
    assert!(
        schema["schemas"]["request"]
            .to_string()
            .contains("asset_preview")
    );
    let before = c.ok(json!({"command":"asset_inspect"}));
    assert_eq!(before["parametric"], parametric_definition());
    assert_eq!(before["evaluated_parameters"]["double"], 4.);
    assert_eq!(
        before["dependency_graph"]["derived:double"],
        json!(["width"])
    );
    let shell = mesh(&mut c, "shell");
    let trim = mesh(&mut c, "trim");
    let assembly = c.ok(json!({"command":"asset_assemble"}));
    c.ok(json!({"command":"asset_save","path":native}));
    assert_eq!(
        assembled_translation(&assembly, "trim_left"),
        json!([4., 0., 0.])
    );
    assert_eq!(
        assembled_translation(&assembly, "snapped"),
        json!([10., 0., 3.])
    );
    let preview = c.ok(
        json!({"command":"asset_preview","expected_revision":1,"commands":[shared_update(3.)]}),
    );
    assert_eq!(preview["valid"], true, "{preview}");
    assert_eq!(preview["backend"], "explicit-reference");
    assert_eq!(preview["revision"], 1);
    assert_eq!(preview["changes"]["affected_parts"], json!(["shell"]));
    assert_eq!(preview["changes"]["changed_sockets"], json!(["shell.top"]));
    for moved in ["trim_left", "snapped"] {
        assert!(
            preview["changes"]["moved_instances"]
                .as_array()
                .unwrap()
                .contains(&json!(moved))
        );
    }
    assert!(preview.get("token").is_none());
    assert!(preview.get("request_id").is_none());
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    assert_eq!(mesh(&mut c, "shell"), shell);
    assert_eq!(mesh(&mut c, "trim"), trim);
    assert_eq!(c.ok(json!({"command":"asset_assemble"})), assembly);
    let stale = c.ok(
        json!({"command":"asset_preview","expected_revision":0,"commands":[shared_update(3.)]}),
    );
    assert_eq!(stale["valid"], false);
    assert_eq!(stale["diagnostic"]["code"], "stale_revision");
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    c.ok(json!({"command":"asset_save","path":native_after}));
    assert_eq!(
        std::fs::read(native).unwrap(),
        std::fs::read(native_after).unwrap(),
        "preview must preserve native history and request ledger bytes"
    );
    let changed = c.ok(json!({"command":"asset_apply","request_id":"shared-width","expected_revision":1,"commands":[shared_update(3.)]}));
    assert_eq!(changed["revision"], 2);
    assert_local_bounds(&mesh(&mut c, "shell"), 3.);
    assert_eq!(mesh(&mut c, "trim")["mesh"], trim["mesh"]);
    assert_eq!(mesh(&mut c, "trim")["part_revision"], trim["part_revision"]);
    let after = c.ok(json!({"command":"asset_inspect"}));
    assert_eq!(
        after["parts"]["shell"]["sockets"]["top"]["translation"],
        json!([0., 0., 4.])
    );
    let assembly = c.ok(json!({"command":"asset_assemble"}));
    assert_eq!(
        assembled_translation(&assembly, "trim_left"),
        json!([6., 0., 0.])
    );
    assert_eq!(
        assembled_translation(&assembly, "snapped"),
        json!([10., 0., 4.])
    );
}

#[test]
fn parametric_assets_reject_invalid_updates_atomically_and_reopen_natively() {
    let scratch = Scratch::new();
    let native = scratch.0.join("parametric.json");
    let mut c = Client::reference();
    create_parametric(&mut c);
    c.ok(json!({"command":"asset_apply","request_id":"good-width","expected_revision":1,"commands":[shared_update(3.)]}));
    let before = c.ok(json!({"command":"asset_inspect"}));
    let shell = mesh(&mut c, "shell");
    let trim = mesh(&mut c, "trim");
    let assembly = c.ok(json!({"command":"asset_assemble"}));
    // The shared parameter allows 5, but the bound part's ordinary width allows at most 4.
    let preview = c.ok(
        json!({"command":"asset_preview","expected_revision":2,"commands":[shared_update(5.)]}),
    );
    assert_eq!(preview["valid"], false);
    assert_eq!(preview["diagnostic"]["part"], "shell");
    assert!(preview["diagnostic"]["source"].is_object(), "{preview}");
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    let rejected = c.send(json!({"command":"asset_apply","request_id":"invalid-width","expected_revision":2,"commands":[shared_update(5.)]}));
    assert_eq!(rejected["ok"], false);
    assert_eq!(rejected["revision"], 2);
    assert_eq!(rejected["diagnostic"]["code"], "asset_part_failed");
    assert_eq!(rejected["diagnostic"]["part"], "shell");
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    assert_eq!(mesh(&mut c, "shell"), shell);
    assert_eq!(mesh(&mut c, "trim"), trim);
    assert_eq!(c.ok(json!({"command":"asset_assemble"})), assembly);
    c.ok(json!({"command":"asset_save","path":native}));
    let mut reopened = Client::reference();
    assert_eq!(
        reopened.ok(json!({"command":"asset_load","expected_revision":0,"path":native})),
        before
    );
    assert_eq!(reopened.ok(json!({"command":"asset_assemble"})), assembly);
    let history = reopened.ok(json!({"command":"asset_undo","expected_revision":2}));
    assert_eq!(history["evaluated_parameters"]["width"], 2.);
    assert_eq!(history["parametric"], parametric_definition());
    assert_local_bounds(&mesh(&mut reopened, "shell"), 2.);
    let redone =
        reopened.ok(json!({"command":"asset_redo","expected_revision":history["revision"]}));
    assert_eq!(redone["evaluated_parameters"]["width"], 3.);
    assert_eq!(redone["dependency_graph"], before["dependency_graph"]);
    assert_local_bounds(&mesh(&mut reopened, "shell"), 3.);
}

#[test]
fn prepared_asset_commit_discard_and_retry_are_guarded() {
    let mut c = Client::reference();
    create(&mut c);
    for name in ["asset_prepare", "asset_commit", "asset_discard"] {
        let d = c.ok(json!({"command":"describe_command","command_name":name}));
        assert!(d["result_payload_schema"].is_object(), "{d}");
    }
    let commands = json!([{"command":"set_instances","instances":instances()}]);
    let preview =
        c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":commands}));
    let prepared =
        c.ok(json!({"command":"asset_prepare","expected_revision":1,"commands":commands}));
    assert_eq!(prepared["preview"], preview);
    assert_eq!(c.ok(json!({"command":"asset_inspect"}))["revision"], 1);
    assert_eq!(
        c.send(json!({"command":"asset_prepare","expected_revision":1,"commands":commands}))["ok"],
        false
    );
    let mut other = Client::reference();
    create(&mut other);
    let other_prepared =
        other.ok(json!({"command":"asset_prepare","expected_revision":1,"commands":commands}));
    assert_ne!(prepared["token"], other_prepared["token"]);
    assert_eq!(
        other.send(
            json!({"command":"asset_commit","token":prepared["token"],"request_id":"foreign"})
        )["ok"],
        false
    );
    assert_eq!(
        other.send(json!({"command":"asset_discard","token":prepared["token"]}))["ok"],
        false
    );
    let token = &prepared["token"];
    let committed = c.ok(json!({"command":"asset_commit","token":token,"request_id":"prepared"}));
    assert_eq!(committed["revision"], 2);
    assert_eq!(
        c.ok(json!({"command":"asset_commit","token":token,"request_id":"prepared"})),
        committed
    );
    assert_eq!(
        c.send(json!({"command":"asset_commit","token":token,"request_id":"different"}))["ok"],
        false
    );
    assert_eq!(
        c.send(json!({"command":"asset_discard","token":token}))["ok"],
        false
    );
    let stale = c.ok(json!({"command":"asset_prepare","expected_revision":2,"commands":commands}));
    c.ok(json!({"command":"asset_apply","expected_revision":2,"request_id":"intervening","commands":commands}));
    assert_eq!(
        c.send(json!({"command":"asset_commit","token":stale["token"],"request_id":"stale"}))["ok"],
        false
    );
    assert_eq!(
        c.ok(json!({"command":"asset_discard","token":stale["token"]}))["discarded"],
        true
    );
    assert_eq!(
        c.send(json!({"command":"asset_commit","token":stale["token"],"request_id":"stale"}))["ok"],
        false
    );
    assert_eq!(
        c.ok(json!({"command":"asset_commit","token":token,"request_id":"prepared"})),
        committed
    );
    assert_eq!(c.ok(json!({"command":"asset_inspect"}))["revision"], 3);
    let next = c.ok(json!({"command":"asset_prepare","expected_revision":3,"commands":commands}));
    assert_eq!(
        c.send(json!({"command":"asset_commit","token":next["token"],"request_id":"prepared"}))["ok"],
        false
    );
    c.ok(json!({"command":"asset_commit","token":next["token"],"request_id":"next"}));
    assert_eq!(
        c.ok(json!({"command":"asset_commit","token":token,"request_id":"prepared"})),
        committed
    );
}

#[path = "local_parts/compact_detail.rs"]
mod compact_detail;

#[path = "local_parts/part_program.rs"]
mod part_program;
