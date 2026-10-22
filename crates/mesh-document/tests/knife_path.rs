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
fn knife_selection_preview_replay_native_undo_redo_and_late_failure_are_atomic() {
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
    let before = d.content().clone();
    let revision = d.revision();
    let commands = vec![Command::ApplyToSelection {
        name: "$surface".into(),
        operation: SelectionOperation::KnifePath {
            points: vec![[-1., 0., 0.], [0., 0.5, 0.], [1., 0., 0.]],
        },
        output_prefix: Some("knife".into()),
    }];
    let preview = d
        .prepare_commands("knife", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let candidate = preview.preview().clone();
    assert_eq!(candidate.mesh.faces.len(), 2);
    assert_eq!(candidate.outputs["knife.cut_faces"].entities.len(), 2);
    assert_eq!(candidate.outputs["knife.edges.cut"].entities.len(), 2);
    assert_eq!(
        candidate.outputs["knife.vertices.inserted"].entities.len(),
        3
    );
    d.commit(preview).unwrap();
    assert!(
        d.apply_commands("knife", commands, &mut Reference)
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
    let before = d.content().clone();
    let revision = d.revision();
    let face = *d.mesh().faces.keys().next().unwrap();
    assert!(
        d.apply(
            "late-failure",
            vec![
                Operation::SetMaterial {
                    faces: vec![face],
                    material: 9
                },
                Operation::KnifePath {
                    faces: vec![face],
                    points: vec![[0., 0., 0.], [0., 0., 0.]]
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
fn knife_program_scalar_points_regenerate_named_outputs_and_failed_parameters_atomically() {
    let line = include_str!("../../../docs/examples/knife-path.jsonl")
        .lines()
        .nth(1)
        .unwrap();
    let request: serde_json::Value = serde_json::from_str(line).unwrap();
    let definition = request["commands"][0]["program"].clone();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram {
            program: serde_json::from_value(definition.clone()).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    let ids = d.content().outputs["knife.cut_faces"].clone();
    assert!(ids.entities.len() >= 4);
    assert_eq!(d.content().outputs["knife.edges.cut"].entities.len(), 4);
    d.apply_commands(
        "bend",
        vec![Command::SetParameters {
            values: BTreeMap::from([("height".into(), -0.25)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(d.content().outputs["knife.cut_faces"], ids);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad-param",
            vec![Command::SetParameters {
                values: BTreeMap::from([("height".into(), 0.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let mut bad = definition;
    bad["steps"][2]["action"]["target"]["min_count"] = serde_json::json!(3);
    bad["steps"][2]["action"]["target"]["max_count"] = serde_json::json!(3);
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
