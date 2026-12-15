//! Named sampled-resource patterns through the explicit CPU-reference JSONL API.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl Client {
    fn reference() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_mesh-cli"))
            .args(["run", "--reference"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }
    fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }
    fn ok(&mut self, request: Value) -> Value {
        let response = self.send(request);
        assert_eq!(response["ok"], true, "{response}");
        response["result"].clone()
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn literal(value: f64) -> Value {
    json!({"kind":"literal","value":value})
}
fn reference(name: &str) -> Value {
    json!({"kind":"reference","name":name})
}
fn scalar(name: &str) -> Value {
    json!({"parameter":name,"scale":1.,"offset":0.})
}
fn identity() -> Value {
    json!({"translation":[0.,0.,0.],"rotation":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]})
}
fn path_pattern(name: &str, resource: &str, kind: &str) -> Value {
    json!({"name":name,"part":"unit","base_frame":identity(),"tolerance":1e-6,
        "pattern":{"kind":"path","resource":{"part":"rail","name":resource,"kind":kind},
            "distribution":{"kind":"count","count":reference("count")},
            "start_margin":literal(1.),"end_margin":literal(1.),
            "anchor":[0.,0.,0.],"source_forward":[1.,0.,0.],"source_up":[0.,0.,1.],
            "target_up":[0.,0.,1.],"orientation":"fixed_up","roll":literal(0.)}})
}
fn setup(c: &mut Client) {
    c.ok(json!({"command":"asset_begin","expected_revision":0}));
    c.ok(json!({"command":"asset_apply","expected_revision":0,"request_id":"resources","commands":[
        {"command":"define_part","name":"unit","program":{"version":1,"parameters":{"width":{"value":0.5,"min":0.1,"max":2.}},"steps":[
            {"name":"body","action":{"kind":"box","size":[scalar("width"),0.5,0.5]}}
        ]}},
        {"command":"define_part","name":"rail","program":{"version":1,"parameters":{"length":{"value":10.,"min":0.5,"max":20.}},"steps":[
            {"name":"line","action":{"kind":"define_path","points":[[0.,0.,0.],[scalar("length"),0.,0.]]}},
            {"name":"cubic","action":{"kind":"define_curve","spans":[{"control_points":[[0.,10.,0.],[2.,10.,0.],[4.,10.,0.],[6.,10.,0.]],"segments":6}]}},
            {"name":"body","action":{"kind":"box","size":[0.25,0.25,0.25]}}
        ]}},
        {"command":"set_parametric","definition":{"parameters":{
            "count":{"value":3.,"min":0.,"max":1024.},
            "length":{"value":10.,"min":0.5,"max":20.},
            "width":{"value":0.5,"min":0.1,"max":2.}
        },"derived":{},"bindings":[
            {"kind":"part_parameter","part":"rail","parameter":"length","value":reference("length")},
            {"kind":"part_parameter","part":"unit","parameter":"width","value":reference("width")}
        ]}},
        {"command":"set_patterns","patterns":[path_pattern("path_row","line","path"),path_pattern("curve_row","cubic","curve")]}
    ]}));
}
fn inspect(c: &mut Client, revision: u64, pattern: &str) -> Value {
    c.ok(json!({"command":"asset_inspect_path_pattern","expected_revision":revision,"pattern":pattern}))
}
fn update(values: Value) -> Value {
    json!({"command":"set_asset_parameters","values":values})
}
fn assert_refs(schema: &Value, root: &Value) {
    match schema {
        Value::Object(fields) => {
            if let Some(reference) = fields.get("$ref").and_then(Value::as_str) {
                assert!(reference.starts_with('#'), "external reference {reference}");
                assert!(root.pointer(&reference[1..]).is_some(), "{reference}");
            }
            for value in fields.values() {
                assert_refs(value, root);
            }
        }
        Value::Array(values) => {
            for value in values {
                assert_refs(value, root);
            }
        }
        _ => {}
    }
}
fn close(actual: &Value, expected: f64) {
    assert!(
        (actual.as_f64().unwrap() - expected).abs() < 1e-6,
        "{actual} != {expected}"
    );
}

#[test]
fn discovery_exposes_typed_path_patterns_and_revision_guarded_station_inspection() {
    let mut c = Client::reference();
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(
        caps["local_parts"]["patterns"]["path"]["capability"],
        "curve_asset_patterns_v1"
    );
    assert!(
        caps["local_parts"]["patterns"]["kinds"]
            .as_array()
            .unwrap()
            .contains(&json!("path"))
    );
    for command in ["asset_apply", "asset_preview", "asset_inspect_path_pattern"] {
        let description = c.ok(json!({"command":"describe_command","command_name":command}));
        assert_eq!(
            description["request_schema"]["properties"]["command"]["const"],
            command
        );
        for field in ["request_schema", "result_payload_schema"] {
            assert!(description[field].is_object());
            assert_refs(&description[field], &description[field]);
        }
        if command == "asset_apply" {
            let text = description["request_schema"].to_string();
            for field in [
                "resource",
                "distribution",
                "start_margin",
                "end_margin",
                "source_forward",
                "target_up",
                "transported",
            ] {
                assert!(text.contains(field), "missing {field}");
            }
        }
        if command == "asset_inspect_path_pattern" {
            assert_eq!(description["execution"]["read_only"], true);
            assert_eq!(description["execution"]["published"], false);
            assert_eq!(description["execution"]["executor"], "cpu_diagnostic");
        }
    }
    let schema = c.ok(json!({"command":"schema"}));
    assert!(
        schema["schemas"]["request"]
            .to_string()
            .contains("asset_inspect_path_pattern")
    );
    setup(&mut c);
    let before = c.ok(json!({"command":"asset_inspect"}));
    let stale = c.send(
        json!({"command":"asset_inspect_path_pattern","expected_revision":0,"pattern":"path_row"}),
    );
    assert_eq!(stale["ok"], false);
    assert_eq!(stale["diagnostic"]["code"], "stale_revision");
    assert!(stale.get("result").is_none());
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
}

#[test]
fn named_curve_and_path_stations_are_scoped_to_resource_part_and_current_assembly() {
    let mut c = Client::reference();
    setup(&mut c);
    let current = c.ok(json!({"command":"asset_inspect"}));
    let rail = c.ok(json!({"command":"asset_get_mesh","part":"rail"}));
    let unit = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    let assembly = c.ok(json!({"command":"asset_assemble"}));
    for (name, kind, resource, length, distances, y) in [
        ("path_row", "path", "line", 10., [1., 5., 9.], 0.),
        ("curve_row", "curve", "cubic", 6., [1., 3., 5.], 10.),
    ] {
        let report = inspect(&mut c, 1, name);
        assert_eq!(report["asset_id"], current["asset_id"]);
        assert_eq!(report["revision"], 1);
        assert_eq!(report["entity_scope"], "published_asset");
        assert_eq!(report["resource"]["part"], "rail");
        assert_eq!(report["resource"]["kind"], kind);
        assert_eq!(report["resource"]["name"], resource);
        assert_eq!(report["source_document_id"], rail["document_id"]);
        assert_eq!(report["source_revision"], rail["part_revision"]);
        assert_eq!(report["instance_part"], "unit");
        assert_eq!(report["instance_document_id"], unit["document_id"]);
        assert_eq!(report["instance_revision"], unit["part_revision"]);
        close(&report["length"], length);
        for (index, distance) in distances.into_iter().enumerate() {
            let station = &report["stations"][index];
            let instance = format!("{name}[{index}]");
            assert_eq!(station["index"], index);
            assert_eq!(station["instance"], instance);
            close(&station["distance"], distance);
            assert_eq!(station["tangent"], json!([1., 0., 0.]));
            close(&station["position"][0], distance);
            close(&station["position"][1], y);
            close(&station["position"][2], 0.);
            let placed = assembly["assembly"]["instances"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["name"] == instance)
                .unwrap();
            assert_eq!(station["frame"], placed["frame"]);
            assert_eq!(
                current["pattern_membership"][&instance]["index"],
                json!([index])
            );
        }
    }
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), current);
}

#[test]
fn source_and_member_updates_preview_privately_and_publish_atomically() {
    let mut c = Client::reference();
    setup(&mut c);
    let before = c.ok(json!({"command":"asset_inspect"}));
    let old_path = inspect(&mut c, 1, "path_row");
    let old_unit = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    let commands = json!([update(json!({"length":14.,"width":1.,"count":4.}))]);
    let preview =
        c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":commands}));
    assert_eq!(preview["valid"], true, "{preview}");
    assert_eq!(
        preview["changes"]["affected_parts"],
        json!(["rail", "unit"])
    );
    let additions = preview["changes"]["added_instances"].as_array().unwrap();
    assert!(additions.contains(&json!("path_row[3]")));
    assert!(additions.contains(&json!("curve_row[3]")));
    let candidate = &preview["changes"]["path_patterns"]["path_row"];
    assert_eq!(candidate["entity_scope"], "unpublished_asset_candidate");
    assert_eq!(candidate["revision"], 2);
    close(&candidate["length"], 14.);
    assert_eq!(candidate["stations"].as_array().unwrap().len(), 4);
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    assert_eq!(inspect(&mut c, 1, "path_row"), old_path);
    assert_eq!(
        c.ok(json!({"command":"asset_get_mesh","part":"unit"})),
        old_unit
    );

    let mut missing = path_pattern("path_row", "missing", "path");
    missing["pattern"]["distribution"] = json!({"kind":"count","count":literal(3.)});
    let invalid = c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":[{"command":"set_patterns","patterns":[missing]}]}));
    assert_eq!(invalid["valid"], false);
    assert!(invalid["changes"].is_null());
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);

    let failed = c.send(json!({"command":"asset_apply","expected_revision":1,"request_id":"too-short","commands":[update(json!({"length":1.,"width":1.,"count":4.}))]}));
    assert_eq!(failed["ok"], false);
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    c.ok(json!({"command":"asset_apply","expected_revision":1,"request_id":"resize","commands":commands}));
    let after = c.ok(json!({"command":"asset_inspect"}));
    assert_eq!(after["revision"], 2);
    let published = inspect(&mut c, 2, "path_row");
    close(&published["length"], 14.);
    for (index, distance) in [1., 5., 9., 13.].into_iter().enumerate() {
        close(&published["stations"][index]["distance"], distance);
    }
    assert_ne!(published["source_revision"], old_path["source_revision"]);
    let unit = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    assert_ne!(unit["part_revision"], old_unit["part_revision"]);
    assert_ne!(unit["mesh"], old_unit["mesh"]);
}
