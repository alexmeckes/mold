use mesh_document::{program::Program, *};
use mesh_model::*;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
#[test]
fn game_kit_regenerates_reopens_and_rejects_atomically() {
    let program: Program = serde_json::from_str(include_str!(
        "../../../artifacts/game-assets/kit-program.json"
    ))
    .unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "kit",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    assert!(!d.mesh().game_attributes.colors.is_empty());
    assert!(!d.content().outputs["wall_shell.rim"].entities.is_empty());
    assert!(d.capabilities().contains(&"game_assets_v1".into()));
    d.apply_commands(
        "height",
        vec![Command::SetParameters {
            values: std::collections::BTreeMap::from([("wall_height".into(), 4.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let after = d.content().clone();
    assert_ne!(before.mesh.vertices, after.mesh.vertices);
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("wall_height".into(), -1.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &after);
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(reopened.content(), &after);
    reopened
        .apply_commands(
            "height-again",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("wall_height".into(), 3.)]),
            }],
            &mut Reference,
        )
        .unwrap();
    validate(reopened.mesh()).unwrap();
}
