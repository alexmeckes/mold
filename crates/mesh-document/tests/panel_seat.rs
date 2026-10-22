use mesh_document::{program::Program, *};
use mesh_model::*;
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
fn fixture() -> Program {
    serde_json::from_str(include_str!(
        "../../../artifacts/panel-seats/panel-program.json"
    ))
    .unwrap()
}
#[test]
fn replay_selection_native_undo_and_atomic_invalid_fit() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "create",
        vec![Command::DefineProgram { program: fixture() }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("gap".into(), 0.06), ("depth".into(), 0.24)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let after = d.content().clone();
    assert_ne!(before.mesh, after.mesh);
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        &after
    );
    assert!(d.capabilities().contains(&"panel_seats_v1".into()));
    for role in ["seat", "lip", "cover", "gasket"] {
        assert!(
            !d.resolve_faces(&format!("panel.{role}"))
                .unwrap()
                .is_empty()
        );
    }
    let revision = d.revision();
    let mut bad = fixture();
    bad.steps.last_mut().unwrap().action=serde_json::from_value(serde_json::json!({"kind":"edit","target":{"source":{"kind":"output","step":"outline","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"panel_seat","params":{"gap":0.2,"recess_depth":0.2,"lip_width":0.18,"wall_width":0.14,"seat_thickness":0.12,"cover_thickness":0.12,"part_spacing":2,"material":2}}})).unwrap();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::ReplaceProgram { program: bad }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), revision);
    assert_eq!(d.content(), &after);
}
#[test]
fn direct_selection_routes_one_outline() {
    let mut program = fixture();
    program.steps.pop();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "outline",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    d.apply_commands("bake", vec![Command::BakeProgram {}], &mut Reference)
        .unwrap();
    let p=serde_json::from_value(serde_json::json!({"gap":0.04,"recess_depth":0.2,"lip_width":0.18,"wall_width":0.14,"seat_thickness":0.12,"cover_thickness":0.12,"part_spacing":2,"material":2})).unwrap();
    d.apply_commands(
        "seat",
        vec![Command::ApplyToSelection {
            name: "outline.faces".into(),
            operation: SelectionOperation::PanelSeat { params: p },
            output_prefix: Some("fitted".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.resolve_faces("fitted.lip").unwrap().is_empty());
}
