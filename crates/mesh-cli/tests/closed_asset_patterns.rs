//! Explicit CPU-reference JSONL contracts for cyclic instance placement.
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
fn frame(translation: [f64; 3]) -> Value {
    json!({"translation":translation,"rotation":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]})
}
fn loop_program() -> Value {
    let k = 4. * (std::f64::consts::PI / 8.).tan() / 3.;
    let quadrants = [
        [[1., 0.], [1., k], [k, 1.], [0., 1.]],
        [[0., 1.], [-k, 1.], [-1., k], [-1., 0.]],
        [[-1., 0.], [-1., -k], [-k, -1.], [0., -1.]],
        [[0., -1.], [k, -1.], [1., -k], [1., 0.]],
    ];
    let spans: Vec<_> = quadrants
        .into_iter()
        .map(|control_points| {
            let points: Vec<Value> = control_points
                .into_iter()
                .map(|point| {
                    let xy: Vec<_> = point
                        .into_iter()
                        .map(|scale| {
                            if scale == 0. {
                                json!(0.)
                            } else {
                                json!({"parameter":"radius","scale":scale,"offset":0.})
                            }
                        })
                        .collect();
                    json!([xy[0], xy[1], 0.])
                })
                .collect();
            json!({"control_points":points,"segments":8})
        })
        .collect();
    json!({"version":1,"parameters":{"radius":{"value":2.,"min":1.,"max":4.}},"steps":[
        {"name":"loop","action":{"kind":"define_closed_curve","spans":spans}},
        {"name":"open","action":{"kind":"define_curve","spans":[{"control_points":[[0.,0.,0.],[1.,0.,0.],[2.,0.,0.],[3.,0.,0.]],"segments":4}]}},
        {"name":"body","action":{"kind":"box","size":[0.1,0.1,0.1]}}
    ]})
}
fn inspect(c: &mut Client, revision: u64) -> Value {
    c.ok(json!({"command":"asset_inspect_closed_path_pattern","expected_revision":revision,"pattern":"ring"}))
}
fn close(actual: &Value, expected: f64) {
    assert!(
        (actual.as_f64().unwrap() - expected).abs() < 1e-6,
        "{actual} != {expected}"
    );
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
fn pattern() -> Value {
    json!({"name":"ring","part":"unit","base_frame":frame([0.,0.,0.]),"tolerance":1e-6,
        "pattern":{"kind":"closed_path","resource":{"part":"track","name":"loop","kind":"curve","frame":frame([10.,0.,0.])},
            "distribution":{"kind":"count","count":reference("count")},"offset":literal(0.),
            "anchor":[0.,0.,0.],"source_forward":[1.,0.,0.],"source_up":[0.,0.,1.],"target_up":[0.,0.,1.],
            "orientation":"transported","roll":literal(0.),"seam":{"kind":"distribute"}}})
}
fn setup(c: &mut Client) {
    c.ok(json!({"command":"asset_begin","expected_revision":0}));
    c.ok(json!({"command":"asset_apply","expected_revision":0,"request_id":"closed-loop","commands":[
        {"command":"define_part","name":"track","program":loop_program()},
        {"command":"define_part","name":"unit","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.2,0.2,0.2]}}]}},
        {"command":"set_parametric","definition":{"parameters":{
            "radius":{"value":2.,"min":1.,"max":4.},"count":{"value":4.,"min":0.,"max":1024.}
        },"derived":{},"bindings":[{"kind":"part_parameter","part":"track","parameter":"radius","value":reference("radius")}]}},
        {"command":"set_patterns","patterns":[pattern()]}
    ]}));
}

#[test]
fn discovery_publishes_closed_distribution_seam_and_inspection_contracts() {
    let mut c = Client::reference();
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(
        caps["local_parts"]["closed_path_patterns"]["capability"],
        "closed_asset_patterns_v1"
    );
    assert_eq!(
        caps["local_parts"]["closed_path_patterns"]["limits"]["sampled_points"],
        256
    );
    for name in [
        "asset_apply",
        "asset_preview",
        "asset_inspect_closed_path_pattern",
    ] {
        let description = c.ok(json!({"command":"describe_command","command_name":name}));
        assert_eq!(
            description["request_schema"]["properties"]["command"]["const"],
            name
        );
        for field in ["request_schema", "result_payload_schema"] {
            assert!(description[field].is_object());
            assert_refs(&description[field], &description[field]);
        }
        if name == "asset_apply" {
            let schema = description["request_schema"].to_string();
            for field in [
                "closed_path",
                "closing_gap",
                "keep_spacing",
                "require_exact",
                "require_closure",
                "offset",
            ] {
                assert!(schema.contains(field), "missing {field}");
            }
        }
        if name == "asset_inspect_closed_path_pattern" {
            assert_eq!(description["execution"]["read_only"], true);
            assert_eq!(description["execution"]["published"], false);
            assert_eq!(description["execution"]["executor"], "cpu_diagnostic");
        }
    }
    let schema = c.ok(json!({"command":"schema"}));
    assert!(
        schema["schemas"]["request"]
            .to_string()
            .contains("asset_inspect_closed_path_pattern")
    );
}

#[test]
fn cyclic_stations_include_closing_gap_and_source_scoped_current_frames() {
    let mut c = Client::reference();
    setup(&mut c);
    let before = c.ok(json!({"command":"asset_inspect"}));
    let track = c.ok(json!({"command":"asset_get_mesh","part":"track"}));
    let unit = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    let report = inspect(&mut c, 1);
    assert_eq!(report["entity_scope"], "published_asset");
    assert_eq!(report["coordinate_space"], "asset");
    assert_eq!(report["asset_id"], before["asset_id"]);
    assert_eq!(report["revision"], 1);
    assert_eq!(report["source_document_id"], track["document_id"]);
    assert_eq!(report["source_revision"], track["part_revision"]);
    assert_eq!(report["instance_document_id"], unit["document_id"]);
    assert_eq!(report["instance_revision"], unit["part_revision"]);
    close(&report["authored_offset"], 0.);
    close(&report["wrapped_offset"], 0.);
    close(&report["seam"]["raw_residual_roll"], 0.);
    close(&report["seam"]["corrected_closure_error"], 0.);
    assert!(report["seam"]["tangent_seam_angle"].as_f64().unwrap() > 0.);
    assert_eq!(report["stations"].as_array().unwrap().len(), 4);
    let length = report["length"].as_f64().unwrap();
    assert!(length > 12. && length < 13.);
    assert_eq!(report["cyclic_gaps"].as_array().unwrap().len(), 4);
    for gap in report["cyclic_gaps"].as_array().unwrap() {
        close(gap, length / 4.);
    }
    let assembly = c.ok(json!({"command":"asset_assemble"}));
    for (index, expected) in [[12., 0., 0.], [10., 2., 0.], [8., 0., 0.], [10., -2., 0.]]
        .into_iter()
        .enumerate()
    {
        let station = &report["stations"][index];
        assert_eq!(station["index"], index);
        let instance_name = format!("ring[{index}]");
        assert_eq!(station["instance"], instance_name);
        close(&station["distance"], index as f64 * length / 4.);
        for (axis, coordinate) in expected.into_iter().enumerate() {
            close(&station["position"][axis], coordinate);
        }
        let placed = assembly["assembly"]["instances"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["name"] == instance_name)
            .unwrap();
        assert_eq!(station["frame"], placed["frame"]);
    }
    let stale = c.send(json!({"command":"asset_inspect_closed_path_pattern","expected_revision":0,"pattern":"ring"}));
    assert_eq!(stale["ok"], false);
    assert_eq!(stale["diagnostic"]["code"], "stale_revision");
    assert!(stale.get("result").is_none());
    let mut spaced = pattern();
    spaced["pattern"]["distribution"] =
        json!({"kind":"spacing","spacing":literal(3.),"closing_gap":"keep_spacing"});
    let preview = c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":[{"command":"set_patterns","patterns":[spaced]}]}));
    assert_eq!(preview["valid"], true, "{preview}");
    let candidate = &preview["changes"]["closed_path_patterns"]["ring"];
    close(&candidate["spacing"], 3.);
    assert_eq!(candidate["cyclic_gaps"].as_array().unwrap().len(), 5);
    for index in 0..4 {
        close(&candidate["cyclic_gaps"][index], 3.);
    }
    close(&candidate["cyclic_gaps"][4], length - 12.);
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
}

#[test]
fn cyclic_source_updates_preview_privately_reject_open_sources_and_publish_atomically() {
    let mut c = Client::reference();
    setup(&mut c);
    let before = c.ok(json!({"command":"asset_inspect"}));
    let original_report = inspect(&mut c, 1);
    let mut unit = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    let commands = json!([{"command":"set_asset_parameters","values":{"radius":3.,"count":6.}}]);
    let preview =
        c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":commands}));
    assert_eq!(preview["valid"], true, "{preview}");
    assert_eq!(preview["changes"]["affected_parts"], json!(["track"]));
    let candidate = &preview["changes"]["closed_path_patterns"]["ring"];
    assert_eq!(candidate["entity_scope"], "unpublished_asset_candidate");
    assert_eq!(candidate["revision"], 2);
    assert_eq!(candidate["stations"].as_array().unwrap().len(), 6);
    close(
        &candidate["length"],
        original_report["length"].as_f64().unwrap() * 1.5,
    );
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    assert_eq!(inspect(&mut c, 1), original_report);
    assert_eq!(
        c.ok(json!({"command":"asset_get_mesh","part":"unit"})),
        unit
    );
    let mut invalid = pattern();
    invalid["pattern"]["resource"]["name"] = json!("open");
    let invalid_commands = json!([{"command":"set_asset_parameters","values":{"radius":3.}},{"command":"set_patterns","patterns":[invalid]}]);
    let rejected =
        c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":invalid_commands}));
    assert_eq!(rejected["valid"], false);
    assert!(rejected["changes"].is_null());
    let rejected_apply = c.send(json!({"command":"asset_apply","expected_revision":1,"request_id":"open-source","commands":invalid_commands}));
    assert_eq!(rejected_apply["ok"], false);
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    c.ok(json!({"command":"asset_apply","expected_revision":1,"request_id":"resize-loop","commands":commands}));
    let published = inspect(&mut c, 2);
    assert_eq!(published["stations"].as_array().unwrap().len(), 6);
    assert_ne!(
        published["source_revision"],
        original_report["source_revision"]
    );
    let mut published_unit = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    assert_eq!(unit["revision"], 1);
    assert_eq!(published_unit["revision"], 2);
    assert_eq!(published_unit["part_revision"], unit["part_revision"]);
    unit.as_object_mut().unwrap().remove("revision");
    published_unit.as_object_mut().unwrap().remove("revision");
    assert_eq!(published_unit, unit);
}
