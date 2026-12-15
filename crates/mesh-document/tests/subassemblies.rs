//! Explicit reference execution; hierarchy expansion shares local source documents.
use mesh_document::{
    Executor,
    local_parts::{AssetDocument, Command},
    program::Program,
};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "subassemblies-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn frame(x: f64) -> Value {
    json!({"translation":[x,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]})
}
fn command(v: Value) -> Command {
    serde_json::from_value(v).unwrap()
}
fn group() -> Value {
    json!({"name":"hatch","origin":frame(1.),"sockets":{"mount":frame(1.)},"members":[{"kind":"instance","name":"panel"},{"kind":"pattern","name":"bolts"}],"tolerance":0.000001})
}
fn instance(name: &str, x: f64) -> Value {
    json!({"name":name,"group":"hatch","placement":{"kind":"frame","frame":frame(x)}})
}
fn setup() -> AssetDocument {
    let mut asset = AssetDocument::new().unwrap();
    let p:Program=serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":2.,"min":1.,"max":4.}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}]})).unwrap();
    asset.apply(0,"setup",vec![Command::DefinePart{name:"body".into(),program:p,sockets:Default::default()},command(json!({"command":"set_instances","instances":[{"name":"panel","part":"body","placement":{"kind":"frame","frame":frame(1.)}},{"name":"wall","part":"body","placement":{"kind":"frame","frame":frame(30.)}}]})),command(json!({"command":"set_parametric","definition":{"parameters":{"count":{"value":2.,"min":0.,"max":10.}},"derived":{},"bindings":[]}})),command(json!({"command":"set_patterns","patterns":[{"name":"bolts","part":"body","base_frame":frame(2.),"pattern":{"kind":"linear","count":{"kind":"reference","name":"count"},"spacing":[{"kind":"literal","value":1.},{"kind":"literal","value":0.},{"kind":"literal","value":0.}]},"tolerance":0.000001}]})),command(json!({"command":"set_groups","groups":[group()]})),command(json!({"command":"set_group_instances","instances":[instance("a",0.),instance("b",10.),instance("c",20.)]}))],&mut Reference).unwrap();
    asset
}
#[test]
fn three_copies_share_source_and_parameter_edits_propagate() {
    let mut asset = setup();
    let before = asset.inspect_subassemblies(1).unwrap();
    assert_eq!(before.resolved.assembly.parts.len(), 1);
    assert_eq!(before.resolved.assembly.instances.len(), 10);
    assert_eq!(asset.inspect().instances.len(), 4); // prototypes remain inspectable.
    let source = before.part_sources["body"].document_id.clone();
    let preview = asset.preview(
        1,
        vec![command(
            json!({"command":"set_asset_parameters","values":{"count":3.}}),
        )],
        &mut Reference,
    );
    assert!(preview.valid);
    let changes = preview.changes.unwrap();
    assert_eq!(changes.added_paths.len(), 3);
    assert!(changes.removed_paths.is_empty());
    assert!(changes.moved_paths.is_empty());

    asset.apply(1,"resize-count",vec![command(json!({"command":"edit_part","part":"body","commands":[{"command":"set_parameters","values":{"width":3.}}]})),command(json!({"command":"set_asset_parameters","values":{"count":3.}}))],&mut Reference).unwrap();
    let after = asset.inspect_subassemblies(2).unwrap();
    assert_eq!(after.part_sources["body"].document_id, source);
    assert_eq!(after.resolved.assembly.parts.len(), 1);
    assert_eq!(after.resolved.assembly.instances.len(), 13);
    let mesh = &after.resolved.assembly.parts["body"].mesh;
    let xs: Vec<_> = mesh.vertices.values().map(|p| p[0]).collect();
    assert_eq!(
        xs.iter().copied().fold(f32::NEG_INFINITY, f32::max)
            - xs.iter().copied().fold(f32::INFINITY, f32::min),
        3.
    );
}
#[test]
fn moving_one_copy_preserves_other_world_placements_and_preview_is_private() {
    let mut asset = setup();
    let commands = vec![command(
        json!({"command":"set_group_instances","instances":[instance("a",0.),instance("b",12.),instance("c",20.)]}),
    )];
    let old = asset.resolve_hierarchy().unwrap();
    let preview = asset.preview(1, commands.clone(), &mut Reference);
    assert!(preview.valid);
    assert_eq!(asset.revision(), 1);
    assert_eq!(asset.resolve_hierarchy().unwrap().assembly, old.assembly);
    let candidate = preview.changes.unwrap().subassemblies;
    assert_eq!(candidate.entity_scope, "unpublished_asset_candidate");
    let candidate = candidate.resolved;
    asset.apply(1, "move-b", commands, &mut Reference).unwrap();
    let actual = asset.resolve_hierarchy().unwrap();
    assert_eq!(actual, candidate);
    let old_x: Vec<_> = old
        .assembly
        .instances
        .iter()
        .map(|i| i.frame.translation[0])
        .collect();
    let new_x: Vec<_> = actual
        .assembly
        .instances
        .iter()
        .map(|i| i.frame.translation[0])
        .collect();
    assert_eq!(old_x.iter().zip(&new_x).filter(|(a, b)| a != b).count(), 3);
    assert!(asset.inspect_subassemblies(1).is_err());
}
#[test]
fn group_snap_uses_mount_socket_and_rejects_hidden_prototype_targets() {
    let mut asset = setup();
    let snap = json!({"name":"b","group":"hatch","placement":{"kind":"snap","target_instance":"a","target_socket":"mount","source_socket":"mount","offset":frame(2.)}});
    asset
        .apply(
            1,
            "snap",
            vec![command(
                json!({"command":"set_group_instances","instances":[instance("a",5.),snap]}),
            )],
            &mut Reference,
        )
        .unwrap();
    let resolved = asset.resolve_hierarchy().unwrap();
    assert_eq!(resolved.assembly.instances.len(), 7);
    let b = resolved
        .nodes
        .iter()
        .find(|n| {
            n.path == vec![mesh_model::subassemblies::PathSegment::Named { name: "b".into() }]
        })
        .unwrap();
    assert_eq!(b.world_frame.translation, [7., 0., 0.]);

    let bad = command(
        json!({"command":"set_group_instances","instances":[{"name":"bad","group":"hatch","placement":{"kind":"snap","target_instance":"panel","target_socket":"mount","source_socket":"mount"}}]}),
    );
    assert!(asset.apply(2, "hidden", vec![bad], &mut Reference).is_err());
    assert_eq!(asset.revision(), 2);
}
#[test]
fn nested_groups_reject_cycles_and_leaf_budget_atomically() {
    let mut asset = setup();
    let mut nested = group();
    nested["members"] = json!([{"kind":"group_instance","instance":instance("cycle",0.)}]);
    assert!(
        asset
            .apply(
                1,
                "cycle",
                vec![command(json!({"command":"set_groups","groups":[nested]}))],
                &mut Reference
            )
            .is_err()
    );
    let pattern = json!({"name":"copies","group":"hatch","base_frame":frame(0.),"pattern":{"kind":"linear","count":{"kind":"literal","value":1024.},"spacing":[{"kind":"literal","value":1.},{"kind":"literal","value":0.},{"kind":"literal","value":0.}]},"tolerance":0.000001});
    assert!(
        asset
            .apply(
                1,
                "overflow",
                vec![command(
                    json!({"command":"set_group_patterns","patterns":[pattern]})
                )],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(asset.revision(), 1);
}
#[test]
fn group_patterns_and_native_history_recover_shared_hierarchy() {
    let mut asset = setup();
    let pattern = json!({"name":"copies","group":"hatch","base_frame":frame(0.),"pattern":{"kind":"grid","counts":[{"kind":"literal","value":2.},{"kind":"literal","value":1.}],"spacing":[[{"kind":"literal","value":10.},{"kind":"literal","value":0.},{"kind":"literal","value":0.}],[{"kind":"literal","value":0.},{"kind":"literal","value":10.},{"kind":"literal","value":0.}]]},"tolerance":0.000001});
    asset
        .apply(
            1,
            "pattern",
            vec![
                command(json!({"command":"set_group_instances","instances":[]})),
                command(json!({"command":"set_group_patterns","patterns":[pattern]})),
            ],
            &mut Reference,
        )
        .unwrap();
    let output = asset.resolve_hierarchy().unwrap();
    assert_eq!(output.assembly.instances.len(), 7);
    assert!(output.nodes.iter().any(|n|n.path.iter().any(|p|matches!(p,mesh_model::subassemblies::PathSegment::PatternMember {pattern,..} if pattern=="copies"))));
    let text = asset.to_json().unwrap();
    assert!(text.contains("asset_subassemblies_v1"));
    let mut missing: Value = serde_json::from_str(&text).unwrap();
    missing["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap()
        .retain(|v| v != "asset_subassemblies_v1");
    rechecksum(&mut missing);
    let error = AssetDocument::from_json(&missing.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("asset_subassemblies_v1"), "{error}");
    let mut tampered: Value = serde_json::from_str(&text).unwrap();
    let commands = tampered["payload"]["records"][0]["commands"]
        .as_array_mut()
        .unwrap();
    let instances = commands
        .iter_mut()
        .find(|c| c["command"] == "set_group_instances")
        .unwrap();
    instances["instances"][0]["placement"]["frame"]["translation"][0] = json!(5.);
    rechecksum(&mut tampered);
    let error = AssetDocument::from_json(&tampered.to_string())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("command replay mismatch"), "{error}");
    let mut reopened = AssetDocument::from_json(&text).unwrap();
    assert_eq!(
        reopened.resolve_hierarchy().unwrap().assembly,
        output.assembly
    );
    reopened.undo(2).unwrap();
    assert_eq!(reopened.resolve().unwrap().instances.len(), 10);
    reopened.redo(3).unwrap();
    assert_eq!(reopened.resolve().unwrap().instances.len(), 7);
}
#[test]
fn nesting_bound_and_composed_conversion_tolerance_are_enforced() {
    let mut asset = setup();
    let mut groups = vec![group()];
    for i in 0..9 {
        groups.push(json!({"name":format!("nested{i}"),"origin":frame(0.),"sockets":{},"members":[{"kind":"group_instance","instance":{"name":"child","group":if i==0 {"hatch".to_string()} else {format!("nested{}",i-1)},"placement":{"kind":"frame","frame":frame(0.)}}}],"tolerance":0.000001}));
    }
    assert!(asset.apply(1,"depth",vec![command(json!({"command":"set_groups","groups":groups})),command(json!({"command":"set_group_instances","instances":[{"name":"root","group":"nested8","placement":{"kind":"frame","frame":frame(0.)}}]}))],&mut Reference).is_err());
    let mut tight = group();
    tight["tolerance"] = json!(0.);
    assert!(
        asset
            .apply(
                1,
                "precision",
                vec![
                    command(json!({"command":"set_groups","groups":[tight]})),
                    command(
                        json!({"command":"set_group_instances","instances":[instance("a",0.1)]})
                    )
                ],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(asset.revision(), 1);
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
        if s.get("groups").is_some() {
            canonicalize::<Vec<mesh_document::local_parts::Group>>(&mut s["groups"]);
        }
        if s.get("group_instances").is_some() {
            canonicalize::<Vec<mesh_document::local_parts::GroupInstance>>(
                &mut s["group_instances"],
            );
        }
        if s.get("group_patterns").is_some() {
            canonicalize::<Vec<mesh_document::local_parts::GroupPattern>>(&mut s["group_patterns"]);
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
