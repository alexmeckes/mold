use super::{Client, Value, json};
#[track_caller]
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn program() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/inspect-section/program.json"
    ))
    .unwrap()
}
fn target() -> Value {
    json!({"source":{"kind":"output","step":"housing","role":"faces"},"entity_kind":"face","min_count":37,"max_count":37})
}
fn query(revision: u64, token: Option<&Value>) -> Value {
    let mut q = json!({"command":"inspect_section","expected_revision":revision,"target":target(),"plane":{"origin":[0,0,1],"normal":[-0.125,-0.0625,1]}});
    if let Some(t) = token {
        q["token"] = t.clone();
    }
    q
}
fn commands() -> Value {
    json!([{"command":"define_program","program":program()}])
}
struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/local");
        std::fs::create_dir_all(&root).unwrap();
        loop {
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = root.join(format!("inspect-section-{}-{serial}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("create section test directory: {e}"),
            }
        }
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn area(p: &Value) -> f64 {
    let p = p.as_array().unwrap();
    (0..p.len())
        .map(|i| {
            let a = &p[i];
            let b = &p[(i + 1) % p.len()];
            a[0].as_f64().unwrap() * b[1].as_f64().unwrap()
                - a[1].as_f64().unwrap() * b[0].as_f64().unwrap()
        })
        .sum::<f64>()
        * 0.5
}
fn check(r: &Value) {
    assert_eq!(r["read_only"], true);
    assert_eq!(r["document_changed"], false);
    let regions = r["report"]["regions"].as_array().unwrap();
    assert_eq!(regions.len(), 1);
    let region = &regions[0];
    assert_eq!(region["outer"].as_array().unwrap().len(), 5);
    assert_eq!(region["holes"].as_array().unwrap().len(), 1);
    assert_eq!(region["holes"][0].as_array().unwrap().len(), 4);
    let p = &region["profile"];
    let expected = 59.0 / 8.0 * (1.0_f64 + 0.125_f64.powi(2) + 0.0625_f64.powi(2)).sqrt();
    assert!(
        (area(&p["outer"]).abs() - area(&p["holes"][0]["points"]).abs() - expected).abs() < 1e-12
    );
    for ring in std::iter::once(&region["outer"]).chain(region["holes"].as_array().unwrap().iter())
    {
        for p in ring.as_array().unwrap() {
            assert!(
                (p[2].as_f64().unwrap()
                    - 1.0
                    - 0.125 * p[0].as_f64().unwrap()
                    - 0.0625 * p[1].as_f64().unwrap())
                .abs()
                    < 1e-13
            );
        }
    }
    assert_eq!(region["source_faces"].as_array().unwrap().len(), 17);
}
#[test]
fn reference_inspect_section_candidate_scope_state_receipts_and_consumption() {
    let s = Scratch::new();
    let mut c = Client::reference();
    let p = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":0,"request_id":"housing","commands":commands(),"detail":"compact"}),
    );
    let token = &p["token"];
    // Prepare reserves IDs: snapshot after prepare so only queries are compared.
    let before = ok(&mut c, json!({"command":"inspect"}));
    let a = s.0.join("before.json");
    let b = s.0.join("after.json");
    ok(&mut c, json!({"command":"save_compact","path":a}));
    assert_eq!(c.send(query(0, None))["ok"], false);
    let q = query(0, Some(token));
    let observed = ok(&mut c, q.clone());
    check(&observed);
    assert_eq!(observed["entity_scope"], "unpublished_candidate");
    assert_eq!(observed["token"], *token);
    assert_eq!(observed["revision"], 0);
    assert_eq!(observed["document_id"], before["document_id"]);
    // A read has no binary32 publication: this exact plane remains below z=2.
    let z = f64::from_bits(2_f64.to_bits() - 1);
    assert_eq!(z as f32, 2_f32);
    let mut narrow = q.clone();
    narrow["plane"] = json!({"origin":[0,0,z],"normal":[0,0,1]});
    let near_top = ok(&mut c, narrow);
    assert_eq!(
        near_top["report"]["frame"]["origin"][2]
            .as_f64()
            .unwrap()
            .to_bits(),
        z.to_bits()
    );
    for region in near_top["report"]["regions"].as_array().unwrap() {
        for ring in
            std::iter::once(&region["outer"]).chain(region["holes"].as_array().unwrap().iter())
        {
            for p in ring.as_array().unwrap() {
                assert_eq!(p[2].as_f64().unwrap().to_bits(), z.to_bits());
            }
        }
    }
    let mut bad = Vec::new();
    for (field, value) in [
        ("expected_revision", json!(1)),
        ("token", json!("unknown-token")),
    ] {
        let mut x = q.clone();
        x[field] = value;
        bad.push(x);
    }
    for (field, value) in [
        ("entity_kind", json!("edge")),
        ("min_count", json!(0)),
        ("max_count", json!(2049)),
        ("max_count", json!(36)),
    ] {
        let mut x = q.clone();
        x["target"][field] = value;
        bad.push(x);
    }
    let mut partial = q.clone();
    partial["target"] = json!({"source":{"kind":"output","step":"housing","role":"group_quads"},"entity_kind":"face","min_count":31,"max_count":31});
    bad.push(partial);
    for plane in [
        json!({"origin":[0,0,1],"normal":[0,0,0]}),
        json!({"origin":[0,0,0],"normal":[0,0,1]}),
        json!({"origin":[0,0,10],"normal":[0,0,1]}),
    ] {
        let mut x = q.clone();
        x["plane"] = plane;
        bad.push(x);
    }
    for x in bad {
        assert_eq!(c.send(x)["ok"], false);
    }
    assert_eq!(ok(&mut c, q), observed);
    assert_eq!(ok(&mut c, json!({"command":"inspect"})), before);
    ok(&mut c, json!({"command":"save_compact","path":b}));
    assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
    // The exact token remains present and usable after successful/failed reads.
    let receipt = ok(
        &mut c,
        json!({"command":"commit","token":token,"detail":"compact"}),
    );
    let before = ok(&mut c, json!({"command":"inspect"}));
    let a = s.0.join("published-before.json");
    let b = s.0.join("published-after.json");
    ok(&mut c, json!({"command":"save_compact","path":a}));
    let published = ok(&mut c, query(1, None));
    assert_eq!(published["entity_scope"], "published");
    assert_eq!(published["token"], Value::Null);
    assert_eq!(published["report"], observed["report"]);
    assert!(!before["program"].is_null());
    assert_eq!(c.send(query(1, Some(token)))["ok"], false);
    assert_eq!(ok(&mut c, json!({"command":"inspect"})), before);
    ok(&mut c, json!({"command":"save_compact","path":b}));
    assert_eq!(std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
    let replay = ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"housing","commands":commands(),"detail":"compact"}),
    );
    assert_eq!(replay["receipt"]["replayed"], true);
    assert_eq!(
        replay["receipt"]["revision"],
        receipt["receipt"]["revision"]
    );
    assert_eq!(ok(&mut c, json!({"command":"inspect"})), before);
}
#[test]
fn reference_inspect_section_stale_foreign_discarded_tokens_and_session_modes() {
    let s = Scratch::new();
    let path = s.0.join("shared.json");
    let mut author = Client::reference();
    ok(
        &mut author,
        json!({"command":"apply","expected_revision":0,"request_id":"housing","commands":commands()}),
    );
    ok(&mut author, json!({"command":"save_compact","path":path}));
    let mut first = Client::reference();
    let mut second = Client::reference();
    let a = ok(
        &mut first,
        json!({"command":"load","expected_revision":0,"path":path,"detail":"compact"}),
    );
    let b = ok(
        &mut second,
        json!({"command":"load","expected_revision":0,"path":path,"detail":"compact"}),
    );
    assert_eq!(a["document_id"], b["document_id"]);
    assert_eq!(a["revision"], b["revision"]);
    let prepare = |id: &str, h: f64| json!({"command":"prepare","expected_revision":1,"request_id":id,"commands":[{"command":"set_parameters","values":{"height":h}}],"detail":"compact"});
    let p = ok(&mut first, prepare("first", 2.5));
    let q = ok(&mut second, prepare("second", 2.75));
    assert_ne!(p["token"], q["token"]);
    for (c, own, foreign) in [
        (&mut first, &p["token"], &q["token"]),
        (&mut second, &q["token"], &p["token"]),
    ] {
        assert_eq!(c.send(query(1, Some(foreign)))["ok"], false);
        check(&ok(c, query(1, Some(own))));
    }
    ok(&mut first, json!({"command":"discard","token":p["token"]}));
    assert_eq!(first.send(query(1, Some(&p["token"])))["ok"], false);
    ok(
        &mut second,
        json!({"command":"apply","expected_revision":1,"request_id":"competing","commands":[{"command":"set_parameters","values":{"height":2.5}}]}),
    );
    assert_eq!(second.send(query(1, Some(&q["token"])))["ok"], false);
    assert_eq!(second.send(query(2, Some(&q["token"])))["ok"], false);
    ok(&mut second, json!({"command":"discard","token":q["token"]}));
    for mode in ["asset_begin", "precise_begin"] {
        let mut c = Client::reference();
        ok(&mut c, json!({"command":mode,"expected_revision":0}));
        assert_eq!(c.send(query(0, None))["ok"], false);
    }
}
#[test]
fn reference_inspect_section_typed_discovery_is_read_only_top_level() {
    let mut c = Client::reference();
    for detail in ["compact", "full"] {
        let d = ok(
            &mut c,
            json!({"command":"describe_command","command_name":"inspect_section","detail":detail}),
        );
        assert_eq!(d["command"], "inspect_section");
        if detail == "full" {
            let required = d["request_schema"]["required"].as_array().unwrap();
            for name in ["command", "expected_revision", "target", "plane"] {
                assert!(required.contains(&json!(name)), "{d}");
            }
            assert!(!required.contains(&json!("token")));
            assert!(d["result_payload_schema"]["properties"]["report"].is_object());
            assert_eq!(d["execution"]["read_only"], true);
            assert_eq!(d["execution"]["native_capability_required"], false);
        } else {
            assert!(d.to_string().contains("expected_revision"));
        }
    }
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("inspect_section")
    );
    assert!(
        ok(&mut c, json!({"command":"capabilities"}))
            .to_string()
            .contains("inspect_section")
    );
    assert_eq!(
        c.send(json!({"command":"describe_operation","operation":"inspect_section"}))["ok"],
        false
    );
    assert_eq!(c.send(json!({"command":"describe_command","command_name":"inspect_section","scope":"transaction"}))["ok"],false);
}
