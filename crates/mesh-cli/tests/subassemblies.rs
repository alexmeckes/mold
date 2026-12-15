//! Reference JSONL contracts for shared subassembly definitions and hierarchy.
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
fn frame(translation: [f64; 3]) -> Value {
    json!({"translation":translation,"rotation":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]})
}
fn literal(value: f64) -> Value {
    json!({"kind":"literal","value":value})
}
fn reference(name: &str) -> Value {
    json!({"kind":"reference","name":name})
}
fn group() -> Value {
    json!({"name":"unit_group","origin":frame([1.,0.,0.]),"sockets":{"base":frame([1.,0.,0.])},
        "members":[{"kind":"instance","name":"unit_prototype"}],"tolerance":1e-6})
}
fn setup(c: &mut Client) {
    c.ok(json!({"command":"asset_begin","expected_revision":0}));
    c.ok(json!({"command":"asset_apply","expected_revision":0,"request_id":"groups","commands":[
        {"command":"define_part","name":"unit","program":{"version":1,"parameters":{"width":{"value":1.,"min":0.5,"max":3.}},"steps":[
            {"name":"body","action":{"kind":"box","size":[{"parameter":"width"},1.,1.]}}
        ]}},
        {"command":"set_instances","instances":[{"name":"unit_prototype","part":"unit","placement":{"kind":"frame","frame":frame([1.,0.,0.])}}]},
        {"command":"set_parametric","definition":{"parameters":{"width":{"value":1.,"min":0.5,"max":3.},"count":{"value":2.,"min":0.,"max":4.}},"derived":{},"bindings":[
            {"kind":"part_parameter","part":"unit","parameter":"width","value":reference("width")}
        ]}},
        {"command":"set_groups","groups":[group()]},
        {"command":"set_group_patterns","patterns":[{"name":"copies","group":"unit_group","base_frame":frame([10.,0.,0.]),"tolerance":1e-6,
            "pattern":{"kind":"linear","count":reference("count"),"spacing":[literal(4.),literal(0.),literal(0.)]}}]}
    ]}));
}
fn inspect(c: &mut Client, revision: u64) -> Value {
    c.ok(json!({"command":"asset_inspect_subassemblies","expected_revision":revision}))
}
fn assert_refs(value: &Value, root: &Value) {
    match value {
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
fn translations(assembly: &Value) -> Vec<Value> {
    assembly["assembly"]["instances"]
        .as_array()
        .unwrap()
        .iter()
        .map(|instance| instance["frame"]["translation"].clone())
        .collect()
}

#[test]
fn subassembly_discovery_publishes_complete_scoped_schemas() {
    let mut c = Client::reference();
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(
        caps["local_parts"]["subassemblies"]["capability"],
        "asset_subassemblies_v1"
    );
    for name in [
        "asset_apply",
        "asset_preview",
        "asset_inspect_subassemblies",
        "asset_assemble",
    ] {
        let description = c.ok(json!({"command":"describe_command","command_name":name}));
        for field in ["request_schema", "result_payload_schema"] {
            assert!(description[field].is_object());
            assert_refs(&description[field], &description[field]);
        }
        if name == "asset_apply" {
            let schema = description["request_schema"].to_string();
            for expected in [
                "set_groups",
                "set_group_instances",
                "set_group_patterns",
                "origin",
                "source_socket",
            ] {
                assert!(schema.contains(expected), "missing {expected}");
            }
        }
        if name == "asset_inspect_subassemblies" {
            assert_eq!(description["execution"]["read_only"], true);
            assert_eq!(description["execution"]["executor"], "cpu_diagnostic");
        }
    }
    assert!(
        c.ok(json!({"command":"schema"}))["schemas"]["request"]
            .to_string()
            .contains("asset_inspect_subassemblies")
    );
    setup(&mut c);
    let inspected = inspect(&mut c, 1);
    assert_eq!(
        inspected["part_sources"]["unit"]["document_id"],
        c.ok(json!({"command":"asset_get_mesh","part":"unit"}))["document_id"]
    );
    assert_eq!(inspected["groups"][0]["name"], "unit_group");
    assert_eq!(inspected["entity_scope"], "published_asset");
    assert_eq!(inspected["coordinate_space"], "asset");
    assert!(inspected["dependency_graph"].is_object());
    assert_eq!(
        inspected["resolved"]["nodes"][0]["path"],
        json!([{"kind":"pattern_member","pattern":"copies","index":[0]}])
    );
    assert_eq!(
        inspected["resolved"]["nodes"][1]["path"],
        json!([
            {"kind":"pattern_member","pattern":"copies","index":[0]},
            {"kind":"named","name":"unit_prototype"}
        ])
    );

    let stale = c.send(json!({"command":"asset_inspect_subassemblies","expected_revision":0}));
    assert_eq!(stale["diagnostic"]["code"], "stale_revision");
    assert!(stale.get("result").is_none());
}

#[test]
fn shared_subassembly_resize_preview_and_count_changes_are_private() {
    let mut c = Client::reference();
    setup(&mut c);
    let before = c.ok(json!({"command":"asset_inspect"}));
    let assembly = c.ok(json!({"command":"asset_assemble"}));
    let source = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    assert_eq!(
        translations(&assembly),
        json!([[10., 0., 0.], [14., 0., 0.]])
            .as_array()
            .unwrap()
            .clone()
    );
    assert_eq!(assembly["assembly"]["parts"].as_object().unwrap().len(), 1);
    let commands = json!([{ "command":"set_asset_parameters", "values":{"width":2.,"count":3.}}]);
    let preview =
        c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":commands}));
    assert_eq!(preview["valid"], true, "{preview}");
    assert_eq!(preview["changes"]["affected_parts"], json!(["unit"]));
    let candidate = &preview["changes"]["subassemblies"];
    assert_eq!(candidate["entity_scope"], "unpublished_asset_candidate");
    assert_eq!(candidate["coordinate_space"], "asset");
    assert_eq!(
        candidate["part_sources"]["unit"]["document_id"],
        source["document_id"]
    );
    assert!(
        candidate["part_sources"]["unit"]["revision"]
            .as_u64()
            .unwrap()
            > source["part_revision"].as_u64().unwrap()
    );
    assert_eq!(
        candidate["resolved"]["assembly"]["instances"]
            .as_array()
            .unwrap()
            .len(),
        3
    );

    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    assert_eq!(c.ok(json!({"command":"asset_assemble"})), assembly);
    assert_eq!(
        c.ok(json!({"command":"asset_get_mesh","part":"unit"})),
        source
    );
    c.ok(json!({"command":"asset_apply","expected_revision":1,"request_id":"resize","commands":commands}));
    let resized = c.ok(json!({"command":"asset_assemble"}));
    assert_eq!(translations(&resized).len(), 3);
    assert_eq!(translations(&resized)[2], json!([18., 0., 0.]));
    let vertices = &resized["assembly"]["parts"]["unit"]["mesh"]["vertices"];
    assert!(
        vertices
            .as_object()
            .unwrap()
            .values()
            .all(|position| position[0].as_f64().unwrap().abs() == 1.)
    );
    assert_eq!(resized["assembly"]["parts"].as_object().unwrap().len(), 1);
    let invalid = json!([{ "command":"set_asset_parameters", "values":{"count":2.5}}]);
    assert_eq!(
        c.ok(json!({"command":"asset_preview","expected_revision":2,"commands":invalid}))["valid"],
        false
    );
    assert_eq!(c.send(json!({"command":"asset_apply","expected_revision":2,"request_id":"fractional","commands":invalid}))["ok"], false);
    assert_eq!(c.ok(json!({"command":"asset_assemble"})), resized);
}

#[test]
fn nested_groups_retain_hierarchy_and_reject_cycles_atomically() {
    let mut c = Client::reference();
    setup(&mut c);
    let before = c.ok(json!({"command":"asset_inspect"}));
    let mut parent = group();
    parent["name"] = json!("parent");
    parent["origin"] = frame([0., 0., 0.]);
    parent["sockets"] = json!({});
    parent["members"] = json!([{"kind":"group_instance","instance":{"name":"child","group":"unit_group","placement":{"kind":"frame","frame":frame([2.,0.,0.])}}}]);
    c.ok(json!({"command":"asset_apply","expected_revision":1,"request_id":"nest","commands":[
        {"command":"set_groups","groups":[group(),parent]},
        {"command":"set_group_patterns","patterns":[]},
        {"command":"set_group_instances","instances":[{"name":"root","group":"parent","placement":{"kind":"frame","frame":frame([20.,0.,0.])}}]}
    ]}));
    let nested = c.ok(json!({"command":"asset_assemble"}));
    assert_eq!(translations(&nested), vec![json!([22., 0., 0.])]);
    assert!(nested["hierarchy"]["nodes"].as_array().unwrap().len() >= 3);
    let published = inspect(&mut c, 2);
    let mut cyclic = group();
    cyclic["members"] = json!([{"kind":"group_instance","instance":{"name":"cycle","group":"unit_group","placement":{"kind":"frame","frame":frame([0.,0.,0.])}}}]);
    let rejected = c.send(json!({"command":"asset_apply","expected_revision":2,"request_id":"cycle","commands":[{"command":"set_groups","groups":[cyclic,parent]}]}));
    assert_eq!(rejected["ok"], false, "{rejected}");
    assert_eq!(inspect(&mut c, 2), published);
    assert_eq!(c.ok(json!({"command":"asset_assemble"})), nested);
    assert_ne!(before["groups"], published["groups"]);
}
