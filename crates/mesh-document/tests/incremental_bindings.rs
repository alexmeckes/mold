//! Binding-only candidates preserve source documents and match complete regeneration.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh, assembly::Placement};
use serde_json::{Value, json};

#[derive(Default)]
struct Reference {
    calls: usize,
    fail: bool,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "incremental-bindings-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        self.calls += 1;
        if self.fail {
            return Err("injected binding execution failure".into());
        }
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn frame(x: f64) -> Value {
    json!({"translation":[x,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
fn lit(value: f64) -> Value {
    json!({"kind":"literal","value":value})
}
fn control(name: &str) -> Value {
    json!({"kind":"reference","name":name})
}
fn command(value: Value) -> Command {
    serde_json::from_value(value).unwrap()
}
fn update(values: Value) -> Command {
    command(json!({"command":"set_asset_parameters","values":values}))
}
fn setup() -> AssetDocument {
    let mut asset = AssetDocument::new().unwrap();
    let hinge = json!({"translation":[2,10,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]});
    let commands = json!([
        {"command":"define_part","name":"body","sockets":{"mount":frame(2.)},"program":{"version":1,"parameters":{"width":{"value":2.,"min":1.,"max":4.}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}]}},
        {"command":"define_part","name":"trim","sockets":{"mount":frame(0.),"tip":frame(1.)},"program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.25,0.25,0.25]}}]}},
        {"command":"define_part","name":"fixed","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.25,0.25,0.25]}}]}},
        {"command":"set_instances","instances":[
            {"name":"panel","part":"body","placement":{"kind":"frame","frame":frame(0.)}},
            {"name":"hinge","part":"trim","placement":{"kind":"frame","frame":hinge}},
            {"name":"offset","part":"trim","placement":{"kind":"frame","frame":{"translation":[0,5,0],"rotation":[[0,-1,0],[1,0,0],[0,0,1]]}}},
            {"name":"anchor","part":"body","placement":{"kind":"frame","frame":frame(30.)}},
            {"name":"attached","part":"trim","placement":{"kind":"snap","target_instance":"anchor","target_socket":"mount","source_socket":"mount"}},
            {"name":"chained","part":"trim","placement":{"kind":"snap","target_instance":"attached","target_socket":"tip","source_socket":"mount"}},
            {"name":"unrelated","part":"fixed","placement":{"kind":"frame","frame":frame(-100.)}}
        ]},
        {"command":"set_parametric","definition":{
            "parameters":{"move":{"value":0.,"min":-100.,"max":100.},"angle":{"value":0.,"min":-10.,"max":10.},"target":{"value":2.,"min":-100.,"max":100.},"source":{"value":0.,"min":-100.,"max":100.},"row_spacing":{"value":10.,"min":-100.,"max":100.},"row_count":{"value":2.,"min":0.,"max":10.},"width":{"value":2.,"min":1.,"max":4.},"cancel":{"value":0.,"min":-100.,"max":100.},"denominator":{"value":1.,"min":0.,"max":2.}},
            "derived":{"cancelled":{"kind":"subtract","left":control("cancel"),"right":control("cancel")},"guard":{"kind":"divide","left":lit(1.),"right":control("denominator")}},
            "bindings":[
                {"kind":"part_parameter","part":"body","parameter":"width","value":control("width")},
                {"kind":"instance_translation","instance":"panel","value":[control("move"),control("cancelled"),lit(0.)],"tolerance":1e-6},
                {"kind":"instance_translation","instance":"offset","value":[control("move"),lit(5.),lit(0.)],"tolerance":1e-6},
                {"kind":"instance_rotation","instance":"hinge","base_frame":hinge,"pivot":[0,10,0],"axis":[0,0,1],"angle":control("angle"),"tolerance":1e-6},
                {"kind":"socket_translation","part":"body","socket":"mount","value":[control("target"),lit(0.),lit(0.)],"tolerance":1e-6},
                {"kind":"socket_translation","part":"trim","socket":"mount","value":[control("source"),lit(0.),lit(0.)],"tolerance":1e-6}
            ]
        }},
        {"command":"set_patterns","patterns":[{"name":"spares","part":"trim","base_frame":frame(-20.),"pattern":{"kind":"linear","count":lit(2.),"spacing":[lit(2.),lit(0.),lit(0.)]},"tolerance":1e-6}]},
        {"command":"set_groups","groups":[{"name":"module","origin":frame(0.),"sockets":{"mount":frame(0.)},"members":[{"kind":"instance","name":"panel"},{"kind":"instance","name":"hinge"}],"tolerance":1e-6}]},
        {"command":"set_group_instances","instances":[
            {"name":"first","group":"module","placement":{"kind":"frame","frame":frame(0.)}},
            {"name":"second","group":"module","placement":{"kind":"snap","target_instance":"first","target_socket":"mount","source_socket":"mount","offset":frame(20.)}}
        ]},
        {"command":"set_group_patterns","patterns":[{"name":"row","group":"module","base_frame":frame(100.),"pattern":{"kind":"linear","count":control("row_count"),"spacing":[control("row_spacing"),lit(0.),lit(0.)]},"tolerance":1e-6}]}
    ]);
    asset
        .apply(
            0,
            "setup",
            serde_json::from_value(commands).unwrap(),
            &mut Reference::default(),
        )
        .unwrap();
    asset
}
fn reopen(asset: &AssetDocument) -> AssetDocument {
    AssetDocument::from_json(&asset.to_json().unwrap()).unwrap()
}
fn full_commands(asset: &AssetDocument, edits: &[Command]) -> Vec<Command> {
    // An identical definition deliberately selects full regeneration.
    let mut commands = vec![Command::SetGroups {
        groups: asset.inspect().groups,
    }];
    commands.extend_from_slice(edits);
    commands
}
fn assert_parity(
    asset: &mut AssetDocument,
    full: &mut AssetDocument,
    edits: Vec<Command>,
    id: &str,
) -> usize {
    asset.resolve_hierarchy().unwrap();
    full.resolve_hierarchy().unwrap();
    let revision = asset.revision();
    let before = asset.to_json().unwrap();
    let mut executor = Reference::default();
    let fast = asset.preview(revision, edits.clone(), &mut executor);
    let complete = full.preview(
        revision,
        full_commands(full, &edits),
        &mut Reference::default(),
    );
    assert!(
        fast.valid && complete.valid,
        "{:?} / {:?}",
        fast.diagnostic,
        complete.diagnostic
    );
    assert_eq!(
        serde_json::to_string(&fast).unwrap(),
        serde_json::to_string(&complete).unwrap()
    );
    assert_eq!(asset.to_json().unwrap(), before);
    asset
        .apply(revision, id, edits.clone(), &mut executor)
        .unwrap();
    full.apply(
        revision,
        id,
        full_commands(full, &edits),
        &mut Reference::default(),
    )
    .unwrap();
    assert_eq!(
        asset.resolve_hierarchy().unwrap(),
        full.resolve_hierarchy().unwrap()
    );
    assert_eq!(
        serde_json::to_string(&asset.inspect()).unwrap(),
        serde_json::to_string(&full.inspect()).unwrap()
    );
    executor.calls
}
fn position(asset: &AssetDocument, name: &str) -> [f32; 3] {
    asset
        .resolve()
        .unwrap()
        .instances
        .iter()
        .find(|i| i.name == name)
        .unwrap()
        .frame
        .translation
}

#[test]
fn translated_and_rotated_shared_prototypes_preserve_sources_and_unrelated_nodes() {
    let mut asset = setup();
    let mut full = reopen(&asset);
    let before = asset.resolve_hierarchy().unwrap();
    let sources: Vec<_> = ["body", "trim", "fixed"]
        .into_iter()
        .map(|name| {
            (
                name,
                asset.part(name).unwrap() as *const _,
                asset.part(name).unwrap().to_json().unwrap(),
            )
        })
        .collect();
    let identities =
        serde_json::to_value(asset.inspect_subassemblies(1).unwrap().part_sources).unwrap();
    assert_eq!(
        assert_parity(
            &mut asset,
            &mut full,
            vec![update(
                json!({"move":3.,"angle":std::f64::consts::FRAC_PI_2})
            )],
            "bindings"
        ),
        0
    );
    assert_eq!(position(&asset, "offset"), [3., 5., 0.]);
    let after = asset.resolve_hierarchy().unwrap();
    let moved: Vec<_> = before
        .nodes
        .iter()
        .filter(|old| after.nodes.iter().find(|node| node.path == old.path) != Some(*old))
        .collect();
    // Two prototype leaves in each of four group copies, plus the root offset.
    assert_eq!(moved.len(), 9);
    for old in before.nodes.iter().filter(|node| {
        node.instance.as_deref() == Some("unrelated")
            || node.instance.as_deref() == Some("anchor")
            || node.instance.as_deref() == Some("attached")
            || node.instance.as_deref() == Some("chained")
            || node
                .instance
                .as_deref()
                .is_some_and(|name| name.starts_with("spares["))
    }) {
        assert_eq!(
            Some(old),
            after.nodes.iter().find(|node| node.path == old.path)
        );
    }
    assert_eq!(
        serde_json::to_value(asset.inspect_subassemblies(2).unwrap().part_sources).unwrap(),
        identities
    );
    for (name, pointer, native) in sources {
        assert_eq!(asset.part(name).unwrap() as *const _, pointer);
        assert_eq!(asset.part(name).unwrap().to_json().unwrap(), native);
    }
}

#[test]
fn source_and_target_socket_bindings_recompute_chained_snaps_without_touching_meshes() {
    let mut asset = setup();
    let mut full = reopen(&asset);
    let before = asset.resolve_hierarchy().unwrap();
    let sources: Vec<_> = ["body", "trim", "fixed"]
        .into_iter()
        .map(|name| {
            (
                name,
                asset.part(name).unwrap() as *const _,
                asset.part(name).unwrap().to_json().unwrap(),
                asset.part(name).unwrap().mesh().clone(),
            )
        })
        .collect();
    for (index, (values, attached, chained)) in [
        (json!({"target":4.}), 34., 35.),
        (json!({"source":1.}), 33., 33.),
        (json!({"target":5.,"source":2.}), 33., 32.),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![update(values)],
                &format!("socket{index}")
            ),
            0
        );
        assert_eq!(position(&asset, "attached"), [attached, 0., 0.]);
        assert_eq!(position(&asset, "chained"), [chained, 0., 0.]);
    }
    let after = asset.resolve_hierarchy().unwrap();
    for old in &before.nodes {
        let new = after
            .nodes
            .iter()
            .find(|node| node.path == old.path)
            .unwrap();
        if !matches!(old.instance.as_deref(), Some("attached" | "chained")) {
            assert_eq!(new.local_frame, old.local_frame);
            assert_eq!(new.world_frame, old.world_frame);
        }
        // Every leaf using an updated source socket must publish the new socket.
        // The independent part and group nodes remain completely unchanged.
        if old.instance.as_deref() == Some("unrelated") || old.instance.is_none() {
            assert_eq!(new, old);
        }
    }
    for (name, pointer, native, mesh) in sources {
        assert_eq!(asset.part(name).unwrap() as *const _, pointer);
        assert_eq!(asset.part(name).unwrap().to_json().unwrap(), native);
        assert_eq!(asset.part(name).unwrap().mesh(), &mesh);
        assert_eq!(after.assembly.parts[name].mesh, mesh);
    }
    assert_eq!(
        after.assembly.parts["body"].sockets["mount"].translation,
        [5., 0., 0.]
    );
    assert_eq!(
        after.assembly.parts["trim"].sockets["mount"].translation,
        [2., 0., 0.]
    );
}

#[test]
fn combined_group_controls_keep_authored_instances_and_absolute_rotation_base() {
    let mut asset = setup();
    let mut full = reopen(&asset);
    let original_rotation = asset
        .resolve()
        .unwrap()
        .instances
        .iter()
        .find(|i| i.name == "offset")
        .unwrap()
        .frame
        .rotation;
    for (index, values) in [
        json!({"move":1.,"angle":std::f64::consts::FRAC_PI_2,"row_count":0.}),
        json!({"move":2.,"angle":std::f64::consts::PI,"row_count":3.,"row_spacing":12.}),
        json!({"move":0.,"angle":0.}),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![update(values)],
                &format!("combined{index}")
            ),
            0
        );
        let inspect = asset.inspect();
        assert_eq!(inspect.authored_instances.len(), 7);
        assert_eq!(inspect.instances.len(), 9);
        for authored in &inspect.authored_instances {
            assert_eq!(
                Some(authored),
                inspect.instances.iter().find(|i| i.name == authored.name)
            );
        }
        let offset = asset
            .resolve()
            .unwrap()
            .instances
            .into_iter()
            .find(|i| i.name == "offset")
            .unwrap();
        assert_eq!(offset.frame.rotation, original_rotation);
    }
    let inspect = asset.inspect();
    let hinge = inspect
        .authored_instances
        .iter()
        .find(|i| i.name == "hinge")
        .unwrap();
    let Placement::Frame { frame } = &hinge.placement else {
        panic!("rotation binding must retain a frame")
    };
    assert_eq!(frame.translation, [2., 10., 0.]);
    assert_eq!(frame.rotation, [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);
    assert_eq!(
        reopen(&asset).resolve_hierarchy().unwrap(),
        asset.resolve_hierarchy().unwrap()
    );
}

#[test]
fn signed_zero_and_sub_f32_authored_changes_keep_conversion_guards() {
    let mut asset = setup();
    let mut full = reopen(&asset);
    for (index, values) in [
        json!({"move":-0.0,"source":-0.0}),
        json!({"move":-0.0,"source":-0.0,"cancel":12.}),
        json!({"move":0.0,"source":0.0}),
        json!({"move":1.0000000000000002}),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![update(values)],
                &format!("bits{index}")
            ),
            0
        );
        let expected: f64 = if index < 2 { -0.0 } else { 0.0 };
        assert_eq!(
            asset.inspect().evaluated_parameters["source"].to_bits(),
            expected.to_bits()
        );
        assert_eq!(
            asset.inspect().evaluated_parameters["cancelled"].to_bits(),
            0f64.to_bits()
        );
    }
    assert_eq!(
        asset.inspect().evaluated_parameters["move"].to_bits(),
        1.0000000000000002f64.to_bits()
    );
    assert_eq!(position(&asset, "offset")[0], 1.);
    let before = asset.to_json().unwrap();
    for value in [f64::MIN_POSITIVE, 50.000002] {
        let edits = vec![update(json!({"move":value}))];
        let fast = asset.preview(asset.revision(), edits.clone(), &mut Reference::default());
        let complete = full.preview(
            full.revision(),
            full_commands(&full, &edits),
            &mut Reference::default(),
        );
        assert!(!fast.valid && !complete.valid);
        assert_eq!(
            serde_json::to_string(&fast.diagnostic).unwrap(),
            serde_json::to_string(&complete.diagnostic).unwrap()
        );
        assert!(fast.diagnostic.unwrap().message.contains("conversion"));
        assert!(
            asset
                .apply(
                    asset.revision(),
                    "precision",
                    edits,
                    &mut Reference::default()
                )
                .is_err()
        );
        assert_eq!(asset.to_json().unwrap(), before);
    }
}

#[test]
fn geometry_prototype_and_surface_consumers_preserve_full_regeneration() {
    for kind in ["geometry", "prototype", "surface"] {
        let mut asset = setup();
        let mut commands = vec![];
        if kind == "prototype" {
            let mut patterns = serde_json::to_value(asset.inspect().patterns).unwrap();
            patterns[0]["translation"] = json!([control("move"), lit(0.), lit(0.)]);
            commands.push(command(
                json!({"command":"set_patterns","patterns":patterns}),
            ));
        }
        if kind == "surface" {
            commands.push(command(json!({"command":"set_surface_sockets","sockets":[{"part":"body","name":"surface","target":{"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6},"sample":[0.4,-0.3,3.],"projection":{"kind":"directional","direction":[0,0,-1]},"max_distance":4.,"normal_policy":"hit_triangle","ambiguity":"reject","forward":[1,0,0],"normal_offset":control("move"),"roll":lit(0.),"tolerance":1e-6}]})));
        }
        if !commands.is_empty() {
            asset
                .apply(1, "consumer", commands, &mut Reference::default())
                .unwrap();
        }
        let mut full = reopen(&asset);
        let values = if kind == "geometry" {
            json!({"width":3.,"move":0.5,"target":4.})
        } else {
            json!({"move":0.5,"target":4.})
        };
        let calls = assert_parity(&mut asset, &mut full, vec![update(values)], kind);
        assert_eq!(calls, if kind == "geometry" { 2 } else { 0 });
        if kind == "geometry" {
            assert_eq!(
                asset.inspect().parts["body"]
                    .program
                    .as_ref()
                    .unwrap()
                    .parameters["width"]
                    .value,
                3.
            );
        }
        if kind == "surface" {
            assert_eq!(
                asset
                    .inspect_surface_sockets(asset.revision())
                    .unwrap()
                    .sockets[0]
                    .frame
                    .translation[2],
                1.5
            );
        }
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![update(json!({"source":1.}))],
                "after-fallback"
            ),
            0
        );
    }
}

#[test]
fn invalid_missing_and_executor_failures_publish_nothing() {
    let mut asset = setup();
    asset.resolve_hierarchy().unwrap();
    let full = reopen(&asset);
    let before = asset.to_json().unwrap();
    let source = asset.part("body").unwrap() as *const _;
    let mut missing_instance = serde_json::to_value(asset.inspect().parametric.unwrap()).unwrap();
    missing_instance["bindings"][1]["instance"] = json!("missing");
    let mut missing_socket = missing_instance.clone();
    missing_socket["bindings"][1]["instance"] = json!("panel");
    missing_socket["bindings"][4]["socket"] = json!("missing");
    let cases = vec![
        vec![update(json!({"move":101.}))],
        vec![update(json!({"missing":1.}))],
        vec![update(json!({}))],
        vec![update(json!({"denominator":0.}))],
        vec![update(json!({"move":1.})), update(json!({"target":4.}))],
        vec![command(
            json!({"command":"set_parametric","definition":missing_instance}),
        )],
        vec![command(
            json!({"command":"set_parametric","definition":missing_socket}),
        )],
    ];
    for edits in cases {
        let fast = asset.preview(1, edits.clone(), &mut Reference::default());
        let complete = full.preview(1, full_commands(&full, &edits), &mut Reference::default());
        assert!(!fast.valid && !complete.valid);
        assert_eq!(
            serde_json::to_string(&fast.diagnostic).unwrap(),
            serde_json::to_string(&complete.diagnostic).unwrap()
        );
        assert!(
            asset
                .apply(1, "invalid", edits, &mut Reference::default())
                .is_err()
        );
        assert_eq!(asset.to_json().unwrap(), before);
        assert_eq!(asset.part("body").unwrap() as *const _, source);
    }
    let mut failing = Reference {
        fail: true,
        ..Default::default()
    };
    assert!(
        asset
            .apply(
                1,
                "executor",
                vec![update(json!({"width":3.,"move":1.,"target":4.}))],
                &mut failing
            )
            .is_err()
    );
    assert_eq!(failing.calls, 1);
    assert_eq!(asset.to_json().unwrap(), before);
    let mut full = reopen(&asset);
    assert_eq!(
        assert_parity(
            &mut asset,
            &mut full,
            vec![update(json!({"move":1.,"target":4.}))],
            "after-rejection"
        ),
        0
    );
}

#[test]
fn warm_proof_history_load_and_later_parameter_and_direct_moves_use_current_sources() {
    let mut asset = setup();
    let before = asset.resolve_hierarchy().unwrap();
    let edits = vec![update(
        json!({"move":1.,"angle":std::f64::consts::FRAC_PI_2,"target":4.,"source":1.}),
    )];
    asset
        .apply(1, "bindings", edits.clone(), &mut Reference::default())
        .unwrap();
    let after = asset.resolve_hierarchy().unwrap();
    let mut loaded = reopen(&asset);
    assert_eq!(loaded.resolve_hierarchy().unwrap(), after);
    let mut executor = Reference::default();
    assert!(
        loaded
            .apply(0, "bindings", edits, &mut executor)
            .unwrap()
            .replayed
    );
    assert_eq!(executor.calls, 0);
    loaded.undo(2).unwrap();
    assert_eq!(loaded.resolve_hierarchy().unwrap(), before);
    loaded.redo(3).unwrap();
    assert_eq!(loaded.resolve_hierarchy().unwrap(), after);
    let mut full = reopen(&loaded);
    assert_eq!(
        assert_parity(
            &mut loaded,
            &mut full,
            vec![update(json!({"width":3.,"target":5.}))],
            "source-change"
        ),
        2
    );
    let mut groups = loaded.inspect().groups;
    groups[0].origin = serde_json::from_value(frame(1.)).unwrap();
    groups[0]
        .sockets
        .insert("mount".into(), serde_json::from_value(frame(4.)).unwrap());
    let mut instances = loaded.inspect().group_instances;
    // A later direct move must resolve this group from the newly bound root
    // instance frame and its newly bound source socket, not cached old values.
    instances[1].placement = serde_json::from_value(json!({"kind":"snap","target_instance":"offset","target_socket":"mount","source_socket":"mount","offset":frame(20.)})).unwrap();
    loaded
        .apply(
            loaded.revision(),
            "group-change",
            vec![
                Command::SetGroups { groups },
                Command::SetGroupInstances { instances },
            ],
            &mut Reference::default(),
        )
        .unwrap();
    let mut full = reopen(&loaded);
    assert_eq!(
        assert_parity(
            &mut loaded,
            &mut full,
            vec![update(json!({"move":2.,"source":2.,"row_spacing":13.}))],
            "after-history"
        ),
        0
    );
    let mut instances = loaded.inspect().group_instances;
    instances[0].placement =
        serde_json::from_value(json!({"kind":"frame","frame":frame(10.)})).unwrap();
    assert_eq!(
        assert_parity(
            &mut loaded,
            &mut full,
            vec![Command::SetGroupInstances { instances }],
            "direct-move"
        ),
        0
    );
    assert_eq!(
        reopen(&loaded).resolve_hierarchy().unwrap(),
        loaded.resolve_hierarchy().unwrap()
    );
}
