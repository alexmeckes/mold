use super::{Client, Value, json};

fn ok(client: &mut Client, request: Value) -> Value {
    let response = client.send(request);
    assert_eq!(response["ok"], true, "{response}");
    response["result"].clone()
}
struct Scratch(std::path::PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts/local")
            .join(format!(
                "face-inspection-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn output_target() -> Value {
    json!({"source":{"kind":"output","step":"panel","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1})
}
fn named_target() -> Value {
    json!({"source":{"kind":"named","name":"candidate_panel"},"entity_kind":"face","min_count":1,"max_count":1})
}
fn profile_command() -> Value {
    json!({"command":"operation","output_prefix":"panel","operation":{"kind":"primitive","parameters":{"kind":"profile","profile":{"outer":{"kind":"rectangle","center":[0,0],"size":[6,4]},"holes":[{"name":"service","shape":{"kind":"rectangle","center":[1,0],"size":[1,1]}}]}}}})
}
fn commands() -> Value {
    let mut commands = vec![
        profile_command(),
        json!({"command":"select_target","name":"candidate_panel","target":output_target()}),
    ];
    for operation in [
        json!({"kind":"set_material","material":7}),
        json!({"kind":"set_face_shading","shading":"smooth"}),
        json!({"kind":"set_corner_uvs","uvs":[[0,0],[2,0],[2,3],[0,3],[0.1,0.2],[0.2,0.2],[0.2,0.4],[0.1,0.4]]}),
        json!({"kind":"game","edit":{"kind":"project_uv","channel":1,"projection":{"kind":"planar","origin":[0.25,0.5,0],"u":[2,0,0],"v":[0,3,0]}}}),
        json!({"kind":"game","edit":{"kind":"set_colors","rgba":[0.125,0.375,0.625,0.875]}}),
    ] {
        commands.push(
            json!({"command":"apply_to_target","target":named_target(),"operation":operation}),
        );
    }
    json!(commands)
}
fn request(identity: &Value, revision: u64, token: Option<&Value>) -> Value {
    let mut request = json!({"command":"inspect_face","expected_document_id":identity,"expected_revision":revision,"target":named_target()});
    if let Some(token) = token {
        request["token"] = token.clone();
    }
    request
}
fn compare_full_mesh(actual: &Value, mesh: &Value) {
    let face_id = actual["id"].as_u64().unwrap();
    let source = mesh["face_details"]
        .as_array()
        .unwrap()
        .iter()
        .find(|face| face["id"] == face_id)
        .unwrap();
    assert_eq!(actual["material"], source["material"]);
    assert_eq!(actual["shading"], source["shading"]);
    let ids = source["vertices"].as_array().unwrap();
    assert_eq!(actual["corner_count"], ids.len());
    let uv1 = &mesh["game_attributes"]["uv1"][face_id.to_string()];
    let rgba = &mesh["game_attributes"]["colors"][face_id.to_string()];
    assert_eq!(actual["uv1_present"], !uv1.is_null());
    assert_eq!(actual["rgba_present"], !rgba.is_null());
    let mut starts = vec![0];
    starts.extend(
        source["hole_starts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|start| start.as_u64().unwrap() as usize),
    );
    starts.push(ids.len());
    assert_eq!(actual["rings"].as_array().unwrap().len(), starts.len() - 1);
    for (ring_index, range) in starts.windows(2).enumerate() {
        let ring = &actual["rings"][ring_index];
        assert_eq!(
            ring["hole_name"],
            if ring_index == 0 {
                Value::Null
            } else {
                source["hole_names"][ring_index - 1].clone()
            }
        );
        assert_eq!(
            ring["corners"].as_array().unwrap().len(),
            range[1] - range[0]
        );
        for (local, index) in (range[0]..range[1]).enumerate() {
            let corner = &ring["corners"][local];
            assert_eq!(corner["vertex_id"], ids[index]);
            assert_eq!(
                corner["position"],
                mesh["vertex_details"][ids[index].as_u64().unwrap().to_string()]
            );
            assert_eq!(corner["uv0"], source["corner_uvs"][index]);
            assert_eq!(
                corner["uv1"],
                if uv1.is_null() {
                    Value::Null
                } else {
                    uv1[index].clone()
                }
            );
            assert_eq!(
                corner["rgba"],
                if rgba.is_null() {
                    Value::Null
                } else {
                    rgba[index].clone()
                }
            );
        }
    }
}

#[test]
fn reference_inspect_face_resolves_candidate_only_named_holes_and_preserves_state() {
    let scratch = Scratch::new();
    let mut client = Client::reference();
    let initial = ok(&mut client, json!({"command":"inspect"}));
    let before = scratch.0.join("before.json");
    let after = scratch.0.join("after.json");
    let prepared = ok(
        &mut client,
        json!({"command":"prepare","request_id":"candidate-face","expected_revision":0,"commands":commands()}),
    );
    // Preparing reserves entity IDs. Measure only the subsequent read-only calls.
    ok(&mut client, json!({"command":"save_compact","path":before}));
    let token = &prepared["token"];
    let request = request(&initial["document_id"], 0, Some(token));
    assert_eq!(
        client.send(self::request(&initial["document_id"], 0, None))["ok"],
        false
    );
    let inspected = ok(&mut client, request.clone());
    assert_eq!(inspected["document_id"], initial["document_id"]);
    assert_eq!(inspected["revision"], 0);
    assert_eq!(inspected["entity_scope"], "unpublished_candidate");
    assert_eq!(inspected["token"], *token);
    compare_full_mesh(&inspected["face"], &prepared["preview"]);
    assert_eq!(inspected["face"]["material"], 7);
    assert_eq!(inspected["face"]["shading"], "smooth");
    assert_eq!(inspected["face"]["corner_count"], 8);
    assert_eq!(inspected["face"]["uv1_present"], true);
    assert_eq!(inspected["face"]["rgba_present"], true);
    for (field, value) in [
        ("expected_document_id", json!("another-document")),
        ("expected_revision", json!(1)),
        ("token", json!("unknown-preview")),
        ("max_corners", json!(0)),
        ("max_corners", json!(257)),
        ("max_corners", json!(7)),
    ] {
        let mut invalid = request.clone();
        invalid[field] = value;
        assert_eq!(client.send(invalid)["ok"], false);
    }
    for (field, value) in [
        ("entity_kind", json!("vertex")),
        ("min_count", json!(0)),
        ("max_count", json!(2)),
    ] {
        let mut invalid = request.clone();
        invalid["target"][field] = value;
        assert_eq!(client.send(invalid)["ok"], false);
    }
    let mut exact_bound = request.clone();
    exact_bound["max_corners"] = json!(8);
    assert_eq!(ok(&mut client, exact_bound), inspected);
    assert_eq!(ok(&mut client, request.clone()), inspected);
    assert_eq!(ok(&mut client, json!({"command":"inspect"})), initial);
    ok(&mut client, json!({"command":"save_compact","path":after}));
    assert_eq!(
        std::fs::read(before).unwrap(),
        std::fs::read(after).unwrap()
    );
    // Successful publication proves observations and all rejected requests retained this exact token.
    ok(&mut client, json!({"command":"commit","token":token}));
    let published = ok(&mut client, self::request(&initial["document_id"], 1, None));
    assert_eq!(published["entity_scope"], "published");
    assert_eq!(published["token"], Value::Null);
    assert_eq!(published["face"], inspected["face"]);
    let full = ok(&mut client, json!({"command":"inspect"}));
    compare_full_mesh(&published["face"], &full["mesh"]);
    let mut consumed = request;
    consumed["expected_revision"] = json!(1);
    assert_eq!(client.send(consumed)["ok"], false);
    let pending = ok(
        &mut client,
        json!({"command":"prepare","request_id":"discard-face","expected_revision":1,"commands":[{"command":"select_target","name":"alias","target":named_target()}]}),
    );
    ok(
        &mut client,
        json!({"command":"discard","token":pending["token"]}),
    );
    assert_eq!(
        client.send(self::request(
            &initial["document_id"],
            1,
            Some(&pending["token"])
        ))["ok"],
        false
    );
}

#[test]
fn reference_inspect_face_reports_optional_absence_and_rejects_other_session_modes() {
    let mut client = Client::reference();
    ok(
        &mut client,
        json!({"command":"apply","request_id":"plain-face","expected_revision":0,"commands":[profile_command(),{"command":"select_target","name":"candidate_panel","target":output_target()}]}),
    );
    let full = ok(&mut client, json!({"command":"inspect"}));
    let inspected = ok(&mut client, request(&full["document_id"], 1, None));
    assert_eq!(inspected["face"]["uv1_present"], false);
    assert_eq!(inspected["face"]["rgba_present"], false);
    compare_full_mesh(&inspected["face"], &full["mesh"]);
    let description = ok(
        &mut client,
        json!({"command":"describe_command","command_name":"inspect_face"}),
    );
    assert!(description["request_schema"]["properties"]["token"].is_object());
    assert!(description["request_schema"]["properties"]["max_corners"].is_object());
    for mode in ["asset_begin", "precise_begin"] {
        let mut client = Client::reference();
        let initial = ok(&mut client, json!({"command":"inspect"}));
        ok(&mut client, json!({"command":mode,"expected_revision":0}));
        assert_eq!(
            client.send(request(&initial["document_id"], 0, None))["ok"],
            false
        );
    }
}

#[test]
fn reference_inspect_face_tokens_are_local_to_each_loaded_session() {
    let scratch = Scratch::new();
    let checkpoint = scratch.0.join("shared.json");
    let mut author = Client::reference();
    ok(
        &mut author,
        json!({"command":"apply","request_id":"shared-face","expected_revision":0,"commands":[profile_command(),{"command":"select_target","name":"candidate_panel","target":output_target()}]}),
    );
    ok(
        &mut author,
        json!({"command":"save_compact","path":checkpoint}),
    );
    let mut first = Client::reference();
    let mut second = Client::reference();
    let first_state = ok(
        &mut first,
        json!({"command":"load","path":checkpoint,"expected_revision":0,"detail":"compact"}),
    );
    let second_state = ok(
        &mut second,
        json!({"command":"load","path":checkpoint,"expected_revision":0,"detail":"compact"}),
    );
    assert_eq!(first_state["document_id"], second_state["document_id"]);
    assert_eq!(first_state["revision"], second_state["revision"]);
    let prepare = |id: &str, material: u32| {
        json!({"command":"prepare","request_id":id,"expected_revision":1,"commands":[
            {"command":"apply_to_target","target":{"source":{"kind":"vertices","target":named_target()},"entity_kind":"vertex","min_count":8,"max_count":8},"operation":{"kind":"transform","matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0,0,material]}},
            {"command":"apply_to_target","target":named_target(),"operation":{"kind":"set_material","material":material}}
        ]})
    };
    // Each is this process's first prepared transaction at the identical loaded revision.
    let first_candidate = ok(&mut first, prepare("first-candidate", 3));
    let second_candidate = ok(&mut second, prepare("second-candidate", 9));
    let first_token = &first_candidate["token"];
    let second_token = &second_candidate["token"];
    let identity = &first_state["document_id"];
    for (client, foreign) in [(&mut first, second_token), (&mut second, first_token)] {
        assert_eq!(
            client.send(request(identity, 1, Some(foreign)))["ok"],
            false
        );
        assert_eq!(
            client.send(json!({"command":"commit","token":foreign}))["ok"],
            false
        );
    }
    for (client, own, material) in [(&mut first, first_token, 3), (&mut second, second_token, 9)] {
        let inspected = ok(client, request(identity, 1, Some(own)));
        assert_eq!(inspected["entity_scope"], "unpublished_candidate");
        assert_eq!(inspected["face"]["material"], material);
        for ring in inspected["face"]["rings"].as_array().unwrap() {
            for corner in ring["corners"].as_array().unwrap() {
                assert_eq!(corner["position"][2].as_f64().unwrap(), f64::from(material));
            }
        }
        ok(client, json!({"command":"commit","token":own}));
        let published = ok(client, request(identity, 2, None));
        assert_eq!(published["face"]["material"], material);
    }
}
