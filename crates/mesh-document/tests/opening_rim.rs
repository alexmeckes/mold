use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "opening-rim-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"rim_width":{"value":0.06,"min":0.01,"max":0.4}},"steps":[
 {"name":"housing_profile","action":{"kind":"profile","outer":{"kind":"rectangle","center":[0,0],"size":[4,2]},"holes":[{"name":"opening","shape":{"kind":"rectangle","center":[0,0],"size":[2.8,0.9]}}]}},
 {"name":"housing","action":{"kind":"edit","target":{"source":{"kind":"output","step":"housing_profile","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"extrude_profile","height":0.3}}},
 {"name":"port_rim","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"opening_rim","hole":"opening","width":{"parameter":"rim_width"},"segments":4,"profile":"round"}}}
 ]})).unwrap()
}
#[test]
fn parameter_replay_undo_native_and_atomic_rejection() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: program() }],
        &mut r,
    )
    .unwrap();
    assert_eq!(d.output("port_rim.rim_faces").unwrap().entities.len(), 16);
    assert!(d.capabilities().contains(&"opening_rims_v1".into()));
    let initial = d.content().clone();
    let change = vec![Command::SetParameters {
        values: BTreeMap::from([("rim_width".into(), 0.1)]),
    }];
    d.apply_commands("width", change.clone(), &mut r).unwrap();
    let resized = d.content().clone();
    assert_ne!(initial.mesh, resized.mesh);
    let n = r.calls;
    let receipt = d.apply_commands("width", change, &mut r).unwrap();
    assert!(receipt.replayed);
    assert_eq!(r.calls, n);
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: BTreeMap::from([("rim_width".into(), 0.4)])
            }],
            &mut r
        )
        .is_err()
    );
    assert_eq!(d.content(), &resized);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &initial);
    d.redo().unwrap();
    assert_eq!(d.content(), &resized);
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &resized);
    let schema = mesh_document::schema::bundle().to_string();
    assert!(schema.contains("opening_rim"));
}

#[test]
fn direct_named_selection_is_atomic_and_runnable_example_installs() {
    let example: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/examples/opening-rim.jsonl")).unwrap();
    let commands: Vec<Command> = serde_json::from_value(example["commands"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply_commands("example", commands, &mut r).unwrap();
    assert_eq!(d.output("port_rim.rim_faces").unwrap().entities.len(), 16);
    d.undo().unwrap();
    // Run the first two program steps, then select the top cap explicitly.
    let mut p = program();
    p.steps.pop();
    d.apply_commands("prism", vec![Command::DefineProgram { program: p }], &mut r)
        .unwrap();
    // Baking is required before manual selection edits on a program-owned mesh.
    d.apply_commands("bake", vec![Command::BakeProgram {}], &mut r)
        .unwrap();
    d.apply_commands(
        "select",
        vec![Command::SelectQuery {
            name: "mouth".into(),
            query: queries::Query::Normal {
                direction: [0., 0., 1.],
                min_dot: 0.999,
            },
        }],
        &mut r,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let selection = |hole: &str| Command::ApplyToSelection {
        name: "mouth".into(),
        operation: SelectionOperation::OpeningRim {
            hole: hole.into(),
            width: 0.06,
            segments: 4,
            profile: opening_rim::Profile::Round,
        },
        output_prefix: Some("rim".into()),
    };
    assert!(
        d.apply_commands("bad", vec![selection("wrong")], &mut r)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    d.apply_commands("finish", vec![selection("opening")], &mut r)
        .unwrap();
    assert_eq!(d.output("rim.rim_faces").unwrap().entities.len(), 16);
}
