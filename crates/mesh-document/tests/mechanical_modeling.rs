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
#[test]
fn exact_reconstruction_accepts_previously_rejected_curved_assemblies() {
    for name in [
        "rejected-boolean-slots-program",
        "rejected-curved-bosses-program",
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
            "../../artifacts/modeling-primitives/validation/{name}.json"
        ));
        let program: Program =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        if let Err(e) = d.apply_commands(
            name,
            vec![Command::DefineProgram { program }],
            &mut Reference,
        ) {
            panic!("{name}: {e}");
        }
        validate(d.mesh()).unwrap();
    }
}
fn fixture(name: &str) -> Program {
    serde_json::from_str(
        &std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
                "../../artifacts/mechanical-modeling/{name}-program.json"
            )),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn enclosure_and_lid_regenerate_preserve_roles_and_reopen_atomically() {
    for name in ["enclosure", "lid"] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram {
                program: fixture(name),
            }],
            &mut Reference,
        )
        .unwrap();
        let role = if name == "enclosure" {
            "left_boss.bore.wall"
        } else {
            "left_counterbore.head.wall"
        };
        assert!(!d.content().outputs[role].entities.is_empty());
        let before = d.content().clone();
        d.apply_commands(
            "resize",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("width".into(), 11.)]),
            }],
            &mut Reference,
        )
        .unwrap();
        assert!(!d.content().outputs[role].entities.is_empty());
        let changed = d.content().clone();
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "bad",
                vec![Command::SetParameters {
                    values: std::collections::BTreeMap::from([("bore_radius".into(), 0.5)])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &changed);
        assert_eq!(d.revision(), revision);
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &changed);
        let reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(reopened.content(), &changed);
        assert!(
            d.capabilities()
                .contains(&"mechanical_modeling_v1".to_string())
        );
    }
}
