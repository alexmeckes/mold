use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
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
fn semantic_slide_preview_replay_history_native_and_late_failure_are_atomic() {
    let mesh = plane();
    let selected = mesh
        .vertices
        .iter()
        .filter(|(_, p)| p[0] == -1.)
        .map(|(id, _)| id.0)
        .collect();
    let mut doc = Document::new(mesh).unwrap();
    doc.set_selection("left", EntityKind::Vertex, selected)
        .unwrap();
    let command = Command::ApplyToSelection {
        name: "$left".into(),
        operation: SelectionOperation::VertexSlide {
            direction: [1., 0., 0.],
            min_dot: 0.999,
            factor: 0.25,
        },
        output_prefix: Some("slide".into()),
    };
    let before = doc.content().clone();
    let revision = doc.revision();
    let prepared = doc
        .prepare_commands("slide", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(doc.content(), &before);
    assert_eq!(doc.revision(), revision);
    let preview = prepared.preview().clone();
    doc.commit(prepared).unwrap();
    assert_eq!(doc.content(), &preview);
    assert_eq!(
        doc.content().outputs["slide.vertices.moved"].entities.len(),
        2
    );
    assert_eq!(doc.content().outputs["slide.edges.rails"].entities.len(), 2);
    assert!(
        doc.apply_commands("slide", vec![command.clone()], &mut Reference)
            .unwrap()
            .replayed
    );
    let loaded = Document::from_json(&doc.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &preview);
    doc.undo().unwrap();
    assert_eq!(doc.content(), &before);
    doc.redo().unwrap();
    assert_eq!(doc.content(), &preview);
    doc.undo().unwrap();
    let revision = doc.revision();
    let invalid = Command::ApplyToSelection {
        name: "$slide.vertices.moved".into(),
        operation: SelectionOperation::VertexSlide {
            direction: [1., 0., 0.],
            min_dot: 0.999,
            factor: 1.,
        },
        output_prefix: None,
    };
    assert!(
        doc.apply_commands("late-failure", vec![command, invalid], &mut Reference)
            .is_err()
    );
    assert_eq!(doc.content(), &before);
    assert_eq!(doc.revision(), revision);
}
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"factor":{"value":0.25,"min":0,"max":1},"direction_x":{"value":1,"min":-1,"max":1}},"steps":[{"name":"panel","action":{"kind":"plane","size":[2,2]}},{"name":"slid","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-1,-1,0],"max":[-1,1,0]}},"entity_kind":"vertex","min_count":2,"max_count":2},"operation":{"kind":"vertex_slide","direction":[{"parameter":"direction_x"},0,0],"min_dot":0.999,"factor":{"parameter":"factor"}}}}]})).unwrap()
}
#[test]
fn count_checked_scalar_direction_factor_program_regenerates_and_failure_rolls_back() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply_commands(
        "define",
        vec![Command::DefineProgram { program: program() }],
        &mut Reference,
    )
    .unwrap();
    let before = doc.content().clone();
    doc.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("factor".into(), 0.5)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let updated = doc.content().clone();
    assert_ne!(updated.mesh, before.mesh);
    assert_eq!(
        updated
            .mesh
            .vertices
            .values()
            .filter(|p| p[0] == 0.)
            .count(),
        2
    );
    for (name, value) in [
        ("factor", 0.),
        ("factor", 1.),
        ("direction_x", 0.),
        ("direction_x", -1.),
    ] {
        let revision = doc.revision();
        assert!(
            doc.apply_commands(
                format!("invalid-{name}-{value}"),
                vec![Command::SetParameters {
                    values: BTreeMap::from([(name.into(), value)])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(doc.content(), &updated);
        assert_eq!(doc.revision(), revision);
    }
    let loaded = Document::from_json(&doc.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &updated);
    doc.undo().unwrap();
    assert_eq!(doc.content(), &before);
    doc.redo().unwrap();
    assert_eq!(doc.content(), &updated);
}
#[test]
fn ambiguous_or_absent_semantic_rail_rejects_without_mutation() {
    let mesh = plane();
    let id = mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [-1., -1., 0.])
        .unwrap()
        .0
        .0;
    let mut doc = Document::new(mesh).unwrap();
    doc.set_selection("corner", EntityKind::Vertex, vec![id])
        .unwrap();
    let before = doc.content().clone();
    let revision = doc.revision();
    for direction in [[1., 1., 0.], [-1., -1., 0.]] {
        assert!(
            doc.apply_commands(
                format!("ambiguous-{direction:?}"),
                vec![Command::ApplyToSelection {
                    name: "$corner".into(),
                    operation: SelectionOperation::VertexSlide {
                        direction,
                        min_dot: 0.5,
                        factor: 0.25
                    },
                    output_prefix: None
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), revision);
    }
}
