use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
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
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn selection_program_parameters_history_and_native_roundtrip() {
    let mesh = cube();
    let v = *mesh.vertices.keys().next().unwrap();
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, e)| e.vertices.contains(&v).then_some(id.0))
        .collect::<Vec<_>>();
    let mut d = Document::new(mesh.clone()).unwrap();
    d.set_selection("corner", EntityKind::Edge, edges).unwrap();
    let edit = serde_json::from_value(json!({"kind":"connected_bevel","width":0.1})).unwrap();
    d.apply_commands(
        "selected",
        vec![Command::ApplyToSelection {
            name: "corner".into(),
            operation: edit,
            output_prefix: Some("beveled".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        d.content().outputs["beveled.junction_faces"].entities.len(),
        4
    );
    let after = d.content().clone();
    d.undo().unwrap();
    assert_eq!(d.mesh(), &mesh);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        &after
    );
    let mut d = Document::new(mesh).unwrap();
    let program:Program=serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":0.1,"min":0,"max":1}},"steps":[{"name":"bevel","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-1,-1,-1],"max":[1,1,-1],"mode":"contained"}},"entity_kind":"edge","min_count":4,"max_count":4},"operation":{"kind":"connected_bevel","width":{"parameter":"width"}}}}]})).unwrap();
    d.apply_commands(
        "program",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    d.apply_commands(
        "width",
        vec![Command::SetParameters {
            values: BTreeMap::from([("width".into(), 0.15)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let after = d.content().clone();
    assert_ne!(before.mesh, after.mesh);
    let revision = d.revision();
    let serialized = d.to_json().unwrap();
    assert!(
        d.apply_commands(
            "invalid",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 0.9)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), revision);
    assert_eq!(d.to_json().unwrap(), serialized);
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &after);
    assert!(loaded.capabilities().contains(&"connected_bevel_v1".into()));
}
#[test]
fn published_example_is_a_valid_program_and_new_profile_options_reject() {
    let line: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/examples/connected-bevel.jsonl")).unwrap();
    let program: Program = serde_json::from_value(line["commands"][0]["program"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "example",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        d.content().outputs["beveled.bevel_faces"].entities.len(),
        16
    );
    assert!(
        serde_json::from_value::<SelectionOperation>(
            json!({"kind":"connected_bevel","width":0.1,"segments":4})
        )
        .is_err()
    );
}
