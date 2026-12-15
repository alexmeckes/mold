use super::{Client, Scratch, Value, create, json, program};

fn compact(c: &mut Client) -> Value {
    c.ok(json!({"command":"asset_inspect","detail":"compact"}))
}
fn assert_compact_matches_full(small: &Value, full: &Value) {
    for key in [
        "asset_id", "revision", "can_undo", "can_redo", "geometry", "backend",
    ] {
        assert_eq!(small[key], full[key], "{key}");
    }
    for (count, array) in [
        ("instance_count", "instances"),
        ("pattern_count", "patterns"),
        ("group_count", "groups"),
        ("group_instance_count", "group_instances"),
        ("group_pattern_count", "group_patterns"),
    ] {
        assert_eq!(
            small[count].as_u64().unwrap() as usize,
            full[array].as_array().unwrap().len(),
            "{count}"
        );
        assert!(small.get(array).is_none());
    }
    assert_eq!(
        small["part_count"].as_u64().unwrap() as usize,
        full["parts"].as_object().unwrap().len()
    );
    for (name, part) in full["parts"].as_object().unwrap() {
        let summary = &small["parts"][name];
        for key in ["document_id", "revision", "vertices", "edges", "faces"] {
            assert_eq!(summary[key], part[key], "{name}.{key}");
        }
        if part["program"].is_null() {
            assert!(summary.get("program").is_none());
        } else {
            assert_eq!(
                summary["program"]["step_count"].as_u64().unwrap() as usize,
                part["program"]["steps"].as_array().unwrap().len()
            );
            assert_eq!(
                summary["program"]["parameter_count"].as_u64().unwrap() as usize,
                part["program"]["parameters"].as_object().unwrap().len()
            );
        }
        for excluded in [
            "outputs",
            "selections",
            "components",
            "sockets",
            "pivot",
            "mesh",
        ] {
            assert!(summary.get(excluded).is_none());
        }
    }
    for excluded in [
        "parametric",
        "evaluated_parameters",
        "dependency_graph",
        "authored_instances",
        "path_patterns",
        "surface_sockets",
    ] {
        assert!(small.get(excluded).is_none());
    }
}
fn frame() -> Value {
    json!({"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
#[test]
fn asset_compact_detail_empty_edited_and_full_defaults_are_compatible() {
    let mut c = Client::reference();
    assert_eq!(
        c.send(json!({"command":"asset_inspect","detail":"compact"}))["ok"],
        false
    );
    let begun = c.ok(json!({"command":"asset_begin","expected_revision":0}));
    assert_eq!(
        begun,
        c.ok(json!({"command":"asset_inspect","detail":"full"}))
    );
    let empty = compact(&mut c);
    assert_compact_matches_full(&empty, &begun);
    assert_eq!(empty["part_count"], 0);
    assert_eq!(empty["instance_count"], 0);
    let mut populated = Client::reference();
    create(&mut populated);
    let full = populated.ok(json!({"command":"asset_inspect"}));
    assert_eq!(
        full,
        populated.ok(json!({"command":"asset_inspect","detail":"full"}))
    );
    assert_compact_matches_full(&compact(&mut populated), &full);
    populated.ok(json!({"command":"asset_apply","expected_revision":1,"request_id":"varied-counts","commands":[
        {"command":"edit_part","part":"shell","commands":[{"command":"set_parameters","values":{"width":3}}]},
        {"command":"edit_part","part":"trim","commands":[{"command":"bake_program"}]},
        {"command":"set_patterns","patterns":[{"name":"copies","part":"trim","base_frame":frame(),"tolerance":1e-6,
            "pattern":{"kind":"linear","count":{"kind":"literal","value":2},"spacing":[{"kind":"literal","value":5},{"kind":"literal","value":0},{"kind":"literal","value":0}]}}]},
        {"command":"set_groups","groups":[{"name":"unit","origin":frame(),"sockets":{},"members":[{"kind":"instance","name":"shell_instance"}],"tolerance":1e-6}]},
        {"command":"set_group_instances","instances":[{"name":"root","group":"unit","placement":{"kind":"frame","frame":frame()}}]},
        {"command":"set_group_patterns","patterns":[{"name":"group_copies","group":"unit","base_frame":frame(),"tolerance":1e-6,
            "pattern":{"kind":"linear","count":{"kind":"literal","value":2},"spacing":[{"kind":"literal","value":10},{"kind":"literal","value":0},{"kind":"literal","value":0}]}}]}
    ]}));
    let full = populated.ok(json!({"command":"asset_inspect"}));
    let small = compact(&mut populated);
    assert_compact_matches_full(&small, &full);
    assert_eq!(small["part_count"], 2);
    assert_eq!(small["instance_count"], 5);
    assert_eq!(small["pattern_count"], 1);
    assert_eq!(small["group_count"], 1);
    assert_eq!(small["group_instance_count"], 1);
    assert_eq!(small["group_pattern_count"], 1);
    assert_eq!(
        small["parts"]["shell"]["program"],
        json!({"step_count":1,"parameter_count":1})
    );
    assert!(small["parts"]["trim"].get("program").is_none());
    assert_eq!(
        populated.send(json!({"command":"asset_inspect","detail":"summary"}))["ok"],
        false
    );
    assert_eq!(compact(&mut populated), small);
    // Undo/redo still return their original complete shape.
    let undo = populated.ok(json!({"command":"asset_undo","expected_revision":2}));
    assert!(undo["instances"].is_array());
    let redo = populated.ok(json!({"command":"asset_redo","expected_revision":3}));
    assert!(redo["instances"].is_array());
}
#[test]
fn asset_compact_detail_load_native_validation_stale_and_failure_rollback() {
    let scratch = Scratch::new();
    let native = scratch.0.join("compact.asset.json");
    let bad = scratch.0.join("corrupt.asset.json");
    let mut c = Client::reference();
    create(&mut c);
    c.ok(json!({"command":"asset_save","path":native}));
    let full = c.ok(json!({"command":"asset_inspect"}));
    let before = compact(&mut c);
    for detail in [None, Some("full"), Some("compact")] {
        let mut fresh = Client::reference();
        let mut request = json!({"command":"asset_load","expected_revision":0,"path":native});
        if let Some(detail) = detail {
            request["detail"] = json!(detail);
        }
        let loaded = fresh.ok(request);
        if detail == Some("compact") {
            assert_eq!(loaded, before);
            assert_eq!(loaded, compact(&mut fresh));
        } else {
            assert_eq!(loaded, full);
        }
    }
    let prepared = c.ok(json!({"command":"asset_prepare","expected_revision":1,"commands":[
        {"command":"edit_part","part":"shell","commands":[{"command":"set_parameters","values":{"width":2.5}}]}
    ]}));
    assert_eq!(compact(&mut c), before);
    assert_eq!(
        c.send(
            json!({"command":"asset_load","expected_revision":0,"path":native,"detail":"compact"})
        )["ok"],
        false
    );
    std::fs::write(&bad, "{\"malformed_native\":true}").unwrap();
    assert_eq!(
        c.send(json!({"command":"asset_load","expected_revision":1,"path":bad,"detail":"compact"}))
            ["ok"],
        false
    );
    assert_eq!(
        c.send(
            json!({"command":"asset_load","expected_revision":1,"path":native,"detail":"summary"})
        )["ok"],
        false
    );
    assert_eq!(compact(&mut c), before);
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), full);
    // Failed loads preserve the prepared candidate; successful load consumes scope.
    c.ok(json!({"command":"asset_commit","token":prepared["token"],"request_id":"still-live"}));
    let edited = compact(&mut c);
    assert_eq!(edited["revision"], 2);
    assert_ne!(
        edited["parts"]["shell"]["revision"],
        before["parts"]["shell"]["revision"]
    );
    assert_eq!(
        c.ok(
            json!({"command":"asset_load","expected_revision":2,"path":native,"detail":"compact"})
        ),
        before
    );
    assert_eq!(
        c.send(
            json!({"command":"asset_commit","token":prepared["token"],"request_id":"still-live"})
        )["ok"],
        false
    );
    let mut ordinary = Client::reference();
    ordinary.ok(json!({"command":"apply","expected_revision":0,"request_id":"ordinary","commands":[{"command":"define_program","program":program()}]}));
    assert_eq!(
        ordinary.send(
            json!({"command":"asset_load","expected_revision":1,"path":native,"detail":"compact"})
        )["ok"],
        false
    );
}
#[test]
fn asset_compact_detail_command_discovery_publishes_both_typed_shapes() {
    let mut c = Client::reference();
    for name in ["asset_load", "asset_inspect"] {
        for detail in ["compact", "full"] {
            let description =
                c.ok(json!({"command":"describe_command","command_name":name,"detail":detail}));
            assert_eq!(description["response_detail"]["default"], "full");
            assert!(
                description["response_detail"]["compact"]
                    .as_str()
                    .unwrap()
                    .contains("bounded")
            );
            if detail == "full" {
                let schema = &description["result_payload_schema"];
                assert!(schema.to_string().contains("CompactInspection"));
                assert!(schema.to_string().contains("parameter_count"));
                assert!(schema.to_string().contains("Inspection"));
            }
        }
    }
}
