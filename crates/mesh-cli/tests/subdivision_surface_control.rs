use super::common;
use serde_json::{Value, json};
#[test]
fn reference_discovery_scalar_regeneration_and_revision_guarded_cpu_reports() {
    let mut requests: Vec<Value> =
        include_str!("../../../docs/examples/subdivision-surface-control.jsonl")
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
    for name in [
        "subdivision_surface_handles",
        "subdivision_contour_fit",
        "subdivision_patch_fit",
    ] {
        requests.push(json!({"command":"describe_operation","operation":name}));
    }
    requests.push(json!({"command":"apply","request_id":"sample","expected_revision":2,"commands":[{"command":"bake_program"},{"command":"select_query","name":"sample-face","query":{"kind":"face_bounds","min":[-1.2,-1.2,-1],"max":[0.2,0.2,1],"mode":"contained"}}]}));
    requests.push(json!({"command":"get_mesh"}));
    let sample = json!({"face":"sample-face","corner":2,"triangle":0,"barycentric":[1,0,0]});
    let solver = json!({"regularization":0.01,"iterations":256,"tolerance":0.001,"max_displacement":0.5,"max_error":0.01});
    let handles = json!({"handles":[{"sample":sample,"target":[0,0,0.2]}],"solver":solver});
    let contour = json!({"points":[[0,0,0.2],[1,0,0.2]],"closed":false,"samples":[{"sample":sample,"at":0}],"solver":solver});
    let reference = json!({"mesh":{"vertices":{"1":[-3,-3,0.2],"2":[3,-3,0.2],"3":[3,3,0.2],"4":[-3,3,0.2]},"faces":{"5":{"vertices":[1,2,3,4],"hole_starts":[],"material":0,"corner_uvs":[[0,0],[1,0],[1,1],[0,1]],"quad_diagonal":null}},"edges":{"6":{"vertices":[1,2],"seam":false,"crease":0},"7":{"vertices":[2,3],"seam":false,"crease":0},"8":{"vertices":[3,4],"seam":false,"crease":0},"9":{"vertices":[1,4],"seam":false,"crease":0}},"next_id":10},"faces":[5],"max_distance":0.5});
    // Patch projection uses a frozen, explicitly selected reference snapshot.
    let patch = json!({"reference":reference,"samples":[sample],"solver":solver});
    for (kind, params) in [
        ("inspect_subdivision_surface_handles", handles.clone()),
        ("inspect_subdivision_contour_fit", contour),
        ("inspect_subdivision_patch_fit", patch),
    ] {
        requests.push(json!({"command":"character_surface","expected_revision":3,"request":{"kind":kind,"selection":"control.patch","params":params}}));
    }
    requests.push(json!({"command":"character_surface","expected_revision":2,"request":{"kind":"inspect_subdivision_surface_handles","selection":"control.patch","params":handles}}));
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
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row["ok"], i != 13, "request {i}: {row}");
    }
    for row in &rows[10..13] {
        assert_eq!(row["result"]["executor"], "cpu-derived-surface");
    }
    assert_eq!(rows[9]["result"], rows[14]["result"]);
}

#[test]
fn sample_positions_are_named_revision_guarded_and_match_planar_subdivision() {
    let mut define: Value = serde_json::from_str(
        include_str!("../../../docs/examples/subdivision-surface-control.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    define["commands"][0]["program"]["steps"]
        .as_array_mut()
        .unwrap()
        .pop();
    let sample = json!({"face":"sample-face","corner":2,"triangle":0,"barycentric":[1,0,0]});
    let requests = vec![
        define,
        json!({"command":"apply","request_id":"sample","expected_revision":1,"commands":[{"command":"bake_program"},{"command":"select_query","name":"sample-face","query":{"kind":"face_bounds","min":[-1,-1,-1],"max":[0,0,1],"mode":"contained"}}]}),
        json!({"command":"get_mesh"}),
        json!({"command":"character_surface","expected_revision":2,"request":{"kind":"sample_subdivision_surface","samples":[sample]}}),
        json!({"command":"character_surface","expected_revision":1,"request":{"kind":"sample_subdivision_surface","samples":[sample]}}),
        json!({"command":"character_surface","expected_revision":2,"request":{"kind":"sample_subdivision_surface","samples":[]}}),
        json!({"command":"get_mesh"}),
    ];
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
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row["ok"], i != 4 && i != 5, "request {i}: {row}");
    }
    assert_eq!(rows[3]["result"]["executor"], "cpu-derived-surface");
    assert_eq!(rows[3]["result"]["result"]["points"], json!([[0., 0., 0.]]));
    assert_eq!(rows[3]["result"]["result"]["subdivision_levels"], 1);
    assert_eq!(rows[2]["result"], rows[6]["result"]);
}
