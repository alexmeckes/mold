//! Independent source documents and CPU reference surface attachment recipes.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "surface-asset-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> Result<PolyMesh, String> {
        self.calls += 1;
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn executor() -> Reference {
    Reference { calls: 0 }
}
fn command(v: Value) -> Command {
    serde_json::from_value(v).unwrap()
}
fn lit(v: f64) -> Value {
    json!({"kind":"literal","value":v})
}
fn reference(n: &str) -> Value {
    json!({"kind":"reference","name":n})
}
fn frame(x: f64) -> Value {
    json!({"translation":[x,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
fn target() -> Value {
    json!({"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6})
}
fn part(n: &str) -> Command {
    command(
        json!({"command":"define_part","name":n,"program":{"version":1,"parameters":{"height":{"value":2.,"min":1.,"max":6.}},"steps":[{"name":"body","action":{"kind":"box","size":[2,2,{"parameter":"height","scale":1,"offset":0}]}}]},"sockets":{"authored":frame(0.)}}),
    )
}
fn pattern() -> Value {
    json!({"name":"studs","part":"stud","base_frame":frame(0.),"tolerance":1e-6,"pattern":{"kind":"surface","target":{"part":"host","target":target(),"frame":frame(10.)},"samples":[[0.2000000000009,0.3,3],[-0.4,0.3,3]],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":4,"normal_policy":"hit_triangle","ambiguity":"reject","anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_forward":[1,0,0],"normal_offset":lit(0.25),"roll":lit(0.)}})
}
fn socket() -> Value {
    json!({"part":"host","name":"mount","target":target(),"sample":[0.4,-0.3,3],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":4,"normal_policy":"hit_triangle","ambiguity":"reject","forward":[1,0,0],"normal_offset":lit(0.1),"roll":lit(0.),"tolerance":1e-6})
}
fn set(p: Value) -> Command {
    command(json!({"command":"set_patterns","patterns":[p]}))
}
fn sockets(s: Value) -> Command {
    command(json!({"command":"set_surface_sockets","sockets":s}))
}
fn instances(snap: bool) -> Command {
    let mut v = vec![
        json!({"name":"host_instance","part":"host","placement":{"kind":"frame","frame":frame(30.)}}),
    ];
    if snap {
        v.push(json!({"name":"attached","part":"stud","placement":{"kind":"snap","target_instance":"host_instance","target_socket":"mount","source_socket":"authored"}}));
    }
    command(json!({"command":"set_instances","instances":v}))
}
fn setup() -> AssetDocument {
    let mut a = AssetDocument::new().unwrap();
    a.apply(
        0,
        "create",
        vec![
            part("host"),
            part("stud"),
            part("fixed"),
            set(pattern()),
            sockets(json!([socket()])),
            instances(true),
        ],
        &mut executor(),
    )
    .unwrap();
    a
}
fn near(a: [f64; 3], b: [f64; 3], tol: f64) {
    for i in 0..3 {
        assert!((a[i] - b[i]).abs() < tol, "{a:?} != {b:?}");
    }
}
#[test]
fn named_surface_samples_preserve_local_witnesses_and_explicit_asset_frame() {
    let a = setup();
    let r = a.inspect_surface_pattern(1, "studs").unwrap();
    let mesh = a.part("host").unwrap().mesh();
    assert_eq!(r.entity_scope, "published_asset");
    assert_eq!(r.coordinate_space, "target_part_local");
    assert_eq!(r.source_document_id, a.part("host").unwrap().id());
    assert_eq!(r.instance_document_id, a.part("stud").unwrap().id());
    let s = &r.samples[0];
    assert_eq!(s.origin, [0.2000000000009, 0.3, 3.]);
    near(s.contact.point, [s.origin[0], 0.3, 1.], 1e-12);
    near(s.frame.translation.map(f64::from), [10.2, 0.3, 1.25], 1e-6);
    assert_eq!(s.frame_space, "asset");
    let reconstructed = std::array::from_fn(|k| {
        s.contact_vertices
            .iter()
            .zip(s.contact.barycentric)
            .map(|(v, w)| f64::from(mesh.vertices[v][k]) * w)
            .sum()
    });
    near(reconstructed, s.contact.point, 1e-12);
    assert!(
        s.normal_vertices
            .iter()
            .all(|v| mesh.faces[&s.contact.normal_face].vertices.contains(v))
    );
    let sockets = a.inspect_surface_sockets(1).unwrap();
    let socket = &sockets.sockets[0];
    assert_eq!(socket.frame_space, "part_local");
    near(
        socket.frame.translation.map(f64::from),
        [0.4, -0.3, 1.1],
        1e-6,
    );
    let resolved = a.resolve().unwrap();
    let snap = resolved
        .instances
        .iter()
        .find(|i| i.name == "attached")
        .unwrap();
    near(
        snap.frame.translation.map(f64::from),
        [30.4, -0.3, 1.1],
        2e-6,
    );
    assert!(
        a.inspect().dependency_graph["surface_socket:host:mount"]
            .contains(&"part:host:surface".into())
    );
    assert_eq!(a.inspect().pattern_membership["studs[1]"].index, vec![1]);
    assert!(a.inspect_surface_pattern(0, "studs").is_err());
    assert!(a.inspect_surface_sockets(0).is_err());
}
#[test]
fn source_updates_preview_stations_sockets_and_snap_without_rebuilding_members() {
    let mut a = setup();
    let mut p = pattern();
    p["pattern"]["normal_offset"] = reference("offset");
    let def = command(
        json!({"command":"set_parametric","definition":{"parameters":{"height":{"value":2.,"min":1.,"max":6.},"offset":{"value":0.25,"min":0.,"max":1.}},"derived":{},"bindings":[{"kind":"part_parameter","part":"host","parameter":"height","value":reference("height")}]}}),
    );
    a.apply(1, "bind", vec![def, set(p)], &mut executor())
        .unwrap();
    let before = a.to_json().unwrap();
    let source = a.part("stud").unwrap().to_json().unwrap();
    let fixed = a.part("fixed").unwrap().to_json().unwrap();
    let edit =
        command(json!({"command":"set_asset_parameters","values":{"height":4.,"offset":0.5}}));
    let mut ex = executor();
    let preview = a.preview(2, vec![edit.clone()], &mut ex);
    assert!(preview.valid, "{:?}", preview.diagnostic);
    assert_eq!(ex.calls, 1);
    let changes = preview.changes.unwrap();
    assert_eq!(changes.affected_parts, vec!["host"]);
    let r = &changes.surface_patterns["studs"];
    assert_eq!(r.entity_scope, "unpublished_asset_candidate");
    assert_eq!(r.source_revision, 2);
    near(
        r.samples[0].frame.translation.map(f64::from),
        [10.2, 0.3, 2.5],
        1e-6,
    );
    assert_eq!(
        changes.surface_sockets[0].entity_scope,
        "unpublished_asset_candidate"
    );
    assert!(changes.changed_sockets.contains(&"host.mount".into()));
    assert!(changes.moved_instances.contains(&"attached".into()));
    assert_eq!(a.to_json().unwrap(), before);
    let mut ex = executor();
    a.apply(2, "edit", vec![edit.clone()], &mut ex).unwrap();
    assert_eq!(ex.calls, 1);
    assert_eq!(a.part("stud").unwrap().to_json().unwrap(), source);
    assert_eq!(a.part("fixed").unwrap().to_json().unwrap(), fixed);
    assert!(a.apply(0, "edit", vec![edit], &mut ex).unwrap().replayed);
    a.undo(3).unwrap();
    near(
        a.inspect_surface_sockets(4).unwrap().sockets[0]
            .frame
            .translation
            .map(f64::from),
        [0.4, -0.3, 1.1],
        1e-6,
    );
    a.redo(4).unwrap();
    near(
        a.inspect_surface_sockets(5).unwrap().sockets[0]
            .frame
            .translation
            .map(f64::from),
        [0.4, -0.3, 2.1],
        1e-6,
    );
}
#[test]
fn actual_projection_miss_ambiguity_and_invalid_target_frames_rollback() {
    let mut a = setup();
    let before = a.to_json().unwrap();
    let mut cases = vec![];
    let mut p = pattern();
    p["pattern"]["samples"] = json!([[3, 0, 3]]);
    cases.push((p, "sample 0 missed"));
    let mut p = pattern();
    p["pattern"]["samples"] = json!([[1, 0.2, 3]]);
    cases.push((p, "ambig"));
    let mut p = pattern();
    p["pattern"]["target_forward"] = json!([0, 0, 1]);
    cases.push((p, "tangent frame"));
    let mut p = pattern();
    p["pattern"]["target"]["part"] = json!("missing");
    cases.push((p, "missing surface target part"));
    let mut p = pattern();
    p["pattern"]["target"]["target"]["min_count"] = json!(5);
    p["pattern"]["target"]["target"]["max_count"] = json!(5);
    cases.push((p, "target mismatch"));
    for (i, (p, expected)) in cases.into_iter().enumerate() {
        let preview = a.preview(1, vec![set(p.clone())], &mut executor());
        assert!(!preview.valid);
        let d = preview.diagnostic.unwrap();
        assert!(d.message.contains(expected), "{d:?}");
        assert!(d.part.is_some());
        assert!(
            a.apply(1, format!("bad{i}"), vec![set(p)], &mut executor())
                .is_err()
        );
        assert_eq!(a.to_json().unwrap(), before);
    }
}
#[test]
fn derived_socket_conflicts_removal_and_dangling_snaps_are_atomic() {
    let mut a = setup();
    let before = a.to_json().unwrap();
    let mut s = socket();
    s["name"] = json!("authored");
    let preview = a.preview(1, vec![sockets(json!([s]))], &mut executor());
    assert!(!preview.valid);
    assert!(
        preview
            .diagnostic
            .unwrap()
            .message
            .contains("cannot overwrite authored")
    );
    let binding = command(
        json!({"command":"set_parametric","definition":{"parameters":{},"derived":{},"bindings":[{"kind":"socket_translation","part":"host","socket":"mount","value":[lit(0.),lit(0.),lit(0.)],"tolerance":1e-6}]}}),
    );
    let preview = a.preview(1, vec![binding], &mut executor());
    assert!(!preview.valid);
    assert!(preview.diagnostic.unwrap().message.contains("conflicts"));
    let preview = a.preview(1, vec![sockets(json!([]))], &mut executor());
    assert!(!preview.valid);
    assert!(preview.diagnostic.unwrap().message.contains("socket"));
    assert_eq!(a.to_json().unwrap(), before);
    a.apply(
        1,
        "remove",
        vec![sockets(json!([])), instances(false)],
        &mut executor(),
    )
    .unwrap();
    let i = a.inspect();
    assert!(!i.parts["host"].sockets.contains_key("mount"));
    assert!(i.parts["host"].sockets.contains_key("authored"));
    assert!(i.surface_socket_definitions.is_empty());
    assert!(i.surface_sockets.is_empty());
}
fn tree(depth: usize) -> Value {
    if depth == 0 {
        lit(0.)
    } else {
        json!({"kind":"add","left":tree(depth-1),"right":tree(depth-1)})
    }
}
#[test]
fn aggregate_instances_socket_definitions_and_shared_expression_budget_preflight() {
    let a = setup();
    let mut ex = executor();
    let mut p = pattern();
    p["pattern"]["samples"] = json!([]);
    assert!(!a.preview(1, vec![set(p)], &mut ex).valid);
    let many = (0..65)
        .map(|i| {
            let mut p = pattern();
            p["name"] = json!(format!("p{i}"));
            p["pattern"]["samples"] = json!(vec![[0.2, 0.3, 3.]; 16]);
            p
        })
        .collect::<Vec<_>>();
    let c = command(json!({"command":"set_patterns","patterns":many}));
    assert!(!a.preview(1, vec![c], &mut ex).valid);
    let many = (0..129)
        .map(|i| {
            let mut s = socket();
            s["name"] = json!(format!("s{i}"));
            s
        })
        .collect::<Vec<_>>();
    assert!(!a.preview(1, vec![sockets(json!(many))], &mut ex).valid);
    let many = (0..64)
        .map(|i| {
            let mut s = socket();
            s["name"] = json!(format!("s{i}"));
            s["normal_offset"] = tree(5);
            s["roll"] = tree(5);
            s
        })
        .collect::<Vec<_>>();
    let p = a.preview(1, vec![sockets(json!(many))], &mut ex);
    assert!(!p.valid);
    assert!(p.diagnostic.unwrap().message.contains("32/4096"));
    assert_eq!(ex.calls, 0);
}
fn canonicalize<T: serde::de::DeserializeOwned + serde::Serialize>(v: &mut Value) {
    *v = serde_json::to_value(serde_json::from_value::<T>(v.clone()).unwrap()).unwrap();
}
fn rechecksum(value: &mut Value) {
    // Reproduce typed native f32 boundaries; embedded ordinary documents stay Values.
    for r in value["payload"]["records"].as_array_mut().unwrap() {
        for p in r["recipes"].as_array_mut().unwrap() {
            canonicalize::<OperationPlan>(&mut p["plan"]);
            canonicalize::<PolyMesh>(&mut p["output"]);
        }
        canonicalize::<mesh_document::local_parts::Receipt>(&mut r["receipt"]);
        canonicalize::<Vec<Command>>(&mut r["commands"]);
    }
    for s in value["payload"]["snapshots"].as_array_mut().unwrap() {
        canonicalize::<Vec<mesh_model::assembly::Instance>>(&mut s["instances"]);
        if s.get("authored_instances").is_some() {
            canonicalize::<Vec<mesh_model::assembly::Instance>>(&mut s["authored_instances"]);
        }
        if s.get("parametric").is_some() {
            canonicalize::<mesh_document::local_parts::ParametricDefinition>(&mut s["parametric"]);
        }
        if s.get("patterns").is_some() {
            canonicalize::<Vec<mesh_document::local_parts::Pattern>>(&mut s["patterns"]);
        }
        if s.get("surface_sockets").is_some() {
            canonicalize::<Vec<mesh_document::local_parts::SurfaceSocket>>(
                &mut s["surface_sockets"],
            );
        }
        for p in s["parts"].as_object_mut().unwrap().values_mut() {
            canonicalize::<std::collections::BTreeMap<String, mesh_model::assembly::Frame>>(
                &mut p["sockets"],
            );
        }
    }
    let bytes = serde_json::to_vec(&value["payload"]).unwrap();
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    value["checksum"] = json!(format!("fnv1a64:{hash:016x}"));
}
#[test]
fn native_retains_current_and_undone_capability_rejects_semantic_tamper_and_loads_old() {
    let mut a = setup();
    let text = a.to_json().unwrap();
    let b = AssetDocument::from_json(&text).unwrap();
    assert_eq!(b.to_json().unwrap(), text);
    assert_eq!(
        a.inspect_surface_pattern(1, "studs").unwrap(),
        b.inspect_surface_pattern(1, "studs").unwrap()
    );
    assert_eq!(
        a.inspect_surface_sockets(1).unwrap(),
        b.inspect_surface_sockets(1).unwrap()
    );
    a.undo(1).unwrap();
    let text = a.to_json().unwrap();
    let mut missing: Value = serde_json::from_str(&text).unwrap();
    missing["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap()
        .retain(|v| v != "surface_asset_attachments_v1");
    rechecksum(&mut missing);
    let error = AssetDocument::from_json(&missing.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("surface_asset_attachments_v1"), "{error}");
    let mut tampered: Value = serde_json::from_str(&text).unwrap();
    let snapshot = tampered["payload"]["snapshots"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s.get("surface_sockets").is_some())
        .unwrap();
    snapshot["parts"]["host"]["sockets"]["mount"]["translation"][2] = json!(0.75);
    rechecksum(&mut tampered);
    let error = AssetDocument::from_json(&tampered.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("native asset bindings differ"), "{error}");
    let mut old = AssetDocument::new().unwrap();
    old.apply(0, "old", vec![part("host")], &mut executor())
        .unwrap();
    let old = old.to_json().unwrap();
    assert!(!old.contains("surface_asset_attachments_v1"));
    assert!(!old.contains("surface_sockets"));
    assert_eq!(
        AssetDocument::from_json(&old).unwrap().to_json().unwrap(),
        old
    );
}

fn logical_outer_capability(text: &str) -> bool {
    let value: Value = serde_json::from_str(text).unwrap();
    value["payload"]["required_capabilities"]
        .as_array()
        .unwrap()
        .contains(&json!("logical_face_normals_v1"))
}
fn reject_missing_logical_outer_capability(text: &str) {
    let mut value: Value = serde_json::from_str(text).unwrap();
    value["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap()
        .retain(|value| value != "logical_face_normals_v1");
    rechecksum(&mut value);
    let error = AssetDocument::from_json(&value.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("logical_face_normals_v1"), "{error}");
}
#[test]
fn logical_face_asset_patterns_and_sockets_guard_current_undone_and_abandoned_records() {
    for use_pattern in [true, false] {
        let mut asset = setup();
        let legacy = asset.to_json().unwrap();
        assert!(!logical_outer_capability(&legacy));
        assert_eq!(
            AssetDocument::from_json(&legacy)
                .unwrap()
                .to_json()
                .unwrap(),
            legacy
        );
        let edit = if use_pattern {
            let mut value = pattern();
            value["pattern"]["normal_policy"] = json!("logical_face");
            set(value)
        } else {
            let mut value = socket();
            value["normal_policy"] = json!("logical_face");
            sockets(json!([value]))
        };
        asset
            .apply(1, "logical", vec![edit], &mut executor())
            .unwrap();
        for stage in 0..3 {
            if stage == 1 {
                asset.undo(asset.revision()).unwrap();
            }
            if stage == 2 {
                asset
                    .apply(
                        asset.revision(),
                        "branch",
                        vec![set(pattern())],
                        &mut executor(),
                    )
                    .unwrap();
            }
            let text = asset.to_json().unwrap();
            assert!(logical_outer_capability(&text));
            assert_eq!(
                AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
                text
            );
            reject_missing_logical_outer_capability(&text);
            if stage == 2 {
                let value: Value = serde_json::from_str(&text).unwrap();
                let records = value["payload"]["records"].as_array().unwrap();
                let history = value["payload"]["history"].as_array().unwrap();
                let contains_logical = |record: &Value| {
                    let commands: Vec<Command> =
                        serde_json::from_value(record["commands"].clone()).unwrap();
                    commands.iter().any(|command| match command {
                        Command::SetPatterns { patterns } => patterns.iter().any(|pattern| {
                            matches!(
                                &pattern.pattern,
                                mesh_document::local_parts::PatternKind::Surface {
                                    normal_policy: mesh_model::conform::NormalPolicy::LogicalFace,
                                    ..
                                }
                            )
                        }),
                        Command::SetSurfaceSockets { sockets } => sockets.iter().any(|socket| {
                            socket.normal_policy == mesh_model::conform::NormalPolicy::LogicalFace
                        }),
                        _ => false,
                    })
                };
                assert!(records.iter().any(contains_logical));
                assert!(
                    history
                        .iter()
                        .all(|index| !contains_logical(&records[index.as_u64().unwrap() as usize]))
                );
            }
        }
    }
}

fn logical_part_program(policy: &str) -> mesh_document::program::Program {
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":[
        {"name":"target","action":{"kind":"game_surface","surface":{"kind":"grid","size":[4,4],"divisions":[1,1]},"origin":[0,0,0],"material":0}},
        {"name":"source","action":{"kind":"game_surface","surface":{"kind":"grid","size":[0.2,0.2],"divisions":[1,1]},"origin":[0,0,1],"material":0}},
        {"name":"seat","action":{"kind":"edit","target":{"source":{"kind":"vertices","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1}},"entity_kind":"vertex","min_count":4,"max_count":4},"operation":{"kind":"conform_surface","target_selection":"target.faces","projection":{"kind":"nearest"},"max_distance":2,"offset":0.1,"miss":"reject","normal_policy":policy,"ambiguity":"reject"}}}
    ]})).unwrap()
}
#[test]
fn logical_face_embedded_parts_and_edit_part_commands_require_only_used_asset_capability() {
    for policy in ["hit_triangle", "interpolated_smooth", "logical_face"] {
        let mut asset = AssetDocument::new().unwrap();
        asset
            .apply(
                0,
                "part",
                vec![Command::DefinePart {
                    name: "host".into(),
                    program: logical_part_program(policy),
                    sockets: Default::default(),
                }],
                &mut executor(),
            )
            .unwrap();
        let text = asset.to_json().unwrap();
        assert_eq!(logical_outer_capability(&text), policy == "logical_face");
        assert_eq!(
            AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
            text
        );
        if policy == "logical_face" {
            reject_missing_logical_outer_capability(&text);
        }
    }
    let mut asset = AssetDocument::new().unwrap();
    asset
        .apply(
            0,
            "legacy-part",
            vec![Command::DefinePart {
                name: "host".into(),
                program: logical_part_program("hit_triangle"),
                sockets: Default::default(),
            }],
            &mut executor(),
        )
        .unwrap();
    asset
        .apply(
            1,
            "edit-part",
            vec![Command::EditPart {
                part: "host".into(),
                commands: vec![mesh_document::Command::ReplaceProgram {
                    program: logical_part_program("logical_face"),
                }],
            }],
            &mut executor(),
        )
        .unwrap();
    asset.undo(2).unwrap();
    asset
        .apply(3, "abandon-part-edit", vec![part("other")], &mut executor())
        .unwrap();
    let text = asset.to_json().unwrap();
    assert!(logical_outer_capability(&text));
    assert_eq!(
        AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
        text
    );
    reject_missing_logical_outer_capability(&text);
}

fn station_index_asset_program(
    policy: Option<&str>,
    named: bool,
) -> mesh_document::program::Program {
    let shape = json!({"scale":[[1,1],[1,1],[1,1],[1,1]],"twist":[0,0,0,0]});
    let control = json!([[0, 0, 0], [0, 0, 1], [0, 0, 2], [0, 0, 3]]);
    let points = json!([[-0.1, -0.1], [0.1, -0.1], [0.1, 0.1], [-0.1, 0.1]]);
    let mut action = if named {
        json!({"kind":"sweep_resources","curve":"route","profile":"section","spans":[shape],"up":[1,0,0],"capped":true,"material":0})
    } else {
        json!({"kind":"multi_sweep","params":{"profile":points,"spans":[{"control_points":control,"segments":4,"scale":shape["scale"],"twist":shape["twist"]}],"up":[1,0,0],"capped":true,"material":0}})
    };
    if let Some(policy) = policy {
        if named {
            action["side_v_policy"] = json!(policy);
        } else {
            action["params"]["side_v_policy"] = json!(policy);
        }
    }
    let steps = if named {
        json!([
            {"name":"route","action":{"kind":"define_curve","spans":[{"control_points":control,"segments":4}]}},
            {"name":"section","action":{"kind":"define_profile","outer":{"kind":"polygon","points":points},"holes":[]}},
            {"name":"sweep","action":action}
        ])
    } else {
        json!([{"name":"sweep","action":action}])
    };
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":steps})).unwrap()
}
fn assert_station_index_asset_native(asset: &AssetDocument, required: bool) {
    let text = asset.to_json().unwrap();
    let mut value: Value = serde_json::from_str(&text).unwrap();
    let caps = value["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap();
    assert_eq!(caps.contains(&json!("station_index_sweep_uv_v1")), required);
    assert_eq!(
        AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
        text
    );
    if required {
        caps.retain(|cap| cap != "station_index_sweep_uv_v1");
        rechecksum(&mut value);
        let error = AssetDocument::from_json(&value.to_string())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("station_index_sweep_uv_v1"), "{error}");
    }
}
#[test]
fn station_index_sweep_uv_asset_embedded_parts_default_history_redo_and_abandoned_edit() {
    for named in [false, true] {
        for policy in [None, Some("chord_distance"), Some("station_index")] {
            let mut asset = AssetDocument::new().unwrap();
            asset
                .apply(
                    0,
                    "part",
                    vec![Command::DefinePart {
                        name: "host".into(),
                        program: station_index_asset_program(policy, named),
                        sockets: Default::default(),
                    }],
                    &mut executor(),
                )
                .unwrap();
            assert_station_index_asset_native(&asset, policy == Some("station_index"));
            asset.undo(asset.revision()).unwrap();
            assert_station_index_asset_native(&asset, policy == Some("station_index"));
            asset.redo(asset.revision()).unwrap();
            assert_station_index_asset_native(&asset, policy == Some("station_index"));
        }
        let mut asset = AssetDocument::new().unwrap();
        asset
            .apply(
                0,
                "legacy-part",
                vec![Command::DefinePart {
                    name: "host".into(),
                    program: station_index_asset_program(None, named),
                    sockets: Default::default(),
                }],
                &mut executor(),
            )
            .unwrap();
        asset
            .apply(
                1,
                "station-edit",
                vec![Command::EditPart {
                    part: "host".into(),
                    commands: vec![mesh_document::Command::ReplaceProgram {
                        program: station_index_asset_program(Some("station_index"), named),
                    }],
                }],
                &mut executor(),
            )
            .unwrap();
        assert_station_index_asset_native(&asset, true);
        asset.undo(asset.revision()).unwrap();
        assert_station_index_asset_native(&asset, true);
        asset
            .apply(
                asset.revision(),
                "branch",
                vec![Command::DefinePart {
                    name: "other".into(),
                    program: station_index_asset_program(None, named),
                    sockets: Default::default(),
                }],
                &mut executor(),
            )
            .unwrap();
        assert_station_index_asset_native(&asset, true);
    }
}

fn simplified_asset_program(simplify: bool) -> mesh_document::program::Program {
    let mut steps = vec![
        json!({"name":"source","action":{"kind":"define_path","points":[[0,0,0],[0.5,0,0],[1,0,0]]}}),
    ];
    if simplify {
        steps.push(json!({"name":"simple","action":{"kind":"derive_path","path":"source","edit":{"kind":"simplify","max_deviation":0,"max_stations":2}}}));
    }
    steps.push(json!({"name":"box","action":{"kind":"box","size":[1,1,1]}}));
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":steps})).unwrap()
}
fn assert_simplified_asset(asset: &AssetDocument, required: bool) {
    let text = asset.to_json().unwrap();
    assert_eq!(
        AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
        text
    );
    let mut value: Value = serde_json::from_str(&text).unwrap();
    let caps = value["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap();
    assert_eq!(caps.contains(&json!("path_simplification_v1")), required);
    if required {
        caps.retain(|v| v != "path_simplification_v1");
        rechecksum(&mut value);
        assert!(
            AssetDocument::from_json(&value.to_string())
                .err()
                .unwrap()
                .to_string()
                .contains("path_simplification_v1")
        );
    }
}
#[test]
fn path_simplification_asset_native_parts_undo_and_abandoned_edit() {
    for simplify in [false, true] {
        let mut asset = AssetDocument::new().unwrap();
        asset
            .apply(
                0,
                "part",
                vec![Command::DefinePart {
                    name: "host".into(),
                    program: simplified_asset_program(simplify),
                    sockets: Default::default(),
                }],
                &mut executor(),
            )
            .unwrap();
        assert_simplified_asset(&asset, simplify);
        asset.undo(asset.revision()).unwrap();
        assert_simplified_asset(&asset, simplify);
        asset.redo(asset.revision()).unwrap();
        assert_simplified_asset(&asset, simplify);
    }
    let mut asset = AssetDocument::new().unwrap();
    asset
        .apply(
            0,
            "part",
            vec![Command::DefinePart {
                name: "host".into(),
                program: simplified_asset_program(false),
                sockets: Default::default(),
            }],
            &mut executor(),
        )
        .unwrap();
    asset
        .apply(
            1,
            "simplify",
            vec![Command::EditPart {
                part: "host".into(),
                commands: vec![mesh_document::Command::ReplaceProgram {
                    program: simplified_asset_program(true),
                }],
            }],
            &mut executor(),
        )
        .unwrap();
    asset.undo(asset.revision()).unwrap();
    asset
        .apply(
            asset.revision(),
            "branch",
            vec![Command::DefinePart {
                name: "other".into(),
                program: simplified_asset_program(false),
                sockets: Default::default(),
            }],
            &mut executor(),
        )
        .unwrap();
    assert_simplified_asset(&asset, true);
}

fn clothoid_asset_program(simplify: bool) -> mesh_document::program::Program {
    let mut steps = vec![
        json!({"name":"source","action":{"kind":"define_path","points":[[0,0,0],[0.5,0,0],[1,0,0]]}}),
    ];
    if simplify {
        steps.push(json!({"name":"easement","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0,"end_curvature":0,"segments":4}}));
    }
    steps.push(json!({"name":"box","action":{"kind":"box","size":[1,1,1]}}));
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":steps})).unwrap()
}
fn assert_clothoid_asset(asset: &AssetDocument, required: bool) {
    let text = asset.to_json().unwrap();
    assert_eq!(
        AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
        text
    );
    let mut value: Value = serde_json::from_str(&text).unwrap();
    let caps = value["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap();
    assert_eq!(caps.contains(&json!("clothoid_paths_v1")), required);
    if required {
        caps.retain(|v| v != "clothoid_paths_v1");
        rechecksum(&mut value);
        assert!(
            AssetDocument::from_json(&value.to_string())
                .err()
                .unwrap()
                .to_string()
                .contains("clothoid_paths_v1")
        );
    }
}
#[test]
fn clothoid_paths_asset_native_parts_undo_and_abandoned_edit() {
    for simplify in [false, true] {
        let mut asset = AssetDocument::new().unwrap();
        asset
            .apply(
                0,
                "part",
                vec![Command::DefinePart {
                    name: "host".into(),
                    program: clothoid_asset_program(simplify),
                    sockets: Default::default(),
                }],
                &mut executor(),
            )
            .unwrap();
        assert_clothoid_asset(&asset, simplify);
        asset.undo(asset.revision()).unwrap();
        assert_clothoid_asset(&asset, simplify);
        asset.redo(asset.revision()).unwrap();
        assert_clothoid_asset(&asset, simplify);
    }
    let mut asset = AssetDocument::new().unwrap();
    asset
        .apply(
            0,
            "part",
            vec![Command::DefinePart {
                name: "host".into(),
                program: clothoid_asset_program(false),
                sockets: Default::default(),
            }],
            &mut executor(),
        )
        .unwrap();
    asset
        .apply(
            1,
            "simplify",
            vec![Command::EditPart {
                part: "host".into(),
                commands: vec![mesh_document::Command::ReplaceProgram {
                    program: clothoid_asset_program(true),
                }],
            }],
            &mut executor(),
        )
        .unwrap();
    asset.undo(asset.revision()).unwrap();
    asset
        .apply(
            asset.revision(),
            "branch",
            vec![Command::DefinePart {
                name: "other".into(),
                program: clothoid_asset_program(false),
                sockets: Default::default(),
            }],
            &mut executor(),
        )
        .unwrap();
    assert_clothoid_asset(&asset, true);
}

fn analytic_station_asset_program(enabled: bool) -> mesh_document::program::Program {
    let mut sweep = json!({"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,0,1],"capped":true,"material":0});
    if enabled {
        sweep["station_frames"] = json!("analytic_clothoid");
    }
    serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"route","action":{"kind":"define_clothoid","start":[0,0,0],"start_direction":[1,0,0],"normal":[0,0,1],"length":2,"start_curvature":0,"end_curvature":0.3,"segments":8}},{"name":"section","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[0.2,0.2]},"holes":[]}},{"name":"rail","action":sweep}]})).unwrap()
}
fn check_station_asset(asset: &AssetDocument, required: bool) {
    let text = asset.to_json().unwrap();
    assert_eq!(
        AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
        text
    );
    let mut value: Value = serde_json::from_str(&text).unwrap();
    let caps = value["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap();
    assert_eq!(caps.contains(&json!("sweep_station_tangents_v1")), required);
    if required {
        caps.retain(|c| c != "sweep_station_tangents_v1");
        rechecksum(&mut value);
        let error = AssetDocument::from_json(&value.to_string())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains("sweep_station_tangents_v1"), "{error}");
    }
}
#[test]
fn sweep_station_tangents_asset_embedded_current_undo_redo_and_abandoned_edit() {
    for enabled in [false, true] {
        let mut asset = AssetDocument::new().unwrap();
        asset
            .apply(
                0,
                "part",
                vec![Command::DefinePart {
                    name: "host".into(),
                    program: analytic_station_asset_program(enabled),
                    sockets: Default::default(),
                }],
                &mut executor(),
            )
            .unwrap();
        check_station_asset(&asset, enabled);
        asset.undo(asset.revision()).unwrap();
        check_station_asset(&asset, enabled);
        asset.redo(asset.revision()).unwrap();
        check_station_asset(&asset, enabled);
    }
    let mut asset = AssetDocument::new().unwrap();
    asset
        .apply(
            0,
            "part",
            vec![Command::DefinePart {
                name: "host".into(),
                program: analytic_station_asset_program(false),
                sockets: Default::default(),
            }],
            &mut executor(),
        )
        .unwrap();
    asset
        .apply(
            1,
            "edit",
            vec![Command::EditPart {
                part: "host".into(),
                commands: vec![mesh_document::Command::ReplaceProgram {
                    program: analytic_station_asset_program(true),
                }],
            }],
            &mut executor(),
        )
        .unwrap();
    asset.undo(asset.revision()).unwrap();
    asset
        .apply(
            asset.revision(),
            "branch",
            vec![Command::DefinePart {
                name: "other".into(),
                program: analytic_station_asset_program(false),
                sockets: Default::default(),
            }],
            &mut executor(),
        )
        .unwrap();
    check_station_asset(&asset, true);
}

#[test]
fn embedded_feature_adapter_checks_unreferenced_native_document_table_entries() {
    // Abandoned DefinePart/EditPart are already covered separately for all five
    // features above. This boundary is distinct: an otherwise valid loaded table
    // entry that no current/history snapshot references must still affect flags.
    for (capability, program) in [
        (
            "logical_face_normals_v1",
            logical_part_program("logical_face"),
        ),
        (
            "station_index_sweep_uv_v1",
            station_index_asset_program(Some("station_index"), true),
        ),
        ("path_simplification_v1", simplified_asset_program(true)),
        ("clothoid_paths_v1", clothoid_asset_program(true)),
        (
            "sweep_station_tangents_v1",
            analytic_station_asset_program(true),
        ),
    ] {
        let mut donor = AssetDocument::new().unwrap();
        donor
            .apply(
                0,
                "donor",
                vec![Command::DefinePart {
                    name: "host".into(),
                    program,
                    sockets: Default::default(),
                }],
                &mut executor(),
            )
            .unwrap();
        let donor: Value = serde_json::from_str(&donor.to_json().unwrap()).unwrap();
        let empty = AssetDocument::new().unwrap();
        let mut value: Value = serde_json::from_str(&empty.to_json().unwrap()).unwrap();
        value["payload"]["documents"] = donor["payload"]["documents"].clone();
        value["payload"]["required_capabilities"] =
            donor["payload"]["required_capabilities"].clone();
        assert!(
            value["payload"]["required_capabilities"]
                .as_array()
                .unwrap()
                .contains(&json!(capability))
        );
        // No synthetic record or snapshot is introduced to make the orphan reachable.
        assert!(value["payload"]["records"].as_array().unwrap().is_empty());
        rechecksum(&mut value);
        let loaded = AssetDocument::from_json(&value.to_string()).unwrap();
        assert!(loaded.inspect().parts.is_empty());
        value["payload"]["required_capabilities"]
            .as_array_mut()
            .unwrap()
            .retain(|cap| cap != capability);
        rechecksum(&mut value);
        let error = AssetDocument::from_json(&value.to_string())
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(capability), "{capability}: {error}");
    }
}
