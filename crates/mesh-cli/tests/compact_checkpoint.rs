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
fn reference_compact_full_checkpoint_discovers_and_reopens_history_and_replay() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/local")
        .join(format!("compact-checkpoint-cli-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let compact_path = directory.join("full.compact.json");
    let pretty_path = directory.join("full.pretty.json");
    let mut client = Client::reference();
    let description =
        client.send(json!({"command":"describe_command","command_name":"save_compact"}));
    assert_eq!(description["ok"], true, "{description}");
    assert_eq!(
        description["result"]["checkpoint"]["history_policy"],
        "full"
    );
    assert_eq!(
        description["result"]["checkpoint"]["historical_replay_retained"],
        true
    );
    assert_eq!(
        client.send(json!({"command":"capabilities"}))["result"]["full_history_checkpoint"]["compact_command"],
        "save_compact"
    );
    let box_request = json!({"command":"apply","request_id":"compact-box","expected_revision":0,"commands":[{"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}}]});
    assert_eq!(client.send(box_request.clone())["ok"], true);
    assert_eq!(
        client.send(json!({"command":"select_normal","request_id":"compact-mark","expected_revision":1,"name":"top","normal":[0,0,1],"min_dot":0.99}))["ok"],
        true
    );
    assert_eq!(
        client.send(json!({"command":"undo","expected_revision":2}))["ok"],
        true
    );
    let before = client.send(json!({"command":"inspect"}));
    assert_eq!(before["result"]["revision"], 3);
    assert_eq!(before["result"]["can_undo"], true);
    assert_eq!(before["result"]["can_redo"], true);
    let saved = client.send(json!({"command":"save_compact","path":compact_path}));
    assert_eq!(saved["ok"], true, "{saved}");
    assert_eq!(saved["result"]["history_policy"], "full");
    assert_eq!(saved["result"]["historical_replay_retained"], true);
    assert_eq!(
        client.send(json!({"command":"save","path":pretty_path}))["ok"],
        true
    );
    let compact = std::fs::read_to_string(&compact_path).unwrap();
    let pretty = std::fs::read_to_string(&pretty_path).unwrap();
    assert!(compact.len() < pretty.len());
    assert_eq!(
        serde_json::from_str::<Value>(&compact).unwrap(),
        serde_json::from_str::<Value>(&pretty).unwrap()
    );
    assert_eq!(client.send(json!({"command":"inspect"})), before);
    assert_eq!(
        client.send(
            json!({"command":"save_compact","path":compact_path,"history_policy":"current_state"})
        )["ok"],
        false
    );
    assert_eq!(std::fs::read_to_string(&compact_path).unwrap(), compact);

    let mut reopened = Client::reference();
    assert_eq!(
        reopened.send(json!({"command":"load","path":compact_path,"expected_revision":0}))["ok"],
        true
    );
    assert_eq!(reopened.send(json!({"command":"inspect"})), before);
    let replay = reopened.send(box_request);
    assert_eq!(replay["ok"], true, "{replay}");
    assert_eq!(replay["result"]["receipt"]["replayed"], true);
    assert_eq!(replay["result"]["current_revision"], 3);
    assert_eq!(reopened.send(json!({"command":"inspect"})), before);
    assert_eq!(
        reopened.send(json!({"command":"redo","expected_revision":3}))["ok"],
        true
    );
    assert_eq!(
        reopened.send(json!({"command":"inspect"}))["result"]["selections"]["top"]["entities"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        reopened.send(json!({"command":"undo","expected_revision":4}))["ok"],
        true
    );
    assert_eq!(
        reopened.send(json!({"command":"inspect"}))["result"]["mesh"],
        before["result"]["mesh"]
    );
    std::fs::remove_dir_all(directory).unwrap();
}
