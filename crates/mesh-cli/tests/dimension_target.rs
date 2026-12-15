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
        Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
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

#[test]
fn reference_dimension_target_discovery_saved_copy_and_stale_history_roundtrip() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!(
            "dimension-target-cli-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("target.native.json");
    let retained = directory.join("retained.native.json");
    let mut client = Client::reference();
    let absent = client.send(json!({"command":"read_dimension_target"}));
    assert_eq!(absent["ok"], true, "{absent}");
    assert_eq!(absent["result"]["target"], Value::Null);
    assert_eq!(absent["result"]["target_revision"], Value::Null);
    for command in ["save_with_dimension_target", "read_dimension_target"] {
        let description = client.send(json!({"command":"describe_command","command_name":command}));
        assert_eq!(description["ok"], true, "{description}");
        assert!(description["result"]["result_payload_schema"].is_object());
        assert_eq!(
            description["result"]["result_payload_scope"],
            "complete result object"
        );
    }
    let capability = client.send(json!({"command":"capabilities"}));
    assert_eq!(
        capability["result"]["dimension_target"]["maximum_serialized_bytes"],
        65536
    );
    let schema = client.send(json!({"command":"schema"}));
    assert!(schema["result"]["schemas"]["dimension_target"].is_object());
    let target =
        json!({"kind":"simple_prism","expected":{"width":2.0},"notes":"data only; never execute"});
    let created = client.send(json!({"command":"apply","request_id":"target-box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}}]}));
    assert_eq!(created["ok"], true, "{created}");
    let before = client.send(json!({"command":"inspect"}));
    let saved = client.send(json!({"command":"save_with_dimension_target","path":path,"expected_revision":1,"target":target}));
    assert_eq!(saved["ok"], true, "{saved}");
    assert_eq!(saved["result"]["encoding"], "compact_json");
    assert_eq!(saved["result"]["history_policy"], "full");
    assert_eq!(saved["result"]["historical_replay_retained"], true);
    assert_eq!(client.send(json!({"command":"inspect"})), before);
    assert_eq!(
        client.send(json!({"command":"read_dimension_target"}))["result"]["target"],
        Value::Null
    );
    let bytes = std::fs::read(&path).unwrap();
    for invalid in [
        Value::Null,
        json!([]),
        json!({}),
        json!({"kind":null}),
        json!({"kind":"unknown"}),
        json!({"kind":"simple_prism","large":"x".repeat(65536)}),
    ] {
        let result = client.send(json!({"command":"save_with_dimension_target","path":path,"expected_revision":1,"target":invalid}));
        assert_eq!(result["ok"], false, "{result}");
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
    }
    let stale = client.send(json!({"command":"save_with_dimension_target","path":path,"expected_revision":0,"target":target}));
    assert_eq!(stale["ok"], false, "{stale}");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(
        client.send(json!({"command":"load","path":path,"expected_revision":1}))["ok"],
        true
    );
    let read = client.send(json!({"command":"read_dimension_target"}));
    assert_eq!(
        read["result"]["document_id"],
        saved["result"]["document_id"]
    );
    assert_eq!(read["result"]["revision"], 1);
    assert_eq!(read["result"]["target_revision"], 1);
    assert_eq!(read["result"]["target"], target);
    assert_eq!(
        client.send(json!({"command":"undo","expected_revision":1}))["ok"],
        true
    );
    assert_eq!(
        client.send(json!({"command":"redo","expected_revision":2}))["ok"],
        true
    );
    let read = client.send(json!({"command":"read_dimension_target"}));
    assert_eq!(read["result"]["revision"], 3);
    assert_eq!(read["result"]["target_revision"], 1);
    assert_eq!(read["result"]["target"], target);
    for command in ["save", "save_compact", "save_current"] {
        assert_eq!(
            client.send(json!({"command":command,"path":retained}))["ok"],
            true
        );
        let mut reopened = Client::reference();
        assert_eq!(
            reopened.send(json!({"command":"load","path":retained,"expected_revision":0}))["ok"],
            true
        );
        assert_eq!(
            reopened.send(json!({"command":"read_dimension_target"})),
            read
        );
    }
    let data: Value = serde_json::from_slice(&bytes).unwrap();
    let mut tampered = data;
    tampered["payload"]["dimension_target"]["target"]["expected"]["width"] = json!(3);
    std::fs::write(&path, tampered.to_string()).unwrap();
    assert_eq!(
        client.send(json!({"command":"load","path":path,"expected_revision":3}))["ok"],
        false
    );
    assert_eq!(
        client.send(json!({"command":"read_dimension_target"})),
        read
    );
    std::fs::remove_dir_all(directory).unwrap();
}
