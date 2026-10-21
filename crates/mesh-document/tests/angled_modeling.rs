use mesh_document::{program::Program, *};
use mesh_model::*;
#[derive(Default)]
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
        "../../../artifacts/angled-modeling/duct-program.json"
    ))
    .unwrap()
}
#[test]
fn angled_duct_regenerates_reopens_and_rejects_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: fixture() }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    for role in [
        "round.fillet_faces",
        "notch.operand.solid.outer_walls",
        "left.head.wall",
        "right.head.wall",
    ] {
        assert!(!d.content().outputs[role].entities.is_empty(), "{role}");
    }
    d.apply_commands(
        "lengthen",
        vec![Command::SetParameters {
            values: std::collections::BTreeMap::from([("length".into(), 16.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let after = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("bore_radius".into(), 2.5)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &after);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(reopened.content(), &after);
    reopened
        .apply_commands(
            "reset",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("length".into(), 15.)]),
            }],
            &mut Reference,
        )
        .unwrap();
    validate(reopened.mesh()).unwrap();
    assert!(d.capabilities().contains(&"angled_modeling_v1".into()));
}

#[test]
fn small_oblique_composition_rejection_leaves_the_document_unchanged() {
    let program: Program = serde_json::from_str(include_str!(
        "../../../artifacts/angled-modeling/rejected/small-flange-program.json"
    ))
    .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "rejected",
            vec![Command::DefineProgram { program }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
