use super::common;
use serde_json::{Value, json};

#[test]
fn form_examples_discover_regenerate_and_read_frames_without_mutation() {
    for example in [
        include_str!("../../../docs/examples/subdivision-directional-handles.jsonl"),
        include_str!("../../../docs/examples/subdivision-frame-fit.jsonl"),
        include_str!("../../../docs/examples/subdivision-view-contour-fit.jsonl"),
    ] {
        let mut requests: Vec<Value> = example
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        let sample = json!({"face":"sample-face","corner":2,"triangle":0,"barycentric":[1,0,0]});
        requests.push(json!({"command":"character_surface","expected_revision":2,"request":{"kind":"sample_subdivision_frames","samples":[sample]}}));
        requests.push(json!({"command":"character_surface","expected_revision":3,"request":{"kind":"sample_subdivision_frames","samples":[]}}));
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
            assert_eq!(row["ok"], i != 9 && i != 10, "{i}: {row}");
        }
        assert_eq!(rows[6]["result"], rows[8]["result"]);
        assert_eq!(rows[6]["result"], rows[11]["result"]);
        assert_eq!(rows[7]["result"]["executor"], "cpu-derived-surface");
        let frame = &rows[7]["result"]["result"]["frames"][0];
        for key in ["normal", "tangent"] {
            let v = frame[key].as_array().unwrap();
            let squared: f64 = v.iter().map(|x| x.as_f64().unwrap().powi(2)).sum();
            assert!((squared - 1.).abs() < 1e-12);
        }
        assert_eq!(frame["triangle"].as_array().unwrap().len(), 3);
    }
}
