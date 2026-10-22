use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn component(max: usize) -> Value {
    json!({"seed":{"source":{"kind":"output","step":"box","role":"faces"},"entity_kind":"face","min_count":1,"max_count":6},"min_count":6,"max_count":max})
}
fn commands(v: Value) -> Vec<Command> {
    serde_json::from_value(v).unwrap()
}
fn setup() -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands("box",commands(json!([{ "command":"operation","operation":{"kind":"primitive","parameters":{"kind":"box","size":[8,6,2]}},"output_prefix":"box"}])),&mut Reference).unwrap();
    d
}
fn grow() -> Vec<Command> {
    commands(json!([
        {"command":"select_normal","name":"top","normal":[0,0,1],"min_dot":0.999},
        {"command":"apply_to_selection","name":"top","operation":{"kind":"closed_path_feature","params":{"anchor":[0,0,1],"tangent":[1,0,0],"path":[[-2,-1],[2,-1],[2,1],[-2,1]],"corner":"miter","width":0.2,"feature":{"kind":"groove","depth":0.2},"name":"channel"}},"output_prefix":"channel"}
    ]))
}
#[test]
fn component_tracks_new_faces_in_preview_history_native_and_assembly() {
    let mut d = setup();
    d.apply_commands(
        "component",
        commands(json!([{"command":"define_component","name":"body","selection":component(100)}])),
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.resolve_faces("body").unwrap().len(), 6);
    let before = d.content().clone();
    let prepared = d
        .prepare_commands("groove", grow(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert!(prepared.preview().mesh.faces.len() > 6);
    assert!(prepared.preview().components.contains_key("body"));
    d.commit(prepared).unwrap();
    assert_eq!(
        d.resolve_faces("$body").unwrap().len(),
        d.mesh().faces.len()
    );
    let grown = d.content().clone();
    let restored = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(
        restored.resolve_faces("body").unwrap(),
        d.resolve_faces("body").unwrap()
    );
    assert!(
        d.apply_commands("groove", grow(), &mut Reference)
            .unwrap()
            .replayed
    );
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(d.resolve_faces("body").unwrap().len(), 6);
    d.redo().unwrap();
    assert_eq!(d.content(), &grown);
    let spec: mesh_document::assembly::Spec=serde_json::from_value(json!({"parts":[{"name":"body","selection":"body","pivot":[0,0,0],"sockets":{}}],"instances":[{"name":"body","part":"body","placement":{"kind":"frame","frame":{"translation":[0,0,0],"rotation":[[1,0,0],[0,1,0],[0,0,1]]}}}]})).unwrap();
    let a = spec.resolve(&d).unwrap();
    assert_eq!(a.parts["body"].mesh.faces.len(), d.mesh().faces.len());
}
#[test]
fn counts_and_name_collisions_are_atomic_and_remove_is_explicit() {
    let mut d = setup();
    d.apply_commands(
        "component",
        commands(json!([{"command":"define_component","name":"body","selection":component(6)}])),
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let history = d.history();
    assert!(d.apply_commands("growth", grow(), &mut Reference).is_err());
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.history(), history);
    assert!(
        d.apply_commands(
            "collision",
            commands(json!([{"command":"select_output","name":"body","role":"box.faces"}])),
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    d.apply_commands(
        "remove",
        commands(json!([{"command":"remove_component","name":"body"}])),
        &mut Reference,
    )
    .unwrap();
    d.apply_commands("growth-after-remove", grow(), &mut Reference)
        .unwrap();
    assert!(d.resolve_faces("body").is_err());
}
#[test]
fn disconnected_or_recursive_or_id_seed_components_fail() {
    let mut d = setup();
    d.apply(
        "second",
        vec![Operation::AppendProfile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [20., 0.],
                    size: [1., 1.],
                },
                holes: vec![],
            },
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let mut spec = component(100);
    spec["seed"]["source"] =
        json!({"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}});
    for source in [
        spec["seed"]["source"].clone(),
        json!({"kind":"component","name":"body"}),
        json!({"kind":"query","query":{"kind":"connected_faces","seeds":[1],"material_barrier":false}}),
    ] {
        spec["seed"]["source"] = source;
        assert!(
            d.apply_commands(
                "invalid",
                commands(json!([{"command":"define_component","name":"body","selection":spec}])),
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
    }
}
#[test]
fn parameter_program_component_consumption_regenerates_and_is_readable() {
    let p:Program=serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":8,"min":6,"max":10}},"steps":[
        {"name":"box","action":{"kind":"box","size":[{"parameter":"width"},6,2]}},
        {"name":"body","action":{"kind":"define_component","selection":component(100)}},
        {"name":"finish","action":{"kind":"edit","target":{"source":{"kind":"component","name":"body"},"entity_kind":"face","min_count":6,"max_count":100},"operation":{"kind":"set_material","material":3}}}
    ]})).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "program",
        vec![Command::DefineProgram { program: p.clone() }],
        &mut Reference,
    )
    .unwrap();
    assert!(d.mesh().faces.values().all(|f| f.material == 3));
    let original = d.resolve_faces("body").unwrap();
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("width".into(), 9.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(d.resolve_faces("body").unwrap(), original);
    assert_eq!(d.content().components.len(), 1);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .resolve_faces("body")
            .unwrap(),
        d.resolve_faces("body").unwrap()
    );
    let mut bad = serde_json::to_value(p).unwrap();
    bad["steps"][2]["action"]["target"]["source"]["name"] = json!("box");
    assert!(
        serde_json::from_value::<Program>(bad)
            .unwrap()
            .validate()
            .is_err()
    );
}
