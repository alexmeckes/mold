use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn program() -> Value {
    json!({"version":1,"parameters":{"length":{"value":2,"min":1,"max":3}},"steps":[
        {"name":"sampled","action":{"kind":"define_path","points":[[0.123456789123,0,0],[1.123456789123,0,0],[2.123456789123,1,0]]}},
        {"name":"ideal","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":{"parameter":"length"},"start_curvature":0.125,"end_curvature":0.125,"segments":16}},
        {"name":"body","action":{"kind":"box","size":[0.1,0.2,0.3]}}]})
}
fn query(id: &Value, revision: u64, name: &str, distances: Value) -> Value {
    json!({"command":"asset_inspect_part_path","expected_asset_id":id,"expected_revision":revision,"part":"guide","name":name,"distances":distances})
}
#[test]
fn reference_asset_part_path_preserves_ordinary_report_f64_domains_and_discovery() {
    let mut c = Client::reference();
    let mut ordinary = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_command","command_name":"asset_inspect_part_path","detail":detail}),
        );
        assert_eq!(
            d["source"]["coordinate_space"],
            "part_local; no instance/resource transform or overlay"
        );
        let linked = ok(&mut c, d["next_requests"][0].clone());
        assert_eq!(linked["command"], "asset_inspect_part_program");
        assert_eq!(
            linked["next_requests"][0]["command_name"],
            "asset_inspect_part_path"
        );
        if detail == "full" {
            assert!(d["result_payload_schema"]["properties"]["report"].is_object());
        }
    }
    let begin = ok(
        &mut c,
        json!({"command":"asset_begin","expected_revision":0}),
    );
    let id = begin["asset_id"].clone();
    assert_eq!(c.send(query(&id, 0, "sampled", json!([])))["ok"], false); // no actual guide part
    ok(
        &mut c,
        json!({"command":"asset_apply","expected_revision":0,"request_id":"path-source","commands":[{"command":"define_part","name":"guide","program":program()}]}),
    );
    let before = ok(&mut c, json!({"command":"asset_inspect"}));
    let path = ok(&mut c, query(&id, 1, "sampled", json!([])));
    assert_eq!(path["report"]["samples"], json!([]));
    let mut omitted = query(&id, 1, "sampled", json!([]));
    omitted.as_object_mut().unwrap().remove("distances");
    assert_eq!(ok(&mut c, omitted), path);
    assert_eq!(
        path["report"]["points"][0][0].as_f64().unwrap(),
        0.123456789123
    );
    assert_eq!(path["coordinate_space"], "part_local");
    assert_eq!(path["entity_scope"], "published");
    assert_eq!(path["published"], false);
    let source = ok(
        &mut c,
        json!({"command":"asset_inspect_part_program","expected_asset_id":id,"expected_revision":1,"part":"guide"}),
    );
    assert_eq!(path["document_id"], source["source"]["document_id"]);
    assert_eq!(path["part_revision"], source["source"]["revision"]);
    for (name, parameterization, distances) in [
        ("sampled", None, json!([1., 0., 1., 1.25])),
        ("ideal", None, json!([1., 0., 0.5, 1.])),
        (
            "ideal",
            Some("ideal_clothoid_arclength"),
            json!([2., 0., 1.25, 1.25]),
        ),
    ] {
        let mut actual = query(&id, 1, name, distances.clone());
        let mut prospective = json!({"command":"inspect_program_path","program":program(),"name":name,"distances":distances});
        if let Some(p) = parameterization {
            actual["parameterization"] = json!(p);
            prospective["parameterization"] = json!(p);
        }
        assert_eq!(
            ok(&mut c, actual)["report"],
            ok(&mut ordinary, prospective)["report"]
        );
    }
    // Ordinary failure text/domain must be identical to inspection of the same authored program.
    for (name, distances, parameterization) in [
        ("missing", json!([]), None),
        ("sampled", json!([-0.01]), None),
        ("sampled", json!(vec![0.; 514]), None),
        ("sampled", json!([]), Some("ideal_clothoid_arclength")),
        ("ideal", json!([2.01]), Some("ideal_clothoid_arclength")),
    ] {
        let mut actual = query(&id, 1, name, distances.clone());
        let mut prospective = json!({"command":"inspect_program_path","program":program(),"name":name,"distances":distances});
        if let Some(p) = parameterization {
            actual["parameterization"] = json!(p);
            prospective["parameterization"] = json!(p);
        }
        let a = c.send(actual);
        let b = ordinary.send(prospective);
        assert_eq!(a["ok"], false, "{a}");
        assert_eq!(a["error"], b["error"]);
    }
    let mut wrong = query(&id, 0, "sampled", json!([]));
    wrong["expected_asset_id"] = json!("other");
    assert!(
        c.send(wrong)["error"]
            .as_str()
            .unwrap()
            .contains("another asset")
    );
    assert_eq!(c.send(query(&id, 0, "sampled", json!([])))["ok"], false);
    let mut missing = query(&id, 1, "sampled", json!([]));
    missing["part"] = json!("missing");
    assert_eq!(c.send(missing)["ok"], false);
    assert_eq!(ok(&mut c, json!({"command":"asset_inspect"})), before);
}
#[test]
fn reference_asset_part_path_reads_published_source_not_pending_candidate_and_rejects_wrong_sessions()
 {
    for precise in [false, true] {
        let mut c = Client::reference();
        if precise {
            ok(
                &mut c,
                json!({"command":"precise_begin","expected_revision":0}),
            );
        }
        assert_eq!(
            c.send(query(&json!("none"), 0, "ideal", json!([])))["ok"],
            false
        );
    }
    let mut c = Client::reference();
    let begin = ok(
        &mut c,
        json!({"command":"asset_begin","expected_revision":0}),
    );
    let id = begin["asset_id"].clone();
    ok(
        &mut c,
        json!({"command":"asset_apply","expected_revision":0,"request_id":"seed","commands":[{"command":"define_part","name":"guide","program":program()}]}),
    );
    let mut q = query(&id, 1, "ideal", json!([0., 1., 2.]));
    q["parameterization"] = json!("ideal_clothoid_arclength");
    let published = ok(&mut c, q.clone());
    let prepared = ok(
        &mut c,
        json!({"command":"asset_prepare","expected_revision":1,"commands":[{"command":"edit_part","part":"guide","commands":[{"command":"set_parameters","values":{"length":2.5}}]}]}),
    );
    assert_eq!(ok(&mut c, q.clone()), published);
    let mut failed = q.clone();
    failed["expected_revision"] = json!(0);
    assert_eq!(c.send(failed)["ok"], false);
    // Reads and failures preserve the pending token for actual publication.
    ok(
        &mut c,
        json!({"command":"asset_commit","token":prepared["token"],"request_id":"private-edit"}),
    );
    assert_eq!(c.send(q.clone())["ok"], false);
    q["expected_revision"] = json!(2);
    let edited = ok(&mut c, q);
    assert_eq!(edited["report"]["length"], 2.5);
    assert_ne!(edited["part_revision"], published["part_revision"]);
}
