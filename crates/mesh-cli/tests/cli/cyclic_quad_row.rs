use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/cyclic-quad-row/program.json"
    ))
    .unwrap()
}
fn seam(c: &mut Client) -> f64 {
    let result = ok(c, json!({"command":"get_mesh"}));
    let mesh: mesh_model::PolyMesh = serde_json::from_value(result["mesh"].clone()).unwrap();
    f64::from(
        mesh.vertices
            .values()
            .find(|p| p[0] == 1. && p[1] == 0. && p[2] > 0. && p[2] < 1.)
            .unwrap()[2],
    )
}
#[test]
fn reference_cyclic_quad_row_discovery_public_program_replay_and_selection() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_operation","operation":"profile_quad_row","detail":detail}),
        );
        let text = d.to_string();
        assert!(
            text.contains("cyclic_profile_quad_row_v1") && text.contains("ordering_tolerance"),
            "{text}"
        );
    }
    let found = ok(
        &mut c,
        json!({"command":"search_operations","query":"closed cuff profile"}),
    );
    assert!(found.to_string().contains("profile_quad_row"));
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("seam_anchor")
    );
    let q = json!({"command":"apply","expected_revision":0,"request_id":"cyclic-cuff","commands":[{"command":"define_program","program":fixture()}],"detail":"compact"});
    ok(&mut c, q.clone());
    let replay = ok(&mut c, q);
    assert_eq!(replay["receipt"]["replayed"], true);
    assert!((seam(&mut c) - 0.03).abs() < 1e-8);
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":1,"request_id":"advance","commands":[{"command":"set_parameters","values":{"advance":0.08}}]}),
    );
    assert!((seam(&mut c) - 0.04).abs() < 1e-8);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["params"]["start_anchor"] = json!([1, 0, 0]);
    let rejected=c.send(json!({"command":"apply","expected_revision":2,"request_id":"both-orderings","commands":[{"command":"replace_program","program":bad}]}));
    assert_eq!(rejected["ok"], false);
    assert!(rejected.to_string().contains("exactly one ordering form"));
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    // The same ordinary model edit through public semantic selection; no generated IDs.
    let mut selected = Client::reference();
    let source = fixture()["steps"][0]["action"]["params"].clone();
    let mut params = fixture()["steps"][1]["action"]["operation"]["params"].clone();
    params["profile"][0]["distance"] = json!(0.06);
    params["profile"][4]["distance"] = json!(0.06);
    ok(
        &mut selected,
        json!({"command":"apply","expected_revision":0,"request_id":"selection-cuff","commands":[
            {"command":"operation","operation":{"kind":"indexed_surface","parameters":{"params":source}}},
            {"command":"select_query","name":"cuff_row","query":{"kind":"edge_bounds","min":[-1,-1,0],"max":[1,1,0],"mode":"contained"}},
            {"command":"apply_to_selection","name":"$cuff_row","operation":{"kind":"profile_quad_row","params":params},"output_prefix":"spacing"}
        ]}),
    );
    assert!((seam(&mut selected) - 0.03).abs() < 1e-8);
    ok(
        &mut selected,
        json!({"command":"resolve","name":"spacing.edges.row"}),
    );
}

#[test]
fn reference_cyclic_quad_row_full_schemas_encode_nonnull_ordering_xor() {
    fn expected() -> Value {
        json!([
            {"required":["start_anchor"],"properties":{"start_anchor":{"not":{"type":"null"}},"cyclic":{"type":"null"}}},
            {"required":["cyclic"],"properties":{"cyclic":{"not":{"type":"null"}},"start_anchor":{"type":"null"}}}
        ])
    }
    fn check(value: &Value) -> usize {
        match value {
            Value::Object(object) => {
                let mut found = 0;
                if value["properties"].get("start_anchor").is_some()
                    && value["properties"].get("cyclic").is_some()
                    && value["properties"].get("rails").is_some()
                {
                    assert_eq!(value["oneOf"], expected());
                    let required = value["required"].as_array().unwrap();
                    for name in [
                        "anchor_tolerance",
                        "rails",
                        "profile",
                        "taper_length",
                        "max_distance",
                    ] {
                        assert!(
                            required.contains(&json!(name)),
                            "lost independent required field {name}"
                        );
                    }
                    found += 1;
                }
                found + object.values().map(check).sum::<usize>()
            }
            Value::Array(array) => array.iter().map(check).sum(),
            _ => 0,
        }
    }
    let mut c = Client::reference();
    let description = ok(
        &mut c,
        json!({"command":"describe_operation","operation":"profile_quad_row","detail":"full"}),
    );
    for name in ["operation", "selection_operation", "program_edit"] {
        assert!(
            check(&description["schemas"][name]) > 0,
            "missing full schema {name}"
        );
    }
    assert!(check(&ok(&mut c, json!({"command":"schema"}))) >= 2);

    // A null Option does not select a form. Match the actual native and Scalar
    // decoders for all absent/null/value combinations, independent of geometry.
    for start in 0..3 {
        for cyclic in 0..3 {
            let mut params = fixture()["steps"][1]["action"]["operation"]["params"].clone();
            let cyclic_value = params.as_object_mut().unwrap().remove("cyclic").unwrap();
            params["profile"][0]["distance"] = json!(0.06);
            params["profile"][4]["distance"] = json!(0.06);
            if start > 0 {
                params["start_anchor"] = if start == 1 {
                    Value::Null
                } else {
                    json!([1, 0, 0])
                };
            }
            if cyclic > 0 {
                params["cyclic"] = if cyclic == 1 {
                    Value::Null
                } else {
                    cyclic_value
                };
            }
            let native: mesh_model::profile_quad_row::Params =
                serde_json::from_value(params.clone()).unwrap();
            let scalar: mesh_document::program_support_rows::Profile =
                serde_json::from_value(params).unwrap();
            let expected = (start == 2) ^ (cyclic == 2);
            assert_eq!(
                native.start_anchor.is_some() ^ native.cyclic.is_some(),
                expected
            );
            assert_eq!(
                scalar.start_anchor.is_some() ^ scalar.cyclic.is_some(),
                expected
            );
        }
    }
}
