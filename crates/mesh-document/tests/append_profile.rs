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
fn append_program_scalars_roles_collision_and_native_roundtrip() {
    let program = serde_json::from_str(include_str!(
        "../../../artifacts/append-profile/program.json"
    ))
    .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "create",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.output("sketch.faces").unwrap().entities.len(), 1);
    let before = d.content().clone();
    let rev = d.revision();
    let history = d.history();
    assert!(
        d.apply_commands(
            "collision",
            vec![Command::SetParameters {
                values: BTreeMap::from([("x".into(), 0.75)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), rev);
    assert_eq!(d.history(), history);
    d.apply_commands(
        "move",
        vec![Command::SetParameters {
            values: BTreeMap::from([("x".into(), 5.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let after = d.content().clone();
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
}
