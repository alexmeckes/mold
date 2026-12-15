//! CPU-reference JSONL contracts for asset patterns and selected clearance checks.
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
fn define_part() -> Value {
    json!({"command":"define_part","name":"unit","program":{"version":1,"parameters":{},"steps":[
        {"name":"body","action":{"kind":"box","size":[1.,1.,1.]}}
    ]}})
}
fn linear_pattern() -> Value {
    json!({"name":"row","part":"unit","base_frame":frame([0.,0.,0.]),"tolerance":1e-6,
        "pattern":{"kind":"linear","count":reference("count"),"spacing":[reference("spacing"),literal(0.),literal(0.)]}})
}
fn assert_schema_refs(value: &Value, root: &Value) {
    match value {
        Value::Object(fields) => {
            if let Some(reference) = fields.get("$ref").and_then(Value::as_str) {
                assert!(reference.starts_with('#'), "external reference {reference}");
                assert!(
                    root.pointer(&reference[1..]).is_some(),
                    "unresolved {reference}"
                );
            }
            for value in fields.values() {
                assert_schema_refs(value, root);
            }
        }
        Value::Array(values) => {
            for value in values {
                assert_schema_refs(value, root);
            }
        }
        _ => {}
    }
}
fn translations(assembly: &Value) -> std::collections::BTreeMap<String, Value> {
    assembly["assembly"]["instances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| {
            (
                v["name"].as_str().unwrap().into(),
                v["frame"]["translation"].clone(),
            )
        })
        .collect()
}
fn update(values: Value) -> Value {
    json!({"command":"set_asset_parameters","values":values})
}

#[test]
fn patterns_discover_expand_and_preview_count_spacing_without_source_mutation() {
    let mut c = Client::reference();
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(
        caps["local_parts"]["patterns"]["capability"],
        "asset_patterns_v1"
    );
    assert_eq!(caps["local_parts"]["patterns"]["limits"]["instances"], 1024);
    for command in [
        "asset_apply",
        "asset_preview",
        "asset_inspect",
        "asset_inspect_clearance",
    ] {
        let description = c.ok(json!({"command":"describe_command","command_name":command}));
        assert_eq!(
            description["request_schema"]["properties"]["command"]["const"],
            command
        );
        assert_eq!(
            description["result_payload_scope"],
            "complete result object"
        );
        for field in ["request_schema", "result_payload_schema"] {
            assert!(description[field].is_object());
            assert_schema_refs(&description[field], &description[field]);
        }
        if command == "asset_apply" {
            let schema = description["request_schema"].to_string();
            for expected in [
                "set_patterns",
                "linear",
                "grid",
                "radial",
                "instance_rotation",
                "angle_step",
                "base_frame",
            ] {
                assert!(schema.contains(expected), "missing {expected}");
            }
        }
        if command == "asset_inspect_clearance" {
            assert_eq!(description["execution"]["read_only"], true);
            assert_eq!(description["execution"]["executor"], "cpu_diagnostic");
        }
    }
    let schema = c.ok(json!({"command":"schema"}));
    assert!(
        schema["schemas"]["request"]
            .to_string()
            .contains("asset_inspect_clearance")
    );
    c.ok(json!({"command":"asset_begin","expected_revision":0}));
    c.ok(
        json!({"command":"asset_apply","expected_revision":0,"request_id":"patterns","commands":[
            define_part(),
            {"command":"set_parametric","definition":{"parameters":{
                "count":{"value":2.,"min":0.,"max":1024.},
                "spacing":{"value":4.,"min":0.,"max":10.}
            },"derived":{},"bindings":[]}},
            {"command":"set_patterns","patterns":[linear_pattern()]}
        ]}),
    );
    let before = c.ok(json!({"command":"asset_inspect"}));
    let source = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    let assembly = c.ok(json!({"command":"asset_assemble"}));
    assert_eq!(translations(&assembly)["row[1]"], json!([4., 0., 0.]));
    assert_eq!(before["pattern_membership"]["row[1]"]["pattern"], "row");
    assert_eq!(before["pattern_membership"]["row[1]"]["index"], json!([1]));
    let preview = c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":[update(json!({"count":3.,"spacing":3.}))]}));
    assert_eq!(preview["valid"], true, "{preview}");
    assert_eq!(preview["changes"]["added_instances"], json!(["row[2]"]));
    assert_eq!(preview["changes"]["removed_instances"], json!([]));
    assert!(
        preview["changes"]["moved_instances"]
            .as_array()
            .unwrap()
            .contains(&json!("row[1]"))
    );
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    assert_eq!(c.ok(json!({"command":"asset_assemble"})), assembly);
    c.ok(json!({"command":"asset_apply","expected_revision":1,"request_id":"grow","commands":[update(json!({"count":3.,"spacing":3.}))]}));
    assert_eq!(
        translations(&c.ok(json!({"command":"asset_assemble"})))["row[2]"],
        json!([6., 0., 0.])
    );
    assert_eq!(
        c.ok(json!({"command":"asset_get_mesh","part":"unit"}))["mesh"],
        source["mesh"]
    );
    let after = c.ok(json!({"command":"asset_inspect"}));
    assert_eq!(after["parts"], before["parts"]);
    let shrinking = c.ok(json!({"command":"asset_preview","expected_revision":2,"commands":[update(json!({"count":1.}))]}));
    assert_eq!(shrinking["valid"], true);
    assert_eq!(
        shrinking["changes"]["removed_instances"],
        json!(["row[1]", "row[2]"])
    );
    let invalid = c.ok(json!({"command":"asset_preview","expected_revision":2,"commands":[update(json!({"count":2.5}))]}));
    assert_eq!(invalid["valid"], false);
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), after);
}

#[test]
fn grid_radial_and_pivoted_rotation_keep_authored_source_local() {
    let mut c = Client::reference();
    c.ok(json!({"command":"asset_begin","expected_revision":0}));
    c.ok(json!({"command":"asset_apply","expected_revision":0,"request_id":"placed","commands":[
        define_part(),
        {"command":"set_instances","instances":[{"name":"hinged","part":"unit","placement":{"kind":"frame","frame":frame([2.,10.,0.])}}]},
        {"command":"set_parametric","definition":{"parameters":{"angle":{"value":std::f64::consts::FRAC_PI_2,"min":0.,"max":std::f64::consts::PI}},"derived":{},"bindings":[
            {"kind":"instance_rotation","instance":"hinged","base_frame":frame([2.,10.,0.]),"pivot":[0.,10.,0.],"axis":[0.,0.,1.],"angle":reference("angle"),"tolerance":1e-6}
        ]}},
        {"command":"set_patterns","patterns":[
            {"name":"grid","part":"unit","base_frame":frame([0.,0.,0.]),"tolerance":1e-6,"pattern":{"kind":"grid","counts":[literal(2.),literal(2.)],"spacing":[[literal(3.),literal(0.),literal(0.)],[literal(0.),literal(4.),literal(0.)]]}},
            {"name":"circle","part":"unit","base_frame":frame([8.,0.,0.]),"tolerance":1e-6,"pattern":{"kind":"radial","count":literal(2.),"pivot":[0.,0.,0.],"axis":[0.,0.,1.],"angle_step":literal(std::f64::consts::FRAC_PI_2)}}
        ]}
    ]}));
    let assembly = c.ok(json!({"command":"asset_assemble"}));
    let placed = translations(&assembly);
    assert_eq!(placed["grid[1,1]"], json!([3., 4., 0.]));
    for (name, expected) in [("circle[1]", [0., 8., 0.]), ("hinged", [0., 12., 0.])] {
        for (actual, expected) in placed[name].as_array().unwrap().iter().zip(expected) {
            assert!(
                (actual.as_f64().unwrap() - expected).abs() < 1e-6,
                "{name}: {:?}",
                placed[name]
            );
        }
    }
    let source = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    assert!(
        source["mesh"]["vertices"]
            .as_object()
            .unwrap()
            .values()
            .all(|p| p
                .as_array()
                .unwrap()
                .iter()
                .all(|v| v.as_f64().unwrap().abs() == 0.5))
    );
    c.ok(json!({"command":"asset_apply","expected_revision":1,"request_id":"unrotate","commands":[update(json!({"angle":0.}))]}));
    let restored = c.ok(json!({"command":"asset_assemble"}));
    assert_eq!(translations(&restored)["hinged"], json!([2., 10., 0.]));
    assert_eq!(
        c.ok(json!({"command":"asset_get_mesh","part":"unit"}))["mesh"],
        source["mesh"]
    );
}

fn clearance(revision: u64, first: &str, second: &str, minimum: f64) -> Value {
    json!({"command":"asset_inspect_clearance","expected_revision":revision,"params":{"pairs":[{"first":first,"second":second,"minimum_clearance":minimum}]}})
}
#[test]
fn selected_asset_clearance_scopes_witnesses_and_is_read_only_even_on_contact() {
    let mut c = Client::reference();
    c.ok(json!({"command":"asset_begin","expected_revision":0}));
    c.ok(json!({"command":"asset_apply","expected_revision":0,"request_id":"overlap-allowed","commands":[
        define_part(),
        {"command":"set_instances","instances":[
            {"name":"first","part":"unit","placement":{"kind":"frame","frame":frame([0.,0.,0.])}},
            {"name":"separated","part":"unit","placement":{"kind":"frame","frame":frame([3.,0.,0.])}},
            {"name":"touching","part":"unit","placement":{"kind":"frame","frame":frame([1.,0.,0.])}},
            {"name":"overlapping","part":"unit","placement":{"kind":"frame","frame":frame([0.25,0.,0.])}}
        ]}
    ]}));
    let before = c.ok(json!({"command":"asset_inspect"}));
    let source = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    let separated = c.ok(clearance(1, "first", "separated", 0.5));
    assert_eq!(separated["asset_id"], before["asset_id"]);
    assert_eq!(separated["revision"], 1);
    assert_eq!(separated["report"]["executor"], "cpu_diagnostic");
    assert_eq!(separated["report"]["all_clear"], true);
    assert_eq!(
        separated["report"]["pairs"][0]["classification"],
        "separated"
    );
    assert!(
        (separated["report"]["pairs"][0]["minimum_surface_distance"]
            .as_f64()
            .unwrap()
            - 2.)
            .abs()
            < 1e-10
    );
    for witness in separated["report"]["pairs"][0]["witnesses"]
        .as_array()
        .unwrap()
    {
        let scope = &separated["instance_sources"][witness["instance"].as_str().unwrap()];
        assert_eq!(scope["part"], "unit");
        assert_eq!(scope["document_id"], source["document_id"]);
        assert_eq!(scope["part_revision"], source["part_revision"]);
        assert!(
            source["mesh"]["faces"]
                .get(witness["face"].as_u64().unwrap().to_string())
                .is_some()
        );
    }
    for name in ["touching", "overlapping"] {
        let contact = c.ok(clearance(1, "first", name, 0.));
        assert_eq!(contact["report"]["all_clear"], false);
        assert_eq!(
            contact["report"]["pairs"][0]["classification"],
            "surface_contact"
        );
        assert_eq!(contact["report"]["pairs"][0]["clearance_pass"], false);
    }
    let missing = c.send(clearance(1, "first", "not-an-instance", 0.));
    assert_eq!(missing["ok"], false);
    assert_eq!(missing["revision"], 1);
    let stale = c.send(clearance(0, "first", "separated", 0.));
    assert_eq!(stale["ok"], false);
    assert_eq!(stale["diagnostic"]["code"], "stale_revision");
    assert!(
        stale.get("result").is_none(),
        "stale results must expose no witness references"
    );
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    assert_eq!(
        c.ok(json!({"command":"asset_get_mesh","part":"unit"})),
        source
    );
}
