//! Read-only ordinary UV acceptance policy through JSONL.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    revision: u64,
}
impl Client {
    fn new(reference: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_mesh-cli"));
        command.arg("run");
        if reference {
            command.arg("--reference");
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            revision: 0,
        }
    }
    fn send(&mut self, request: Value) -> Value {
        writeln!(self.input, "{request}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        let r: Value = serde_json::from_str(&line).unwrap();
        if r["ok"] == true
            && let Some(v) = r["result"]["current_revision"]
                .as_u64()
                .or_else(|| r["result"]["revision"].as_u64())
        {
            self.revision = v;
        }
        r
    }
    fn ok(&mut self, request: Value) -> Value {
        let r = self.send(request);
        assert_eq!(r["ok"], true, "{r}");
        r["result"].clone()
    }
    fn apply(&mut self, id: &str, commands: Value) -> Value {
        self.ok(json!({"command":"apply","request_id":id,"expected_revision":self.revision,"commands":commands}))
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn box_with_selection(c: &mut Client) {
    c.apply("box", json!([
        {"command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[2,2,2]}}},
        {"command":"select_normal","name":"top","normal":[0,0,1],"min_dot":0.99},
        {"command":"apply_to_selection","name":"top","operation":{"kind":"game","edit":{"kind":"project_uv","channel":0,"projection":{"kind":"planar","origin":[0,0,0],"u":[1,0,0],"v":[0,1,0]}}}}
    ]));
    let resolved = c.ok(json!({"command":"extract_region","selection":"top","cap":"open"}));
    assert_eq!(resolved["mesh"]["faces"].as_object().unwrap().len(), 1);
}
fn options(limits: Value) -> Value {
    json!({"channel":0,"texture_size":[512,512],"limits":limits})
}
fn assess(c: &mut Client, limits: Value) -> Value {
    c.ok(json!({"command":"assess_uv_quality","expected_revision":c.revision,"selection":"top","options":options(limits)}))
}
#[test]
fn explicit_uv_policy_pass_fail_and_rejection_leave_snapshot_and_history_unchanged() {
    let mut c = Client::new(true);
    box_with_selection(&mut c);
    let inspect = c.ok(json!({"command":"inspect"}));
    let mesh = c.ok(json!({"command":"get_mesh"}));
    let history = c.ok(json!({"command":"history"}));
    let revision = c.revision;
    let pass = assess(&mut c, json!({"maximum_anisotropy":1.01}));
    assert_eq!(pass["backend"], "cpu-uv-quality");
    assert_eq!(pass["read_only"], true);
    assert_eq!(pass["document_changed"], false);
    assert_eq!(pass["selection"], "top");
    assert!(pass.get("token").is_none() && pass.get("candidate_scope").is_none());
    assert_eq!(pass["revision"], revision);
    assert_eq!(pass["report"]["passed"], true);
    assert_eq!(pass["report"]["triangle_count"], 2);
    assert_eq!(pass["report"]["options"]["hotspot_limit"], 16);
    assert_eq!(pass["report"]["checks"].as_array().unwrap().len(), 1);
    assert_eq!(
        assess(&mut c, json!({"minimum_texels_per_unit":1000000}))["report"]["passed"],
        false
    );
    let stale=c.send(json!({"command":"assess_uv_quality","expected_revision":revision-1,"selection":"unknown","options":options(json!({"maximum_anisotropy":2}))}));
    assert_eq!(stale["ok"], false);
    assert!(
        stale.to_string().to_lowercase().contains("stale"),
        "{stale}"
    );
    for (selection, channel, limits) in [
        ("unknown", 0, json!({"maximum_anisotropy":2})),
        ("top", 1, json!({"maximum_anisotropy":2})),
        ("top", 2, json!({"maximum_anisotropy":2})),
        ("top", 0, json!({})),
    ] {
        let mut opts = options(limits);
        opts["channel"] = json!(channel);
        let r=c.send(json!({"command":"assess_uv_quality","expected_revision":revision,"selection":selection,"options":opts}));
        assert_eq!(r["ok"], false, "{r}");
    }
    assert_eq!(inspect, c.ok(json!({"command":"inspect"})));
    assert_eq!(mesh, c.ok(json!({"command":"get_mesh"})));
    assert_eq!(history, c.ok(json!({"command":"history"})));
}
#[test]
fn uv_quality_discovery_publishes_typed_request_report_and_envelope() {
    let mut c = Client::new(true);
    let description =
        c.ok(json!({"command":"describe_command","command_name":"assess_uv_quality"}));
    assert_eq!(
        description,
        c.ok(json!({"command":"describe_command","name":"assess_uv_quality"}))
    );
    assert!(description["request_schema"].is_object());
    assert!(description["result_payload_schema"].is_object());
    assert_eq!(description["execution"]["read_only"], true);
    assert_eq!(description["execution"]["requires_ordinary_session"], true);
    let caps = c.ok(json!({"command":"capabilities"}));
    assert!(
        caps["game_assets"]["read_commands"]
            .as_array()
            .unwrap()
            .contains(&json!("assess_uv_quality"))
    );
    let schemas = c.ok(json!({"command":"schema"}));
    for name in [
        "uv_quality_options",
        "uv_quality_assessment",
        "uv_quality_result",
    ] {
        assert!(schemas["schemas"][name].is_object(), "{name}");
    }
}

#[test]
fn precise_session_rejects_ordinary_uv_assessment() {
    let mut c = Client::new(true);
    c.ok(json!({"command":"precise_begin","expected_revision":0}));
    let before = c.ok(json!({"command":"precise_inspect"}));
    let result=c.send(json!({"command":"assess_uv_quality","expected_revision":0,"selection":"top","options":options(json!({"maximum_anisotropy":2}))}));
    assert_eq!(result["ok"], false);
    assert!(
        result.to_string().contains("precise document active"),
        "{result}"
    );
    assert_eq!(before, c.ok(json!({"command":"precise_inspect"})));
}

fn candidate_commands(u_scale: f64) -> Value {
    json!([
        {"command":"select_normal","name":"candidate_top","normal":[0,0,1],"min_dot":0.99},
        {"command":"apply_to_selection","name":"candidate_top","operation":{"kind":"game","edit":{"kind":"project_uv","channel":0,"projection":{"kind":"planar","origin":[0,0,0],"u":[u_scale,0,0],"v":[0,1,0]}}}}
    ])
}
fn assess_candidate(c: &mut Client, token: &Value) -> Value {
    c.ok(json!({"command":"assess_uv_quality","expected_revision":c.revision,"token":token,"selection":"candidate_top","options":options(json!({"maximum_anisotropy":1.01}))}))
}
fn published_state(c: &mut Client) -> Value {
    json!({
        "inspect":c.ok(json!({"command":"inspect"})),
        "mesh":c.ok(json!({"command":"get_mesh"})),
        "history":c.ok(json!({"command":"history"}))
    })
}

#[test]
fn prepared_uv_policy_rejects_stretch_then_commits_a_passing_candidate() {
    let mut c = Client::new(true);
    box_with_selection(&mut c);
    let before = published_state(&mut c);
    let revision = c.revision;
    let stretched = c.ok(json!({"command":"prepare","request_id":"stretched","expected_revision":revision,"commands":candidate_commands(2.0)}));
    let failed = assess_candidate(&mut c, &stretched["token"]);
    assert_eq!(failed["token"], stretched["token"]);
    assert_eq!(failed["candidate_scope"], "prepared");
    assert_eq!(failed["revision"], revision);
    assert_eq!(failed["read_only"], true);
    assert_eq!(failed["document_changed"], false);
    assert_eq!(failed["report"]["passed"], false);
    // The selection exists only in the unpublished candidate.
    let absent = c.send(json!({"command":"assess_uv_quality","expected_revision":revision,"selection":"candidate_top","options":options(json!({"maximum_anisotropy":1.01}))}));
    assert_eq!(absent["ok"], false, "{absent}");
    assert_eq!(before, published_state(&mut c));
    c.ok(json!({"command":"discard","token":stretched["token"]}));
    for token in [stretched["token"].clone(), json!("unknown-uv-preview")] {
        let rejected = c.send(json!({"command":"assess_uv_quality","expected_revision":revision,"token":token,"selection":"candidate_top","options":options(json!({"maximum_anisotropy":1.01}))}));
        assert_eq!(rejected["ok"], false, "{rejected}");
        assert!(
            rejected.to_string().contains("unknown preview token"),
            "{rejected}"
        );
    }
    let passing = c.ok(json!({"command":"prepare","request_id":"passing","expected_revision":revision,"commands":candidate_commands(1.0)}));
    let passed = assess_candidate(&mut c, &passing["token"]);
    assert_eq!(passed["report"]["passed"], true);
    assert_eq!(passed["candidate_scope"], "prepared");
    assert_eq!(passed["token"], passing["token"]);
    let stale_revision = c.send(json!({"command":"assess_uv_quality","expected_revision":revision-1,"token":passing["token"],"selection":"candidate_top","options":options(json!({"maximum_anisotropy":1.01}))}));
    assert_eq!(stale_revision["ok"], false, "{stale_revision}");
    assert!(
        stale_revision.to_string().to_lowercase().contains("stale"),
        "{stale_revision}"
    );
    assert_eq!(before, published_state(&mut c));
    // Assessment neither consumes nor changes the candidate.
    assert_eq!(passed, assess_candidate(&mut c, &passing["token"]));
    c.ok(json!({"command":"commit","token":passing["token"]}));
    let committed = c.ok(json!({"command":"assess_uv_quality","expected_revision":c.revision,"selection":"candidate_top","options":options(json!({"maximum_anisotropy":1.01}))}));
    assert_eq!(passed["report"], committed["report"]);
    assert_eq!(c.revision, revision + 1);

    let stale = c.ok(json!({"command":"prepare","request_id":"stale-uv","expected_revision":c.revision,"commands":candidate_commands(2.0)}));
    c.apply("advance", candidate_commands(1.0));
    let advanced = published_state(&mut c);
    let rejected = c.send(json!({"command":"assess_uv_quality","expected_revision":c.revision,"token":stale["token"],"selection":"candidate_top","options":options(json!({"maximum_anisotropy":1.01}))}));
    assert_eq!(rejected["ok"], false, "{rejected}");
    assert!(
        rejected.to_string().to_lowercase().contains("stale"),
        "{rejected}"
    );
    assert_eq!(advanced, published_state(&mut c));
}
