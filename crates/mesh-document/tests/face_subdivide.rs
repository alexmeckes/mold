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
fn plane() -> PolyMesh {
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
fn selection_preview_commit_replay_history_native_and_late_failure_are_atomic() {
    let mut d = Document::new(plane()).unwrap();
    let face = *d.mesh().faces.keys().next().unwrap();
    d.apply_commands(
        "select",
        vec![Command::SetSelection {
            name: "surface".into(),
            selection: Selection::faces([face]),
        }],
        &mut Reference,
    )
    .unwrap();
    let commands = vec![Command::ApplyToSelection {
        name: "$surface".into(),
        operation: SelectionOperation::SubdivideFaces { segments: 3 },
        output_prefix: Some("grid".into()),
    }];
    let before = d.content().clone();
    let revision = d.revision();
    let preview = d
        .prepare_commands("subdivide", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let candidate = preview.preview().clone();
    assert_eq!(candidate.mesh.faces.len(), 9);
    assert_eq!(candidate.outputs["grid.faces"].entities.len(), 9);
    d.commit(preview).unwrap();
    assert_eq!(d.content(), &candidate);
    assert!(
        d.apply_commands("subdivide", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        &candidate
    );
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &candidate);
    d.undo().unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply(
            "late-failure",
            vec![
                Operation::SubdivideFaces {
                    faces: vec![face],
                    segments: 2
                },
                Operation::SubdivideFaces {
                    faces: vec![face],
                    segments: 0
                }
            ],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
#[test]
fn semantic_program_targets_regenerate_native_outputs_and_enforce_counts() {
    let line = include_str!("../../../docs/examples/face-subdivision.jsonl")
        .lines()
        .nth(1)
        .unwrap();
    let request: serde_json::Value = serde_json::from_str(line).unwrap();
    let definition = request["commands"][0]["program"].clone();
    let program: program::Program = serde_json::from_value(definition.clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.mesh().faces.len(), 14);
    assert_eq!(d.content().outputs["grid.faces"].entities.len(), 9);
    assert_eq!(d.content().outputs["grid.conformed"].entities.len(), 4);
    assert_eq!(
        d.content().outputs["grid.edges.descendants"].entities.len(),
        12
    );
    let ids = d.content().outputs["grid.faces"].clone();
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("width".into(), 3.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(d.content().outputs["grid.faces"], ids);
    assert_eq!(d.content().outputs["grid.faces"].entities.len(), 9);
    assert_eq!(
        d.mesh()
            .vertices
            .values()
            .map(|p| p[0])
            .fold(f32::NEG_INFINITY, f32::max),
        1.5
    );
    let checkpoint = d.to_json().unwrap();
    let reopened = Document::from_json(&checkpoint).unwrap();
    assert_eq!(reopened.content(), d.content());
    let before = d.content().clone();
    let revision = d.revision();
    let mut bad = definition;
    bad["steps"][1]["action"]["target"]["min_count"] = serde_json::json!(2);
    bad["steps"][1]["action"]["target"]["max_count"] = serde_json::json!(2);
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
