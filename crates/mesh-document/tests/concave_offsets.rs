use mesh_document::*;
use mesh_model::*;
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
#[test]
fn program_regeneration_roundtrip_and_failure_are_atomic() {
    let program = serde_json::from_str(include_str!(
        "../../../artifacts/concave-offsets/offset-program.json"
    ))
    .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let before_json = d.to_json().unwrap();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "collapse",
            vec![Command::SetParameters {
                values: BTreeMap::from([("distance".into(), 1.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), revision);
    let before_state: serde_json::Value = serde_json::from_str(&before_json).unwrap();
    let after_state: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    let changed = before_state["payload"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(k, v)| after_state["payload"][*k] != **v)
        .map(|(k, _)| k.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        changed,
        ["next_id"],
        "only unpublished replay IDs may be reserved"
    );
    assert!(d.next_id() > before_state["payload"]["next_id"].as_u64().unwrap());
    assert_eq!(d.content(), &before);
    d.apply_commands(
        "inward",
        vec![Command::SetParameters {
            values: BTreeMap::from([("distance".into(), -0.125)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let after = d.content().clone();
    assert_ne!(before, after);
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
    validate(d.mesh()).unwrap();
}
