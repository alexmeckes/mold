use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/parting-cut/program.json"
    ))
    .unwrap()
}
fn check(c: &mut Client, lo: f64, hi: f64, reverse: bool) {
    let r = ok(c, json!({"command":"inspect"}));
    assert_eq!(r["mesh"]["vertices"], 48);
    assert_eq!(r["mesh"]["edges"], 136);
    assert_eq!(r["mesh"]["faces"], 88);
    assert_eq!(r["mesh"]["triangles"], 96);
    assert_eq!(r["mesh"]["components"], 2);
    assert_eq!(r["mesh"]["boundary_edges"], 0);
    assert_eq!(r["mesh"]["euler_characteristic"], 0);
    assert_eq!(r["outputs"]["part.untouched"]["entities"], json!([]));
    for (role, n) in [
        ("faces", 88),
        ("negative", 44),
        ("positive", 44),
        ("negative_caps", 16),
        ("positive_caps", 16),
        ("caps", 32),
    ] {
        assert_eq!(
            ok(
                c,
                json!({"command":"resolve","name":format!("part.{role}")})
            )["references"]
                .as_array()
                .unwrap()
                .len(),
            n
        );
    }
    let m = ok(c, json!({"command":"get_mesh"}))["mesh"].clone();
    for (role, h, mat) in [
        ("negative_caps", if reverse { hi } else { lo }, 81),
        ("positive_caps", if reverse { lo } else { hi }, 82),
    ] {
        let cap = ok(
            c,
            json!({"command":"resolve","name":format!("part.{role}")}),
        );
        for row in cap["references"].as_array().unwrap() {
            let f = &m["faces"][row["entity"]["id"].as_u64().unwrap().to_string()];
            assert_eq!(f["material"], mat);
            for v in f["vertices"].as_array().unwrap() {
                let p = &m["vertices"][v.as_u64().unwrap().to_string()];
                assert_eq!(p[2].as_f64().unwrap() - 0.75 * p[0].as_f64().unwrap(), h);
            }
        }
    }
    for x in [0., 0.875] {
        let hit = ok(
            c,
            json!({"command":"ray_cast","origin":[x,0.0625,(lo+hi)/2.+0.75*x],"direction":[0,0,1]}),
        );
        if x == 0. {
            assert_eq!(hit["hit"], Value::Null);
        } else {
            let id = hit["hit"]["face"].as_u64().unwrap();
            assert_eq!(
                m["faces"][id.to_string()]["material"],
                if reverse { 81 } else { 82 }
            );
        }
    }
}
#[test]
fn reference_parting_cut_discovery_program_preview_replay_and_reversal() {
    for reverse in [false, true] {
        let mut c = Client::reference();
        let caps = ok(&mut c, json!({"command":"capabilities"}));
        assert_eq!(caps["parting_cut"]["native_capability"], "parting_cut_v1");
        for detail in ["compact", "full"] {
            let d = ok(
                &mut c,
                json!({"command":"describe_operation","operation":"parting_cut","detail":detail}),
            );
            assert!(d.to_string().contains("negative_caps"));
            if detail == "full" {
                for form in ["operation", "selection_operation", "program_edit"] {
                    assert!(d["schemas"][form].is_object());
                }
            }
        }
        assert!(
            ok(&mut c, json!({"command":"schema"}))
                .to_string()
                .contains("parting_cut")
        );
        let mut p = fixture();
        if reverse {
            p["steps"][3]["action"]["operation"]["params"]["plane"]["normal"] =
                json!([0.75, 0, -1]);
        }
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":0,"request_id":"part","commands":[{"command":"define_program","program":p}]}),
        );
        check(&mut c, 39. / 64., 89. / 64., reverse);
        let before = ok(&mut c, json!({"command":"get_mesh"}));
        let edit =
            json!([{"command":"set_parameters","values":{"center":1.25,"kerf_width":0.3125}}]);
        let pending = ok(
            &mut c,
            json!({"command":"prepare","expected_revision":1,"request_id":"pose","commands":edit,"detail":"compact"}),
        );
        assert_eq!(
            pending["preview"],
            json!({"vertices":48,"edges":136,"faces":88})
        );
        assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
        ok(
            &mut c,
            json!({"command":"commit","token":pending["token"],"detail":"compact"}),
        );
        check(&mut c, 135. / 128., 185. / 128., reverse);
        assert_eq!(
            ok(
                &mut c,
                json!({"command":"apply","expected_revision":pending["base_revision"],"request_id":"pose","commands":edit,"detail":"compact"})
            )["receipt"]["replayed"],
            true
        );
        let before = ok(&mut c, json!({"command":"get_mesh"}));
        assert_eq!(c.send(json!({"command":"apply","expected_revision":2,"request_id":"zero","commands":[{"command":"set_parameters","values":{"kerf_width":0}}]}))["ok"],false);
        assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    }
}
