use mesh_document::{program::Program, *};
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
fn program() -> Program {
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../docs/examples/subdivision-topology.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    serde_json::from_value(request["commands"][0]["program"].clone()).unwrap()
}
#[test]
fn all_three_operations_regenerate_replay_and_continue_after_native_load() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program: program() }];
    document
        .apply_commands("build", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(document.mesh().faces.len(), 9);
    assert!(
        document
            .mesh()
            .faces
            .values()
            .all(|f| f.vertices.len() == 4)
    );
    assert_eq!(
        document.resolve_selection("$simplify.strip").unwrap().len(),
        4
    );
    assert_eq!(
        document
            .resolve_selection("$simplify.edges.boundary_a")
            .unwrap()
            .len(),
        4
    );
    assert!(
        document
            .apply_commands("build", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let first = document.content().clone();
    document
        .apply_commands(
            "width",
            vec![Command::SetParameters {
                values: [("width".into(), 0.15)].into(),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_ne!(document.content().program, first.program);
    // The retained second ring moves from radius .76 to .70 after regeneration;
    // verify geometry independently of regenerated numeric entity IDs.
    let corners_at = |mesh: &PolyMesh, radius: f32| {
        mesh.vertices
            .values()
            .filter(|p| (p[0].abs() - radius).abs() < 1e-6 && (p[1].abs() - radius).abs() < 1e-6)
            .count()
    };
    assert_eq!(corners_at(&first.mesh, 0.76), 4);
    assert_eq!(corners_at(document.mesh(), 0.76), 0);
    assert_eq!(corners_at(document.mesh(), 0.70), 4);
    let regenerated = document.content().clone();
    let mut loaded = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &regenerated);
    assert!(
        loaded
            .capabilities()
            .contains(&"subdivision_topology_tools_v1".to_owned())
    );
    loaded.apply_commands("continue",vec![Command::BakeProgram {},Command::ApplyToSelection {
        name:"$rings.cap".into(),
        operation:serde_json::from_value(json!({"kind":"quad_inset_band","params":{"rings":[{"fraction":0.2,"normal_offset":0}]}})).unwrap(),
        output_prefix:Some("continued".into()),
    }],&mut Reference).unwrap();
    assert_eq!(loaded.resolve_selection("$continued.cap").unwrap().len(), 1);
    document.undo().unwrap();
    assert_eq!(document.content(), &first);
    document.redo().unwrap();
    assert_eq!(document.content(), &regenerated);
}

#[test]
fn preview_and_invalid_parameters_do_not_publish_partial_topology() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let before = document.content().clone();
    let preview = document
        .prepare_commands(
            "preview",
            vec![Command::DefineProgram { program: program() }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(preview.preview().mesh.faces.len(), 9);
    assert_eq!(document.content(), &before);
    document.commit(preview).unwrap();
    let before = document.content().clone();
    let revision = document.revision();
    assert!(
        document
            .apply_commands(
                "bad-width",
                vec![Command::SetParameters {
                    values: [("width".into(), 0.49)].into()
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(document.content(), &before);
    assert_eq!(document.revision(), revision);
    // Wrong cardinality must fail before binding a one-face operation.
    let mut invalid = serde_json::to_value(program()).unwrap();
    invalid["steps"][3]["action"]["target"]["max_count"] = json!(2);
    assert!(
        document
            .prepare_commands(
                "bad-count",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(invalid).unwrap()
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(document.content(), &before);
    assert_eq!(document.revision(), revision);
}

#[test]
fn direct_and_selection_schemas_discover_bounded_contracts() {
    for name in ["quad_patch_replace", "quad_inset_band", "quad_strip_remove"] {
        let contract = &schema::contracts()[name];
        assert_eq!(
            contract["native_capability"],
            "subdivision_topology_tools_v1"
        );
        let _: Operation = serde_json::from_value(contract["example"].clone()).unwrap();
    }
}
