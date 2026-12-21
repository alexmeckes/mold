use super::{Client, Value, json};
fn ok(c: &mut Client, q: Value) -> Value {
    let r = c.send(q);
    assert_eq!(r["ok"], true, "{r}");
    r["result"].clone()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../docs/examples/attributed-boolean-solid/program.json"
    ))
    .unwrap()
}
// All vertices of this axis-aligned fixture are small integers. Sum oriented
// tetrahedron determinants before division so 1/6 never enters the oracle.
fn pocket_volume_times_six(response: &Value) -> i64 {
    let mesh: mesh_model::PolyMesh = serde_json::from_value(response["mesh"].clone()).unwrap();
    let point = |id: mesh_model::VertexId| {
        mesh.vertices[&id].map(|x| {
            assert!(x.abs() <= 3. && x.fract() == 0.);
            x as i64
        })
    };
    let mut total = 0;
    for face in mesh.faces.values() {
        for ring in face.ring_ranges().unwrap() {
            let a = point(face.vertices[ring.start]);
            for k in ring.start + 1..ring.end - 1 {
                let b = point(face.vertices[k]);
                let c = point(face.vertices[k + 1]);
                total += a[0] * (b[1] * c[2] - b[2] * c[1])
                    + a[1] * (b[2] * c[0] - b[0] * c[2])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]);
            }
        }
    }
    total
}
#[test]
fn attributed_boolean_solid_discovery_painted_pocket_scalar_replay_and_rollback() {
    let mut c = Client::reference();
    for operation in ["attributed_boolean_solid", "attributed_boolean_body"] {
        for detail in ["compact", "full"] {
            let d = ok(
                &mut c,
                json!({"command":"describe_operation","operation":operation,"detail":detail}),
            );
            assert!(d.to_string().contains("attributed_boolean_solid_v1"));
            if detail == "full" {
                assert!(
                    d["schemas"][if operation == "attributed_boolean_body" {
                        "program_action"
                    } else {
                        "operation"
                    }]
                    .is_object()
                );
                assert!(d["schemas"]["selection_operation"].is_null());
            }
        }
    }
    assert!(
        ok(&mut c, json!({"command":"schema"}))
            .to_string()
            .contains("attributed_boolean_body")
    );
    assert!(
        ok(
            &mut c,
            json!({"command":"search_operations","query":"lightmap boolean"})
        )
        .to_string()
        .contains("attributed_boolean")
    );
    ok(
        &mut c,
        json!({"command":"apply","expected_revision":0,"request_id":"pocket","commands":[{"command":"define_program","program":fixture()}]}),
    );
    let i = ok(&mut c, json!({"command":"inspect"}));
    // inspect accumulates per-triangle binary64 volumes.
    assert!(
        i["mesh"]["signed_volume"]
            .as_f64()
            .unwrap()
            .to_bits()
            .abs_diff(44f64.to_bits())
            <= 1
    );
    assert_eq!(i["mesh"]["components"], 1);
    assert_eq!(i["mesh"]["boundary_edges"], 0);
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    assert_eq!(pocket_volume_times_six(&before), 6 * 44);
    let edit = json!([{"command":"set_parameters","values":{"tool_x":1}}]);
    let p = ok(
        &mut c,
        json!({"command":"prepare","expected_revision":1,"request_id":"move","commands":edit,"detail":"compact"}),
    );
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
    ok(
        &mut c,
        json!({"command":"commit","token":p["token"],"detail":"compact"}),
    );
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"ray_cast","origin":[1,0,3],"direction":[0,0,-1]})
        )["hit"]["point"],
        json!([1.0, 0.0, 0.0])
    );
    assert_eq!(
        ok(
            &mut c,
            json!({"command":"apply","expected_revision":p["base_revision"],"request_id":"move","commands":edit})
        )["receipt"]["replayed"],
        true
    );
    let before = ok(&mut c, json!({"command":"get_mesh"}));
    let mut bad = fixture();
    bad["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]["kind"] =
        json!("boolean_body");
    let r=c.send(json!({"command":"apply","expected_revision":2,"request_id":"legacy","commands":[{"command":"replace_program","program":bad}]}));
    assert_eq!(r["ok"], false);
    assert!(
        r.to_string()
            .contains("constant channel per originating face")
    );
    assert_eq!(ok(&mut c, json!({"command":"get_mesh"})), before);
}
