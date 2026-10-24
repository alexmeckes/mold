use mesh_document::*;
use mesh_model::*;
use serde_json::json;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn program() -> program::Program {
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../docs/examples/subdivision-patch-fair.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    let mut value = request["commands"][0]["program"].clone();
    value["steps"][4]["action"]["operation"]["kind"] = json!("subdivision_crease_fair");
    serde_json::from_value(value).unwrap()
}
#[test]
fn crease_fairing_program_replay_regeneration_native_history_and_named_pins() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram { program: program() };
    d.apply_commands("fair", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(d.resolve_selection("$fair.patch").unwrap().len(), 16);
    assert_eq!(
        d.resolve_selection("$fair.vertices.pinned").unwrap().len(),
        1
    );
    assert!(
        !d.resolve_selection("$fair.vertices.moved")
            .unwrap()
            .is_empty()
    );
    assert!(
        d.apply_commands("fair", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let before = d.content().clone();
    let mut d = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(&before, d.content());
    d.apply_commands(
        "strength",
        vec![Command::SetParameters {
            values: [("fairness".into(), 0.95)].into(),
        }],
        &mut Reference,
    )
    .unwrap();
    let after = d.content().clone();
    assert_ne!(&before, &after);
    d.undo().unwrap();
    assert_eq!(&before, d.content());
    d.redo().unwrap();
    assert_eq!(&after, d.content());
}
#[test]
fn failed_program_and_prior_selection_publish_nothing() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let mut p = serde_json::to_value(program()).unwrap();
    p["steps"][4]["action"]["operation"]["params"]["iterations"] = json!(1);
    p["steps"][4]["action"]["operation"]["params"]["tolerance"] = json!(1e-12);
    assert!(
        d.apply_commands(
            "bad",
            vec![
                Command::SetSelection {
                    name: "empty".into(),
                    selection: Selection::faces([])
                },
                Command::DefineProgram {
                    program: serde_json::from_value(p).unwrap()
                }
            ],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), revision);
    assert_eq!(d.content(), &before);
    assert!(d.resolve_selection("$empty").is_err());
}
