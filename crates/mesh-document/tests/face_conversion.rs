use mesh_document::*;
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
fn sheet() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn conversion_selection_preview_replay_history_and_native_are_atomic() {
    let mut document = Document::new(sheet()).unwrap();
    let face = *document.mesh().faces.keys().next().unwrap();
    document
        .apply_commands(
            "select",
            vec![Command::SetSelection {
                name: "sheet".into(),
                selection: Selection::faces([face]),
            }],
            &mut Reference,
        )
        .unwrap();
    let commands = vec![Command::ApplyToSelection {
        name: "$sheet".into(),
        operation: SelectionOperation::TriangulateFaces {},
        output_prefix: Some("tri".into()),
    }];
    let before = document.content().clone();
    let revision = document.revision();
    let preview = document
        .prepare_commands("triangulate", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(document.content(), &before);
    assert_eq!(document.revision(), revision);
    let candidate = preview.preview().clone();
    assert_eq!(candidate.mesh.faces.len(), 2);
    assert_eq!(candidate.outputs["tri.edges.diagonals"].entities.len(), 1);
    document.commit(preview).unwrap();
    assert_eq!(document.content(), &candidate);
    assert!(
        document
            .apply_commands("triangulate", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let before_join = document.content().clone();
    let commands = vec![Command::ApplyToSelection {
        name: "$tri.edges.diagonals".into(),
        operation: SelectionOperation::TrianglesToQuads {},
        output_prefix: Some("paired".into()),
    }];
    let preview = document
        .prepare_commands("join", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(document.content(), &before_join);
    assert_eq!(preview.preview().mesh.faces.len(), 1);
    document.commit(preview).unwrap();
    let final_state = document.content().clone();
    assert!(
        document
            .apply_commands("join", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(
        Document::from_json(&document.to_json().unwrap())
            .unwrap()
            .content(),
        &final_state
    );
    document.undo().unwrap();
    assert_eq!(document.content(), &before_join);
    document.undo().unwrap();
    assert_eq!(document.content(), &before);
    document.redo().unwrap();
    document.redo().unwrap();
    assert_eq!(document.content(), &final_state);
    let before = document.content().clone();
    let revision = document.revision();
    let face = *document.mesh().faces.keys().next().unwrap();
    assert!(
        document
            .apply(
                "late-failure",
                vec![
                    Operation::TriangulateFaces { faces: vec![face] },
                    Operation::TrianglesToQuads {
                        edges: vec![EdgeId(u64::MAX)]
                    }
                ],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(document.content(), &before);
    assert_eq!(document.revision(), revision);
}
#[test]
fn semantic_program_conversion_regenerates_and_rejects_bad_pair_counts() {
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../docs/examples/face-conversion.jsonl")
            .lines()
            .nth(2)
            .unwrap(),
    )
    .unwrap();
    let definition = request["commands"][0]["program"].clone();
    let program: program::Program = serde_json::from_value(definition.clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.mesh().faces.len(), 1);
    let old = d.content().outputs["paired.quads"].clone();
    assert_eq!(old.entities.len(), 1);
    assert_eq!(
        d.mesh().faces.values().next().unwrap().quad_diagonal,
        Some(QuadDiagonal::ZeroTwo)
    );
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("width".into(), 3.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.mesh().faces.len(), 1);
    assert_ne!(d.content().outputs["paired.quads"], old);
    assert_eq!(
        d.mesh()
            .vertices
            .values()
            .map(|p| p[0])
            .fold(f32::NEG_INFINITY, f32::max),
        1.5
    );
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
    let before = d.content().clone();
    let revision = d.revision();
    let mut bad = definition;
    bad["steps"][2]["action"]["target"]["min_count"] = serde_json::json!(2);
    bad["steps"][2]["action"]["target"]["max_count"] = serde_json::json!(2);
    assert!(
        d.apply_commands(
            "bad-count",
            vec![Command::ReplaceProgram {
                program: serde_json::from_value(bad).unwrap()
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
