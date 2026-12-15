//! Reference JSONL contracts for rigid surface instances and derived sockets.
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
fn target() -> Value {
    json!({"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6})
}
fn pattern() -> Value {
    json!({"name":"studs","part":"unit","base_frame":frame([0.,0.,0.]),"tolerance":1e-6,
        "pattern":{"kind":"surface","target":{"part":"host","target":target(),"frame":frame([10.,0.,0.])},
            "samples":[[0.5,0.25,3.],[-0.5,0.25,3.]],
            "projection":{"kind":"directional","direction":[0.,0.,-1.]},"max_distance":10.,
            "normal_policy":"hit_triangle","ambiguity":"reject",
            "anchor":[0.,0.,0.],"source_forward":[1.,0.,0.],"source_up":[0.,0.,1.],
            "target_forward":[1.,0.,0.],"normal_offset":reference("offset"),"roll":literal(0.)}})
}
fn socket() -> Value {
    json!({"part":"host","name":"mount","target":target(),"sample":[0.2,0.1,3.],
        "projection":{"kind":"directional","direction":[0.,0.,-1.]},"max_distance":10.,
        "normal_policy":"hit_triangle","ambiguity":"reject","forward":[1.,0.,0.],
        "normal_offset":literal(0.1),"roll":literal(0.),"tolerance":1e-6})
}
fn setup(c: &mut Client) {
    c.ok(json!({"command":"asset_begin","expected_revision":0}));
    c.ok(json!({"command":"asset_apply","expected_revision":0,"request_id":"attachments","commands":[
        {"command":"define_part","name":"host","program":{"version":1,"parameters":{"height":{"value":2.,"min":0.5,"max":8.}},"steps":[
            {"name":"body","action":{"kind":"box","size":[4.,4.,{"parameter":"height"}]}}
        ]}},
        {"command":"define_part","name":"unit","program":{"version":1,"parameters":{},"steps":[
            {"name":"body","action":{"kind":"box","size":[0.2,0.2,0.2]}}
        ]},"sockets":{"base":frame([0.,0.,0.])}},
        {"command":"set_parametric","definition":{"parameters":{
            "height":{"value":2.,"min":0.5,"max":8.},"offset":{"value":0.25,"min":0.,"max":1.}
        },"derived":{},"bindings":[{"kind":"part_parameter","part":"host","parameter":"height","value":reference("height")}]}},
        {"command":"set_patterns","patterns":[pattern()]},
        {"command":"set_surface_sockets","sockets":[socket()]},
        {"command":"set_instances","instances":[
            {"name":"host_instance","part":"host","placement":{"kind":"frame","frame":frame([30.,0.,0.])}},
            {"name":"snapped","part":"unit","placement":{"kind":"snap","target_instance":"host_instance","target_socket":"mount","source_socket":"base"}}
        ]}
    ]}));
}
fn inspect_pattern(c: &mut Client, revision: u64) -> Value {
    c.ok(json!({"command":"asset_inspect_surface_pattern","expected_revision":revision,"pattern":"studs"}))
}
fn inspect_sockets(c: &mut Client, revision: u64) -> Value {
    c.ok(json!({"command":"asset_inspect_surface_sockets","expected_revision":revision}))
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
fn instance<'a>(assembly: &'a Value, name: &str) -> &'a Value {
    assembly["assembly"]["instances"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["name"] == name)
        .unwrap()
}
fn assert_contact_source(report: &Value, source: &Value) {
    for field in ["contact_vertices", "normal_vertices"] {
        let vertices = report[field].as_array().unwrap();
        assert_eq!(vertices.len(), 3);
        for vertex in vertices {
            assert!(
                source["mesh"]["vertices"]
                    .get(vertex.as_u64().unwrap().to_string())
                    .is_some()
            );
        }
    }
    for axis in 0..3 {
        let expected: f64 = report["contact_vertices"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, vertex)| {
                source["mesh"]["vertices"][vertex.as_u64().unwrap().to_string()][axis]
                    .as_f64()
                    .unwrap()
                    * report["contact"]["barycentric"][index].as_f64().unwrap()
            })
            .sum();
        close(&report["contact"]["point"][axis], expected);
    }
}

#[test]
fn discovery_describes_surface_patterns_sockets_and_read_only_inspectors() {
    let mut c = Client::reference();
    let caps = c.ok(json!({"command":"capabilities"}));
    assert_eq!(
        caps["local_parts"]["surface_attachments"]["capability"],
        "surface_asset_attachments_v1"
    );
    assert_eq!(
        caps["local_parts"]["surface_attachments"]["limits"]["samples_per_pattern"],
        16
    );
    for name in [
        "asset_apply",
        "asset_preview",
        "asset_inspect_surface_pattern",
        "asset_inspect_surface_sockets",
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
                "surface",
                "set_surface_sockets",
                "normal_offset",
                "target_forward",
                "normal_policy",
                "ambiguity",
            ] {
                assert!(schema.contains(field), "missing {field}");
            }
        }
        if name.starts_with("asset_inspect_surface") {
            assert_eq!(description["execution"]["read_only"], true);
            assert_eq!(description["execution"]["published"], false);
            assert_eq!(description["execution"]["executor"], "cpu_diagnostic");
        }
    }
    let schema = c.ok(json!({"command":"schema"}));
    for name in [
        "asset_inspect_surface_pattern",
        "asset_inspect_surface_sockets",
    ] {
        assert!(schema["schemas"]["request"].to_string().contains(name));
    }
}

#[test]
fn contacts_and_derived_sockets_retain_source_scope_and_explicit_placement() {
    let mut c = Client::reference();
    setup(&mut c);
    let before = c.ok(json!({"command":"asset_inspect"}));
    let host = c.ok(json!({"command":"asset_get_mesh","part":"host"}));
    let unit = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    let report = inspect_pattern(&mut c, 1);
    assert_eq!(report["entity_scope"], "published_asset");
    assert_eq!(report["coordinate_space"], "target_part_local");
    assert_eq!(report["asset_id"], before["asset_id"]);
    assert_eq!(report["revision"], 1);
    assert_eq!(report["source_document_id"], host["document_id"]);
    assert_eq!(report["source_revision"], host["part_revision"]);
    assert_eq!(report["instance_document_id"], unit["document_id"]);
    assert_eq!(report["instance_revision"], unit["part_revision"]);
    let assembly = c.ok(json!({"command":"asset_assemble"}));
    for (index, x) in [10.5, 9.5].into_iter().enumerate() {
        let sample = &report["samples"][index];
        assert_eq!(sample["coordinate_space"], "target_part_local");
        assert_eq!(sample["frame_space"], "asset");
        assert_contact_source(sample, &host);
        assert_eq!(sample["index"], index);
        assert_eq!(sample["instance"], format!("studs[{index}]"));
        close(&sample["frame"]["translation"][0], x);
        close(&sample["frame"]["translation"][1], 0.25);
        close(&sample["frame"]["translation"][2], 1.25);
        assert_eq!(
            sample["frame"],
            instance(&assembly, &format!("studs[{index}]"))["frame"]
        );
        let face = sample["contact"]["face"].as_u64().unwrap().to_string();
        assert!(host["mesh"]["faces"].get(&face).is_some());
    }
    let sockets = inspect_sockets(&mut c, 1);
    assert_eq!(sockets["entity_scope"], "published_asset");
    assert_eq!(sockets["sockets"][0]["entity_scope"], "published_asset");
    assert_eq!(
        sockets["sockets"][0]["coordinate_space"],
        "target_part_local"
    );
    assert_eq!(sockets["sockets"][0]["frame_space"], "part_local");
    assert_contact_source(&sockets["sockets"][0], &host);
    assert_eq!(
        sockets["sockets"][0]["source_document_id"],
        host["document_id"]
    );
    assert_eq!(
        sockets["sockets"][0]["source_revision"],
        host["part_revision"]
    );
    assert_eq!(sockets["sockets"][0]["definition"]["name"], "mount");
    close(&sockets["sockets"][0]["frame"]["translation"][2], 1.1);
    close(
        &instance(&assembly, "snapped")["frame"]["translation"][0],
        30.2,
    );
    close(
        &instance(&assembly, "snapped")["frame"]["translation"][2],
        1.1,
    );
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
}

#[test]
fn geometry_updates_preview_privately_and_misses_or_stale_inspection_do_not_publish() {
    let mut c = Client::reference();
    setup(&mut c);
    let before = c.ok(json!({"command":"asset_inspect"}));
    let old_pattern = inspect_pattern(&mut c, 1);
    let old_sockets = inspect_sockets(&mut c, 1);
    let unit = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    let commands = json!([{"command":"set_asset_parameters","values":{"height":4.,"offset":0.5}}]);
    let preview =
        c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":commands}));
    assert_eq!(preview["valid"], true, "{preview}");
    assert_eq!(preview["changes"]["affected_parts"], json!(["host"]));
    let candidate = &preview["changes"]["surface_patterns"]["studs"];
    assert_eq!(candidate["entity_scope"], "unpublished_asset_candidate");
    assert_eq!(
        preview["changes"]["surface_sockets"][0]["entity_scope"],
        "unpublished_asset_candidate"
    );
    close(&candidate["samples"][0]["frame"]["translation"][2], 2.5);
    close(
        &preview["changes"]["surface_sockets"][0]["frame"]["translation"][2],
        2.1,
    );
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    assert_eq!(inspect_pattern(&mut c, 1), old_pattern);
    assert_eq!(inspect_sockets(&mut c, 1), old_sockets);
    assert_eq!(
        c.ok(json!({"command":"asset_get_mesh","part":"unit"})),
        unit
    );

    let mut miss = pattern();
    miss["pattern"]["samples"] = json!([[10., 10., 3.]]);
    let invalid_commands = json!([{"command":"set_asset_parameters","values":{"height":4.}},{"command":"set_patterns","patterns":[miss]}]);
    let rejected =
        c.ok(json!({"command":"asset_preview","expected_revision":1,"commands":invalid_commands}));
    assert_eq!(rejected["valid"], false);
    assert!(rejected["changes"].is_null());
    let rejected_apply = c.send(json!({"command":"asset_apply","expected_revision":1,"request_id":"miss","commands":invalid_commands}));
    assert_eq!(rejected_apply["ok"], false);
    assert_eq!(c.ok(json!({"command":"asset_inspect"})), before);
    for command in [
        "asset_inspect_surface_pattern",
        "asset_inspect_surface_sockets",
    ] {
        let mut request = json!({"command":command,"expected_revision":0});
        if command == "asset_inspect_surface_pattern" {
            request["pattern"] = json!("studs");
        }
        let stale = c.send(request);
        assert_eq!(stale["ok"], false);
        assert_eq!(stale["diagnostic"]["code"], "stale_revision");
        assert!(stale.get("result").is_none());
    }
    c.ok(json!({"command":"asset_apply","expected_revision":1,"request_id":"resize","commands":commands}));
    let published = inspect_pattern(&mut c, 2);
    close(&published["samples"][0]["frame"]["translation"][2], 2.5);
    assert_ne!(published["source_revision"], old_pattern["source_revision"]);
    let sockets = inspect_sockets(&mut c, 2);
    close(&sockets["sockets"][0]["frame"]["translation"][2], 2.1);
    close(
        &instance(&c.ok(json!({"command":"asset_assemble"})), "snapped")["frame"]["translation"][2],
        2.1,
    );
    let mut published_unit = c.ok(json!({"command":"asset_get_mesh","part":"unit"}));
    assert_eq!(unit["revision"], 1);
    assert_eq!(published_unit["revision"], 2);
    assert_eq!(published_unit["part_revision"], unit["part_revision"]);
    let mut original_unit = unit;
    published_unit.as_object_mut().unwrap().remove("revision");
    original_unit.as_object_mut().unwrap().remove("revision");
    assert_eq!(published_unit, original_unit);
}
