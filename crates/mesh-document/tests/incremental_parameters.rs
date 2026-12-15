//! Parameter-only candidates must match complete regeneration without touching sources.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
};
use mesh_model::{OperationPlan, PolyMesh, subassemblies::PathSegment};
use serde_json::{Value, json};

#[derive(Default)]
struct Reference {
    calls: usize,
    fail: bool,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "incremental-parameters-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        self.calls += 1;
        if self.fail {
            return Err("injected parameter execution failure".into());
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
fn group_instance(name: &str, group: &str, x: f64) -> Value {
    json!({"name":name,"group":group,"placement":{"kind":"frame","frame":frame(x)}})
}
fn setup() -> AssetDocument {
    let mut asset = AssetDocument::new().unwrap();
    let commands = json!([
        {"command":"define_part","name":"body","sockets":{"mount":frame(0.)},"program":{"version":1,"parameters":{"width":{"value":2.,"min":1.,"max":4.}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}]}},
        {"command":"define_part","name":"bolt","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.25,0.25,0.25]}}]}},
        {"command":"set_instances","instances":[{"name":"panel","part":"body","placement":{"kind":"frame","frame":frame(0.)}}]},
        {"command":"set_parametric","definition":{
            "parameters":{"row_count":{"value":6.,"min":0.,"max":1024.},"row_spacing":{"value":4.,"min":-100.,"max":100.},"width":{"value":2.,"min":1.,"max":4.},"cancel":{"value":0.,"min":-100.,"max":100.},"zero":{"value":0.,"min":-1.,"max":1.},"denominator":{"value":1.,"min":0.,"max":2.}},
            "derived":{"step":{"kind":"divide","left":control("twice"),"right":lit(2.)},"twice":{"kind":"multiply","left":control("row_spacing"),"right":lit(2.)},"cancelled":{"kind":"subtract","left":control("cancel"),"right":control("cancel")},"guard":{"kind":"divide","left":lit(1.),"right":control("denominator")}},
            "bindings":[{"kind":"part_parameter","part":"body","parameter":"width","value":control("width")}]
        }},
        {"command":"set_patterns","patterns":[{"name":"bolts","part":"bolt","base_frame":frame(1.),"pattern":{"kind":"linear","count":lit(2.),"spacing":[lit(1.),lit(0.),lit(0.)]},"tolerance":1e-6}]},
        {"command":"set_groups","groups":[{"name":"module","origin":frame(0.),"sockets":{"mount":frame(0.)},"members":[{"kind":"instance","name":"panel"},{"kind":"pattern","name":"bolts"}],"tolerance":1e-6}]},
        {"command":"set_group_instances","instances":[group_instance("service","module",-20.)]},
        {"command":"set_group_patterns","patterns":[
            {"name":"row","group":"module","base_frame":frame(0.),"translation":[control("cancelled"),control("zero"),lit(0.)],"pattern":{"kind":"grid","counts":[control("row_count"),lit(10.)],"spacing":[[control("step"),lit(0.),lit(0.)],[lit(0.),lit(10.),lit(0.)]]},"tolerance":1e-6},
            {"name":"unrelated","group":"module","base_frame":frame(1000.),"pattern":{"kind":"linear","count":lit(0.),"spacing":[lit(10.),lit(0.),lit(0.)]},"tolerance":1e-6}
        ]}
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
fn full_commands(asset: &AssetDocument, edits: &[Command]) -> Vec<Command> {
    // An identical group definition deliberately bypasses parameter-only reuse.
    let mut commands = vec![Command::SetGroups {
        groups: asset.inspect().groups,
    }];
    commands.extend_from_slice(edits);
    commands
}
fn reopen(asset: &AssetDocument) -> AssetDocument {
    AssetDocument::from_json(&asset.to_json().unwrap()).unwrap()
}
fn assert_parity(
    asset: &mut AssetDocument,
    full: &mut AssetDocument,
    edits: Vec<Command>,
    id: &str,
) -> usize {
    // Warm both sides so the candidate exercises a published current-state proof.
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

#[test]
fn sixty_one_modules_spacing_then_count_preserve_sources_and_unrelated_nodes() {
    let mut asset = setup();
    let mut full = reopen(&asset);
    let before = asset.resolve_hierarchy().unwrap();
    assert_eq!(before.assembly.instances.len(), 61 * 3);
    let identities =
        serde_json::to_value(asset.inspect_subassemblies(1).unwrap().part_sources).unwrap();
    let sources: Vec<_> = ["body", "bolt"]
        .into_iter()
        .map(|name| {
            (
                name,
                asset.part(name).unwrap() as *const _,
                asset.part(name).unwrap().to_json().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        assert_parity(
            &mut asset,
            &mut full,
            vec![update(json!({"row_spacing":4.5}))],
            "spacing"
        ),
        0
    );
    assert_eq!(asset.inspect().evaluated_parameters["step"], 4.5);
    let after_spacing = asset.resolve_hierarchy().unwrap();
    for old in &before.nodes {
        if !matches!(&old.path[0], PathSegment::PatternMember { pattern, .. } if pattern == "row") {
            assert_eq!(
                Some(old),
                after_spacing
                    .nodes
                    .iter()
                    .find(|node| node.path == old.path)
            );
        }
    }
    assert!(after_spacing.nodes.iter().any(|node| matches!(&node.path[0], PathSegment::PatternMember { pattern, index } if pattern == "row" && index == &[5, 9]) && node.world_frame.translation[0] == 22.5));
    assert_eq!(
        assert_parity(
            &mut asset,
            &mut full,
            vec![update(json!({"row_count":7.}))],
            "count"
        ),
        0
    );
    let after_count = asset.resolve_hierarchy().unwrap();
    assert_eq!(after_count.nodes.len(), after_spacing.nodes.len() + 40);
    assert_eq!(
        after_count.assembly.instances.len(),
        after_spacing.assembly.instances.len() + 30
    );
    for old in &after_spacing.nodes {
        assert_eq!(
            Some(old),
            after_count.nodes.iter().find(|node| node.path == old.path)
        );
    }
    assert_eq!(
        serde_json::to_value(asset.inspect_subassemblies(3).unwrap().part_sources).unwrap(),
        identities
    );
    for (name, pointer, native) in sources {
        assert_eq!(asset.part(name).unwrap() as *const _, pointer);
        assert_eq!(asset.part(name).unwrap().to_json().unwrap(), native);
    }
}

#[test]
fn nested_pattern_source_and_zero_count_reexpand_with_exact_structural_parity() {
    let mut asset = setup();
    let mut groups = asset.inspect().groups;
    groups.push(serde_json::from_value(json!({"name":"nested","origin":frame(1.),"sockets":{},"members":[{"kind":"group_instance","instance":group_instance("inner","module",2.)}],"tolerance":1e-6})).unwrap());
    let mut patterns = asset.inspect().group_patterns;
    patterns[1].pattern = serde_json::from_value(
        json!({"kind":"linear","count":lit(2.),"spacing":[lit(10.),lit(0.),lit(0.)]}),
    )
    .unwrap();
    patterns[0].group = "nested".into();
    asset
        .apply(
            1,
            "nest",
            vec![
                Command::SetGroups { groups },
                Command::SetGroupPatterns { patterns },
            ],
            &mut Reference::default(),
        )
        .unwrap();
    let mut full = reopen(&asset);
    for (index, values) in [
        json!({"row_spacing":11.}),
        json!({"row_count":0.}),
        json!({"row_count":3.}),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![update(values)],
                &format!("nested{index}")
            ),
            0
        );
    }
    assert!(
        asset
            .resolve_hierarchy()
            .unwrap()
            .nodes
            .iter()
            .any(|node| node.path.len() == 3)
    );
}

#[test]
fn changed_geometry_instance_socket_and_prototype_consumers_take_safe_route() {
    for kind in ["geometry", "instance", "socket", "prototype"] {
        let mut asset = setup();
        if kind != "geometry" {
            let mut definition = serde_json::to_value(asset.inspect().parametric.unwrap()).unwrap();
            match kind {
                "instance" => definition["bindings"].as_array_mut().unwrap().push(json!({"kind":"instance_translation","instance":"panel","value":[control("row_spacing"),lit(0.),lit(0.)],"tolerance":1e-6})),
                "socket" => definition["bindings"].as_array_mut().unwrap().push(json!({"kind":"socket_translation","part":"body","socket":"mount","value":[control("row_spacing"),lit(0.),lit(0.)],"tolerance":1e-6})),
                _ => {}
            }
            let mut commands = vec![command(
                json!({"command":"set_parametric","definition":definition}),
            )];
            if kind == "prototype" {
                let mut patterns = serde_json::to_value(asset.inspect().patterns).unwrap();
                patterns[0]["translation"] = json!([control("row_spacing"), lit(0.), lit(0.)]);
                commands.push(command(
                    json!({"command":"set_patterns","patterns":patterns}),
                ));
            }
            asset
                .apply(1, "consumer", commands, &mut Reference::default())
                .unwrap();
        }
        let mut full = reopen(&asset);
        let values = if kind == "geometry" {
            json!({"width":3.,"row_spacing":11.})
        } else {
            json!({"row_spacing":11.})
        };
        let calls = assert_parity(&mut asset, &mut full, vec![update(values)], kind);
        if kind == "geometry" {
            assert_eq!(
                calls, 2,
                "preview and apply must each execute changed geometry"
            );
        }
        let mut instances = asset.inspect().group_instances;
        instances[0] = serde_json::from_value(group_instance("service", "module", -25.)).unwrap();
        assert_eq!(
            assert_parity(
                &mut asset,
                &mut full,
                vec![Command::SetGroupInstances { instances }],
                "after-fallback"
            ),
            0
        );
    }
}

#[test]
fn cancellation_signed_zero_and_identical_updates_keep_authored_arithmetic() {
    let mut asset = setup();
    let mut full = reopen(&asset);
    let before = asset.resolve_hierarchy().unwrap();
    let source = asset.part("body").unwrap() as *const _;
    for (index, values) in [
        json!({"cancel":10.}),
        json!({"zero":-0.0}),
        json!({"zero":-0.0}),
        json!({"zero":0.0}),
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
        assert_eq!(asset.resolve_hierarchy().unwrap(), before);
        assert_eq!(asset.part("body").unwrap() as *const _, source);
        assert_eq!(
            asset.inspect().evaluated_parameters["cancelled"].to_bits(),
            0f64.to_bits()
        );
        let zero: f64 = if index == 1 || index == 2 { -0.0 } else { 0.0 };
        assert_eq!(
            asset.inspect().evaluated_parameters["zero"].to_bits(),
            zero.to_bits()
        );
    }
}

#[test]
fn invalid_parameters_and_executor_failure_match_errors_and_publish_nothing() {
    let mut asset = setup();
    let mut full = reopen(&asset);
    asset.resolve_hierarchy().unwrap();
    let before = asset.to_json().unwrap();
    let source = asset.part("body").unwrap() as *const _;
    let invalid = [
        vec![
            update(json!({"row_spacing":12.})),
            update(json!({"row_count":62.})),
        ],
        vec![update(json!({"row_spacing":101.}))],
        vec![update(json!({"row_spacing":50.000002}))],
        vec![update(json!({"row_count":6.5}))],
        vec![update(json!({"denominator":0.}))],
        vec![update(json!({"row_count":1024.}))],
        vec![update(json!({"missing":1.}))],
        vec![update(json!({}))],
    ];
    for edits in invalid {
        let fast = asset.preview(1, edits.clone(), &mut Reference::default());
        let complete = full.preview(1, full_commands(&full, &edits), &mut Reference::default());
        assert!(!fast.valid && !complete.valid);
        assert_eq!(
            serde_json::to_value(fast.diagnostic).unwrap(),
            serde_json::to_value(complete.diagnostic).unwrap()
        );
        let error = asset
            .apply(1, "invalid", edits.clone(), &mut Reference::default())
            .unwrap_err();
        let complete_error = full
            .apply(
                1,
                "invalid",
                full_commands(&full, &edits),
                &mut Reference::default(),
            )
            .unwrap_err();
        assert_eq!(error.to_string(), complete_error.to_string());
        assert_eq!(asset.to_json().unwrap(), before);
        assert_eq!(asset.part("body").unwrap() as *const _, source);
    }
    let mut executor = Reference {
        fail: true,
        ..Default::default()
    };
    assert!(
        asset
            .apply(
                1,
                "executor",
                vec![update(json!({"width":3.,"row_spacing":11.}))],
                &mut executor
            )
            .is_err()
    );
    assert_eq!(executor.calls, 1);
    assert_eq!(asset.to_json().unwrap(), before);
    let mut other = reopen(&asset);
    assert_eq!(
        assert_parity(
            &mut asset,
            &mut other,
            vec![update(json!({"row_spacing":12.}))],
            "after-rejection"
        ),
        0
    );
}

#[test]
fn placement_collision_precedes_root_budget_after_parameter_preparation_changes() {
    let mut asset = setup();
    let mut groups = asset.inspect().groups;
    groups[0].members.remove(0); // A retained whole pattern can expand to no leaves.
    let mut patterns = serde_json::to_value(asset.inspect().patterns).unwrap();
    patterns[0]["pattern"]["count"] = lit(0.);
    let mut group_patterns = asset.inspect().group_patterns;
    group_patterns[0].pattern = serde_json::from_value(
        json!({"kind":"linear","count":lit(1022.),"spacing":[lit(0.),lit(0.),lit(0.)]}),
    )
    .unwrap();
    asset
        .apply(
            1,
            "root-limit",
            vec![
                Command::SetGroups { groups },
                command(json!({"command":"set_patterns","patterns":patterns})),
                Command::SetGroupPatterns {
                    patterns: group_patterns,
                },
            ],
            &mut Reference::default(),
        )
        .unwrap();
    asset.resolve_hierarchy().unwrap();
    let full = reopen(&asset);
    let before = asset.to_json().unwrap();
    let mut instances = asset.inspect().group_instances;
    // The later empty pattern still reserves this name. Earlier pattern roots
    // would exceed the limit, but all name collisions must be diagnosed first.
    instances.push(serde_json::from_value(group_instance("unrelated", "module", 0.)).unwrap());
    let edits = vec![Command::SetGroupInstances { instances }];
    let fast = asset.preview(2, edits.clone(), &mut Reference::default());
    let complete = full.preview(2, full_commands(&full, &edits), &mut Reference::default());
    assert!(!fast.valid && !complete.valid);
    assert!(
        fast.diagnostic
            .as_ref()
            .unwrap()
            .message
            .contains("colliding group pattern name")
    );
    // Legacy warm placement prechecks all collisions; complete regeneration
    // reaches the earlier pattern's root budget first. Preserve both contracts.
    assert!(
        complete
            .diagnostic
            .as_ref()
            .unwrap()
            .message
            .contains("group root instance budget 1024 exceeded")
    );
    assert!(
        asset
            .apply(2, "collision", edits, &mut Reference::default())
            .is_err()
    );
    assert_eq!(asset.to_json().unwrap(), before);
}

#[test]
fn parameter_history_replay_load_and_subsequent_moves_reestablish_current_proof() {
    let mut asset = setup();
    let before = asset.resolve_hierarchy().unwrap();
    let edits = vec![update(json!({"row_spacing":4.5,"row_count":7.}))];
    asset
        .apply(1, "parameters", edits.clone(), &mut Reference::default())
        .unwrap();
    let after = asset.resolve_hierarchy().unwrap();
    let mut loaded = reopen(&asset);
    assert_eq!(loaded.resolve_hierarchy().unwrap(), after);
    let mut executor = Reference::default();
    assert!(
        loaded
            .apply(0, "parameters", edits, &mut executor)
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
            vec![update(json!({"row_spacing":13.}))],
            "after-history"
        ),
        0
    );
    let mut instances = loaded.inspect().group_instances;
    instances[0] = serde_json::from_value(group_instance("service", "module", -30.)).unwrap();
    assert_eq!(
        assert_parity(
            &mut loaded,
            &mut full,
            vec![Command::SetGroupInstances { instances }],
            "move"
        ),
        0
    );
    assert_eq!(
        reopen(&loaded).resolve_hierarchy().unwrap(),
        loaded.resolve_hierarchy().unwrap()
    );
}
