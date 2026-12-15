use std::path::Path;

use mesh_model::export_checks::{
    ObjMesh, check_material_intervals, check_material_intervals_path, measure,
};
use serde_json::{Map, Value, json};

fn cube() -> ObjMesh {
    ObjMesh {
        positions: vec![
            [0., 0., 0.],
            [1., 0., 0.],
            [1., 1., 0.],
            [0., 1., 0.],
            [0., 0., 1.],
            [1., 0., 1.],
            [1., 1., 1.],
            [0., 1., 1.],
        ],
        triangles: vec![
            [0, 3, 2],
            [0, 2, 1],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ],
    }
}

#[test]
fn material_probes_accept_shared_diagonals_and_reject_coplanar_lines() {
    let mesh = cube();
    let options = json!({"tolerance": 0, "probes": {
        "diagonal_z": {"axis": "Z", "at": [0.5, 0.5], "expected": [[0, 1]]},
        "diagonal_y": {"axis": "Y", "at": [0.5, 0.5], "expected": [[0, 1]]},
        "clear": {"axis": "X", "at": [1.0000000000000002, 0.5], "expected": []}
    }});
    let report = check_material_intervals(&mesh, &options, false).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(
        report["probes"]["diagonal_z"]["actual"],
        json!([[0.0, 1.0]])
    );
    let boundary = json!({"tolerance": 0, "probes": {
        "boundary": {"axis": "Z", "at": [0, 0.5]}}});
    assert!(
        check_material_intervals(&mesh, &boundary, false)
            .unwrap_err()
            .contains("coplanar")
    );
}

#[test]
fn exact_depth_comparisons_preserve_sub_ulp_thickness_and_expectation_error() {
    let mut mesh = cube();
    for vertex in &mut mesh.positions {
        vertex[2] += vertex[0];
    }
    // At this probe the exact top depth is one plus 2^-55, rounded to one.
    let mut options = json!({"tolerance": 0, "probes": {
        "sloped": {"axis": "Z", "at": [2.0_f64.powi(-55), 0.25], "expected": [[2.0_f64.powi(-55), 1.0]]}
    }});
    let report = check_material_intervals(&mesh, &options, false).unwrap();
    assert_eq!(
        report["probes"]["sloped"]["actual"],
        options["probes"]["sloped"]["expected"]
    );
    assert_eq!(report["ok"], false);
    options["tolerance"] = json!(2.0_f64.powi(-55));
    assert_eq!(
        check_material_intervals(&mesh, &options, false).unwrap()["ok"],
        true
    );

    let wedge = ObjMesh {
        positions: vec![[0., 0., 1.], [1., 0., 1.], [0., 1., 1.], [1., 0., 2.]],
        triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
    };
    assert!(
        check_material_intervals(&wedge, &options, false)
            .unwrap_err()
            .contains("f64 depths collapse")
    );
}

#[test]
fn batched_probes_retain_authored_order_and_budget_across_batches() {
    let mesh = cube();
    let names: Vec<_> = (0..41)
        .rev()
        .map(|index| format!("probe_{index}"))
        .collect();
    let probes: Map<String, Value> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let upper = if index == 33 { 0.9 } else { 1.0 };
            (
                name.clone(),
                json!({"axis": "Z", "at": [0.2, 0.3], "expected": [[0, upper]]}),
            )
        })
        .collect();
    let mut options = json!({"tolerance": 0, "probes": probes, "probe_order": names});
    assert!(
        check_material_intervals(&mesh, &options, false)
            .unwrap_err()
            .contains("1 to 32")
    );
    let report = check_material_intervals(&mesh, &options, true).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["probe_count"], 41);
    assert_eq!(report["batches"][0]["probe_names"], json!(&names[..32]));
    assert_eq!(report["batches"][1]["probe_names"], json!(&names[32..]));
    assert_eq!(report["batches"][0]["ok"], true);
    assert_eq!(report["batches"][1]["ok"], false);

    // Each batch fits 4096 expected intervals, but the full request exceeds it.
    let intervals: Vec<_> = (0..125).map(|index| [index * 2, index * 2 + 1]).collect();
    for probe in options["probes"].as_object_mut().unwrap().values_mut() {
        probe["expected"] = json!(intervals);
    }
    assert!(
        check_material_intervals(&mesh, &options, true)
            .unwrap_err()
            .contains("expected interval budget")
    );
}

#[test]
fn material_path_checks_validate_before_reading_obj() {
    let path = Path::new("missing-export-check-probes.obj");
    let invalid = json!({"tolerance": 0, "probes": {
        "bad": {"axis": "Q", "at": [0, 0]}
    }});
    let error = check_material_intervals_path(path, &invalid, true).unwrap_err();
    assert_eq!(error, "probe 'bad' axis must be X, Y or Z");
}

fn snapshot() -> Value {
    json!({
        "document_id": "fixture",
        "revision": u64::MAX,
        "mesh": {
            "vertex_details": {},
            "components": 1,
            "euler_characteristic": 2,
            "triangles": 8,
            "boundary_edges": 0,
            "boundary_loops": [],
            "signed_volume": 0.026495998224631404,
            "bounds": {"min": [-1, -1, -1], "max": [1, 1, 1]}
        }
    })
}

#[test]
fn measurement_preserves_signed_volume_conversion_and_failure_details() {
    let snapshot = snapshot();
    let expected = json!({"min": 0.026495999000000003, "max": 0.026496000999999998});
    let policy = json!({"volume": expected});
    let error = measure(&snapshot, &policy, 1.0, None, |_| panic!("no queries")).unwrap_err();
    let actual = 0.026495998224631404;
    assert_eq!(
        error.diagnostic.unwrap(),
        json!({
            "code": "measurement_failed", "check": "signed_volume_m3", "actual": actual,
            "expected": expected, "error": 0.026495999000000003_f64 - actual
        })
    );
    let result = measure(&snapshot, &json!({"components": 1}), 1.1, None, |_| {
        panic!("no queries")
    })
    .unwrap();
    assert_eq!(result["revision"], json!(u64::MAX));
    assert_eq!(
        result["measurements"]["signed_volume_m3"],
        json!(((actual * 1.1) * 1.1) * 1.1)
    );
}

#[test]
fn measurement_checks_query_identity_and_retains_native_hit_evidence() {
    let snapshot = snapshot();
    let policy = json!({"samples": {
        "near": {"kind": "nearest", "point": [0, 0, 6], "distance": {"min": 4, "max": 4}},
        "miss": {"kind": "ray", "origin": [6, 6, 6], "direction": [0, 0, 1], "hit": false}
    }});
    let order = json!(["near", "miss"]);
    let mut count = 0;
    let result = measure(&snapshot, &policy, 2.0, Some(&order), |request| {
        count += 1;
        let hit = if count == 1 {
            assert_eq!(request["command"], "nearest");
            assert_eq!(request["point"], json!([0.0, 0.0, 3.0]));
            json!({"point": [0, 0, 1], "distance": 2, "face": u64::MAX, "approximate": true})
        } else {
            assert_eq!(request["command"], "ray_cast");
            assert_eq!(request["origin"], json!([3.0, 3.0, 3.0]));
            Value::Null
        };
        Ok(json!({"document_id": "fixture", "revision": u64::MAX, "hit": hit}))
    })
    .unwrap();
    assert_eq!(count, 2);
    let near = &result["measurements"]["samples"]["near"]["hit"];
    assert_eq!(near["face"], json!(u64::MAX));
    assert_eq!(near["point_m"], json!([0.0, 0.0, 2.0]));
    assert_eq!(near["distance_m"], 4.0);
    assert_eq!(near["approximate"], true);

    let error = measure(&snapshot, &policy, 2.0, Some(&order), |_| {
        Ok(json!({"document_id": "other", "revision": u64::MAX, "hit": null}))
    })
    .unwrap_err();
    assert!(
        error
            .message
            .contains("query belongs to another document/revision")
    );
}

#[test]
fn material_options_reject_unknown_fields_before_reading() {
    use mesh_model::export_checks::check_material_intervals_path;
    let error = check_material_intervals_path(
        std::path::Path::new("absent.obj"),
        &json!({
            "probes": {"center": {"axis":"Z", "at":[0,0]}}, "tolerance":0, "typo":true
        }),
        false,
    )
    .unwrap_err();
    assert!(error.contains("unknown checker option typo"), "{error}");
}
