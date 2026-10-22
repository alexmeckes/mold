use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
fn run(reference: bool) -> Vec<Value> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mesh-cli"));
    cmd.arg("run");
    if reference {
        cmd.arg("--reference");
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let program: Value = serde_json::from_str(include_str!(
        "../../../artifacts/concave-offsets/offset-program.json"
    ))
    .unwrap();
    let requests = [
        json!({"command":"capabilities"}),
        json!({"command":"schema"}),
        json!({"command":"apply","request_id":"define","expected_revision":0,"commands":[{"command":"define_program","program":program}]}),
        json!({"command":"inspect"}),
        json!({"command":"apply","request_id":"collapse","expected_revision":1,"commands":[{"command":"set_parameters","values":{"distance":1}}]}),
        json!({"command":"inspect"}),
        json!({"command":"apply","request_id":"inward","expected_revision":1,"commands":[{"command":"set_parameters","values":{"distance":-0.125}}]}),
        json!({"command":"inspect"}),
    ];
    {
        let mut input = child.stdin.take().unwrap();
        for request in requests {
            writeln!(input, "{request}").unwrap();
        }
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let replies = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(replies.len(), 8);
    for i in [0, 1, 2, 3, 5, 6, 7] {
        assert_eq!(replies[i]["ok"], true, "{}", replies[i]);
    }
    assert_eq!(replies[4]["ok"], false, "{}", replies[4]);
    assert_eq!(replies[3]["result"], replies[5]["result"]);
    assert!(replies[0].to_string().contains("profile_offset_miter"));
    assert!(replies[1]["result"]["contracts"]["profile_offset_miter"].is_object());
    assert!(replies[3]["result"].to_string().contains("bore"));
    assert_ne!(replies[3]["result"], replies[7]["result"]);
    replies
}
#[test]
fn jsonl_gpu_and_reference_regeneration_reject_collapse_atomically() {
    let expected = run(true);
    let actual = run(false);
    assert_eq!(actual[3]["result"]["mesh"], expected[3]["result"]["mesh"]);
    assert_eq!(actual[7]["result"]["mesh"], expected[7]["result"]["mesh"]);
}
