use super::common;
use serde_json::{Value, json};

fn run(reference: bool) -> Vec<Value> {
    let mut requests: Vec<Value> =
        include_str!("../../../docs/examples/subdivision-topology.jsonl")
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
    requests.extend([
        json!({"command":"capabilities"}),
        json!({"command":"get_mesh"}),
        json!({"command":"character_surface","expected_revision":2,"request":{"kind":"subdivision","levels":2}}),
        json!({"command":"character_surface","expected_revision":1,"request":{"kind":"subdivision","levels":2}}),
        json!({"command":"get_mesh"}),
    ]);
    let output = common::run_jsonl(reference, &requests);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let rows: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), requests.len());
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row["ok"], i != 8, "request {i}: {row}");
    }
    assert_eq!(rows[6]["result"], rows[9]["result"]);
    assert_eq!(rows[7]["result"]["executor"], "cpu-derived-surface");
    let faces = rows[6]["result"]["mesh"]["faces"].as_object().unwrap();
    assert_eq!(faces.len(), 9);
    assert!(
        faces
            .values()
            .all(|f| f["vertices"].as_array().unwrap().len() == 4)
    );
    if reference {
        assert_eq!(rows[5]["result"]["backend"], "explicit-reference");
    } else {
        assert_ne!(rows[5]["result"]["backend"], "explicit-reference");
        assert!(rows[5]["result"]["adapter"].is_object());
    }
    rows
}
#[test]
fn reference_program_discovery_regeneration_and_smooth_preview() {
    run(true);
}
#[test]
fn actual_gpu_program_matches_reference_and_retains_smooth_preview() {
    let reference = run(true);
    let gpu = run(false);
    assert_eq!(reference[6]["result"]["mesh"], gpu[6]["result"]["mesh"]);
    assert_eq!(reference[7]["result"]["result"], gpu[7]["result"]["result"]);
}
