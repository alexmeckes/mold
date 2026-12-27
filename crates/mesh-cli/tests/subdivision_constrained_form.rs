use super::common;
use serde_json::{Value, json};

#[test]
fn constrained_form_examples_discover_and_regenerate_without_hidden_mutation() {
    for example in [
        include_str!("../../../docs/examples/subdivision-joint-fit.jsonl"),
        include_str!("../../../docs/examples/subdivision-constrained-fair.jsonl"),
        include_str!("../../../docs/examples/subdivision-curve-brush.jsonl"),
        include_str!("../../../docs/examples/subdivision-contour-spacing.jsonl"),
    ] {
        let mut requests: Vec<Value> = example
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        requests.push(json!({"command":"character_surface","expected_revision":2,"request":{"kind":"sample_subdivision_frames","samples":[]}}));
        requests.push(json!({"command":"get_mesh"}));
        let output = common::run_jsonl(true, &requests);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let rows: Vec<Value> = String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(rows.len(), requests.len());
        for (i, row) in rows.iter().enumerate() {
            assert_eq!(row["ok"], i != 7, "request {i}: {row}");
        }
        assert_eq!(rows[6]["result"], rows[8]["result"]);
        assert!(!rows[0]["result"]["schemas"]["selection_operation"].is_null());
    }
}
