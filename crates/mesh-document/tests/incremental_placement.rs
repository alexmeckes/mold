//! Placement dependency regeneration must match the fully regenerated candidate.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command, GroupInstance},
};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};

#[derive(Default)]
struct Reference(usize);
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "incremental-placement-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        self.0 += 1;
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn frame(x: f64) -> Value {
    json!({"translation":[x,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
fn command(value: Value) -> Command {
    serde_json::from_value(value).unwrap()
}
fn instance(name: &str, x: f64) -> Value {
    json!({"name":name,"group":"module","placement":{"kind":"frame","frame":frame(x)}})
}
fn snap(name: &str, target: &str) -> Value {
    json!({"name":name,"group":"module","placement":{"kind":"snap","target_instance":target,"target_socket":"mount","source_socket":"mount","offset":frame(2.)}})
}
fn setup() -> AssetDocument {
    let mut asset = AssetDocument::new().unwrap();
    let instances: Vec<_> = (0..61)
        .map(|i| instance(&format!("copy{i}"), i as f64 * 10.))
        .collect();
    let commands = json!([
        {"command":"define_part","name":"body","sockets":{"mount":frame(0.)},"program":{"version":1,"parameters":{"width":{"value":2.,"min":1.,"max":4.}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}]}},
        {"command":"define_part","name":"bolt","program":{"version":1,"parameters":{},"steps":[{"name":"body","action":{"kind":"box","size":[0.25,0.25,0.25]}}]}},
        {"command":"set_instances","instances":[{"name":"panel","part":"body","placement":{"kind":"frame","frame":frame(0.)}},{"name":"unrelated","part":"body","placement":{"kind":"frame","frame":frame(-10.)}}]},
        {"command":"set_parametric","definition":{"parameters":{"count":{"value":3.,"min":0.,"max":10.}},"derived":{},"bindings":[]}},
        {"command":"set_patterns","patterns":[{"name":"bolts","part":"bolt","base_frame":frame(1.),"pattern":{"kind":"linear","count":{"kind":"reference","name":"count"},"spacing":[{"kind":"literal","value":1.},{"kind":"literal","value":0.},{"kind":"literal","value":0.}]},"tolerance":0.000001}]},
        {"command":"set_groups","groups":[{"name":"module","origin":frame(0.),"sockets":{"mount":frame(0.)},"members":[{"kind":"instance","name":"panel"},{"kind":"pattern","name":"bolts"}],"tolerance":0.000001}]},
        {"command":"set_group_instances","instances":instances}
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
fn placements(instances: Vec<GroupInstance>) -> Command {
    Command::SetGroupInstances { instances }
}
fn full_commands(asset: &AssetDocument, placement: Command) -> Vec<Command> {
    // An identical definition command deliberately selects complete regeneration.
    vec![
        Command::SetGroups {
            groups: asset.inspect().groups,
        },
        placement,
    ]
}

#[test]
fn moving_one_of_sixty_one_modules_matches_full_regeneration_and_shares_sources() {
    let mut incremental = setup();
    let mut full = AssetDocument::from_json(&incremental.to_json().unwrap()).unwrap();
    let before = incremental.resolve_hierarchy().unwrap();
    let source = incremental.part("body").unwrap() as *const _;
    let bolt_source = incremental.part("bolt").unwrap() as *const _;
    let source_json = incremental.part("body").unwrap().to_json().unwrap();
    let mut instances = incremental.inspect().group_instances;
    instances[30] = serde_json::from_value(instance("copy30", 302.)).unwrap();
    let edit = placements(instances);
    let mut executor = Reference::default();
    let preview = incremental.preview(1, vec![edit.clone()], &mut executor);
    let complete = full.preview(1, full_commands(&full, edit.clone()), &mut executor);
    assert!(preview.valid && complete.valid);
    assert_eq!(
        serde_json::to_value(&preview).unwrap(),
        serde_json::to_value(&complete).unwrap()
    );
    assert_eq!(preview.changes.as_ref().unwrap().moved_paths.len(), 4);
    assert_eq!(incremental.resolve_hierarchy().unwrap(), before);
    incremental
        .apply(1, "move", vec![edit.clone()], &mut executor)
        .unwrap();
    full.apply(1, "move", full_commands(&full, edit), &mut executor)
        .unwrap();
    assert_eq!(
        incremental.resolve_hierarchy().unwrap(),
        full.resolve_hierarchy().unwrap()
    );
    assert_eq!(source, incremental.part("body").unwrap() as *const _);
    assert_eq!(bolt_source, incremental.part("bolt").unwrap() as *const _);
    assert_eq!(
        source_json,
        incremental.part("body").unwrap().to_json().unwrap()
    );
    assert_eq!(incremental.part("body").unwrap().revision(), 1);
    assert_eq!(executor.0, 0);
    let after = incremental.resolve_hierarchy().unwrap();
    for (old, new) in before.nodes.iter().zip(&after.nodes) {
        if !matches!(&old.path[0], mesh_model::subassemblies::PathSegment::Named { name } if name == "copy30")
        {
            assert_eq!(old, new);
        }
    }
}

#[test]
fn transitive_snap_dependencies_and_structural_fallback_match_full_path() {
    let mut asset = setup();
    let mut instances = asset.inspect().group_instances;
    instances[1] = serde_json::from_value(snap("copy1", "copy0")).unwrap();
    instances[2] = serde_json::from_value(snap("copy2", "copy1")).unwrap();
    asset
        .apply(
            1,
            "snaps",
            vec![placements(instances.clone())],
            &mut Reference::default(),
        )
        .unwrap();
    let mut full = AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
    instances[0] = serde_json::from_value(instance("copy0", 5.)).unwrap();
    let edit = placements(instances.clone());
    let preview = asset.preview(2, vec![edit.clone()], &mut Reference::default());
    assert!(preview.valid);
    assert_eq!(preview.changes.unwrap().moved_paths.len(), 12);
    asset
        .apply(
            2,
            "move-chain",
            vec![edit.clone()],
            &mut Reference::default(),
        )
        .unwrap();
    full.apply(
        2,
        "move-chain",
        full_commands(&full, edit),
        &mut Reference::default(),
    )
    .unwrap();
    assert_eq!(
        asset.resolve_hierarchy().unwrap(),
        full.resolve_hierarchy().unwrap()
    );
    // Changed root topology must select the safe complete expansion fallback.
    instances.truncate(3);
    instances.swap(1, 2);
    instances[1] = serde_json::from_value(instance("replacement", 99.)).unwrap();
    let edit = placements(instances);
    asset
        .apply(
            3,
            "structure",
            vec![edit.clone()],
            &mut Reference::default(),
        )
        .unwrap();
    full.apply(
        3,
        "structure",
        full_commands(&full, edit),
        &mut Reference::default(),
    )
    .unwrap();
    assert_eq!(
        asset.resolve_hierarchy().unwrap(),
        full.resolve_hierarchy().unwrap()
    );
}

#[test]
fn invalid_edits_are_atomic_and_match_complete_path_diagnostics() {
    let mut asset = setup();
    let full = AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
    let original = asset.to_json().unwrap();
    for value in [
        json!([instance("same", 0.), instance("same", 1.)]),
        json!([{"name":"bad","group":"missing","placement":{"kind":"frame","frame":frame(0.)}}]),
        json!([snap("first", "later"), instance("later", 1.)]),
        json!([{"name":"bad","group":"module","placement":{"kind":"frame","frame":{"translation":[0,0,0],"rotation":[[2,0,0],[0,1,0],[0,0,1]]}}}]),
        json!([instance("first", 0.), {"name":"bad","group":"module","placement":{"kind":"snap","target_instance":"first","target_socket":"missing","source_socket":"mount"}}]),
        json!([instance("precision", 300.000002)]),
        json!([instance("overflow", 1e308)]),
    ] {
        let edit = placements(serde_json::from_value(value).unwrap());
        let fast = asset.preview(1, vec![edit.clone()], &mut Reference::default());
        let complete = full.preview(
            1,
            full_commands(&full, edit.clone()),
            &mut Reference::default(),
        );
        assert!(!fast.valid && !complete.valid);
        assert_eq!(
            serde_json::to_value(fast.diagnostic).unwrap(),
            serde_json::to_value(complete.diagnostic).unwrap()
        );
        assert!(
            asset
                .apply(1, "invalid", vec![edit], &mut Reference::default())
                .is_err()
        );
        assert_eq!(asset.to_json().unwrap(), original);
    }
}

#[test]
fn native_replay_and_history_reestablish_current_only_preparation() {
    let mut asset = setup();
    let before = asset.resolve_hierarchy().unwrap();
    let mut instances = asset.inspect().group_instances;
    instances[30] = serde_json::from_value(instance("copy30", 303.)).unwrap();
    let commands = vec![placements(instances)];
    asset
        .apply(1, "move", commands.clone(), &mut Reference::default())
        .unwrap();
    let after = asset.resolve_hierarchy().unwrap();
    let mut reopened = AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
    assert_eq!(reopened.resolve_hierarchy().unwrap(), after);
    assert!(
        reopened
            .apply(0, "move", commands.clone(), &mut Reference::default())
            .unwrap()
            .replayed
    );
    assert_eq!(reopened.revision(), 2);
    reopened.undo(2).unwrap();
    assert_eq!(reopened.resolve_hierarchy().unwrap(), before);
    assert!(
        reopened
            .preview(3, commands, &mut Reference::default())
            .valid
    );
    reopened.redo(3).unwrap();
    assert_eq!(reopened.resolve_hierarchy().unwrap(), after);
}

#[test]
fn source_socket_and_group_edits_replace_the_warm_proof_before_next_placement() {
    let mut asset = setup();
    let original_mesh = asset.resolve_hierarchy().unwrap().assembly.parts["body"]
        .mesh
        .clone();
    let mut groups = asset.inspect().groups;
    groups[0].origin = serde_json::from_value(frame(1.)).unwrap();
    groups[0]
        .sockets
        .insert("mount".into(), serde_json::from_value(frame(4.)).unwrap());
    let mutations = vec![
        vec![command(
            json!({"command":"edit_part","part":"body","commands":[{"command":"set_parameters","values":{"width":3.}}]}),
        )],
        vec![command(
            json!({"command":"set_parametric","definition":{"parameters":{"count":{"value":3.,"min":0.,"max":10.}},"derived":{},"bindings":[{"kind":"socket_translation","part":"body","socket":"mount","value":[{"kind":"literal","value":2.},{"kind":"literal","value":0.},{"kind":"literal","value":0.}],"tolerance":0.000001}]}}),
        )],
        vec![
            Command::SetGroups { groups },
            command(
                json!({"command":"set_group_patterns","patterns":[{"name":"suffix","group":"module","base_frame":frame(1000.),"pattern":{"kind":"linear","count":{"kind":"literal","value":1.},"spacing":[{"kind":"literal","value":1.},{"kind":"literal","value":0.},{"kind":"literal","value":0.}]},"tolerance":0.000001}]}),
            ),
        ],
    ];
    for (index, commands) in mutations.into_iter().enumerate() {
        asset.resolve_hierarchy().unwrap();
        asset
            .apply(
                asset.revision(),
                format!("mutate{index}"),
                commands,
                &mut Reference::default(),
            )
            .unwrap();
        let mut full = AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
        let mut instances = asset.inspect().group_instances;
        instances[30] = serde_json::from_value(instance("copy30", 305. + index as f64)).unwrap();
        let edit = placements(instances);
        let revision = asset.revision();
        let fast = asset.preview(revision, vec![edit.clone()], &mut Reference::default());
        let complete = full.preview(
            revision,
            full_commands(&full, edit.clone()),
            &mut Reference::default(),
        );
        assert!(fast.valid && complete.valid);
        assert_eq!(
            serde_json::to_value(fast).unwrap(),
            serde_json::to_value(complete).unwrap()
        );
        asset
            .apply(
                revision,
                format!("move{index}"),
                vec![edit.clone()],
                &mut Reference::default(),
            )
            .unwrap();
        full.apply(
            revision,
            format!("move{index}"),
            full_commands(&full, edit),
            &mut Reference::default(),
        )
        .unwrap();
        assert_eq!(
            asset.resolve_hierarchy().unwrap(),
            full.resolve_hierarchy().unwrap()
        );
    }
    let output = asset.resolve_hierarchy().unwrap();
    assert_ne!(output.assembly.parts["body"].mesh, original_mesh);
    assert_eq!(
        output.assembly.parts["body"].sockets["mount"].translation,
        [2., 0., 0.]
    );
    let full = AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
    let mut instances = asset.inspect().group_instances;
    instances[30].name = "suffix".into();
    let edit = placements(instances);
    let fast = asset.preview(
        asset.revision(),
        vec![edit.clone()],
        &mut Reference::default(),
    );
    let complete = full.preview(
        full.revision(),
        full_commands(&full, edit),
        &mut Reference::default(),
    );
    assert!(!fast.valid && !complete.valid);
    assert_eq!(
        serde_json::to_value(fast.diagnostic).unwrap(),
        serde_json::to_value(complete.diagnostic).unwrap()
    );
}
