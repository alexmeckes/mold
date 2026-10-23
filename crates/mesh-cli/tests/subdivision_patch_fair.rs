use std::{
    fs,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};
#[test]
fn reference_fairing_example_and_read_only_revision_guard() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let local = root.join("artifacts/local");
    fs::create_dir_all(&local).unwrap();
    let dir = local.join(format!(
        "fairing-cli-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let mut input = include_str!("../../../docs/examples/subdivision-patch-fair.jsonl").to_string();
    input.push_str("{\"command\":\"character_surface\",\"expected_revision\":0,\"request\":{\"kind\":\"inspect_subdivision_patch_fair\",\"selection\":\"fair.patch\",\"params\":{\"strength\":0.9,\"iterations\":256,\"tolerance\":0.00001,\"max_displacement\":0.5}}}\n");
    let input_path = dir.join("input.jsonl");
    let output_path = dir.join("output.jsonl");
    fs::write(&input_path, input).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
        .args(["run", "--reference"])
        .current_dir(&root)
        .stdin(fs::File::open(input_path).unwrap())
        .stdout(fs::File::create(&output_path).unwrap())
        .stderr(Stdio::inherit())
        .status()
        .unwrap();
    assert!(status.success());
    let rows = fs::read_to_string(output_path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 7);
    for row in &rows[..6] {
        assert_eq!(row["ok"], true, "{row}");
    }
    let inspection = &rows[3]["result"];
    assert_eq!(inspection["revision"], 1);
    assert_eq!(inspection["executor"], "cpu-derived-surface");
    let r = &inspection["result"]["report"];
    assert_eq!(r["vertex_samples"], 9);
    assert_eq!(r["edge_samples"], 12);
    assert_eq!(r["converged"], true);
    assert!(r["bending"].as_f64().unwrap() < r["initial_bending"].as_f64().unwrap());
    assert!(r["objective"].as_f64().unwrap() < r["initial_objective"].as_f64().unwrap());
    assert_eq!(rows[6]["ok"], false);
    assert_eq!(rows[6]["revision"], 2);
}
