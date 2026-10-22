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
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn selection_preview_replay_history_native_and_failed_requests_are_atomic() {
    let mesh = cube();
    let v = *mesh.vertices.keys().next().unwrap();
    let mut d = Document::new(mesh.clone()).unwrap();
    d.set_selection("corner", EntityKind::Vertex, vec![v.0])
        .unwrap();
    let command = Command::ApplyToSelection {
        name: "corner".into(),
        operation: SelectionOperation::BevelVertices {
            width: 0.25,
            segments: 4,
        },
        output_prefix: Some("cut".into()),
    };
    let prior = d.content().clone();
    let preview = d
        .prepare_commands("cut", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &prior);
    let receipt = d.commit(preview).unwrap();
    assert!(!receipt.replayed);
    assert_eq!(d.content().outputs["cut.bevel_faces"].entities.len(), 10);
    assert_eq!(
        d.content().outputs["cut.vertices.cut_vertices"]
            .entities
            .len(),
        12
    );
    assert_eq!(
        d.content().outputs["cut.edges.bevel_boundary"]
            .entities
            .len(),
        3
    );
    let after = d.content().clone();
    let replay = d
        .apply_commands("cut", vec![command], &mut Reference)
        .unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.revision, receipt.revision);
    assert_eq!(d.content(), &after);
    d.undo().unwrap();
    assert_eq!(d.mesh(), &mesh);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &after);
    let revision = d.revision();
    let before = d.content().clone();
    assert!(
        d.apply(
            "invalid",
            vec![Operation::BevelVertices {
                vertices: vec![v],
                width: 0.25,
                segments: 4
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), revision);
    assert_eq!(d.content(), &before);
}
#[test]
fn runnable_program_regenerates_semantic_vertex_targets_and_preserves_native_intent() {
    let line: serde_json::Value =
        serde_json::from_str(include_str!("../../../docs/examples/vertex-bevel.jsonl")).unwrap();
    let program: Program = serde_json::from_value(line["commands"][0]["program"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram { program };
    d.apply_commands("program", vec![command.clone()], &mut Reference)
        .unwrap();
    let before = d.content().clone();
    let old_ids = before.outputs["beveled.vertices.cut_vertices"]
        .entities
        .clone();
    let replay = d
        .apply_commands("program", vec![command], &mut Reference)
        .unwrap();
    assert!(replay.replayed);
    d.apply_commands(
        "width",
        vec![Command::SetParameters {
            values: BTreeMap::from([("width".into(), 0.5)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let after = d.content().clone();
    assert_ne!(before.mesh, after.mesh);
    assert_ne!(
        old_ids,
        after.outputs["beveled.vertices.cut_vertices"].entities
    );
    assert_eq!(after.outputs["beveled.bevel_faces"].entities.len(), 10);
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "invalid",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 2.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &after);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let serialized = d.to_json().unwrap();
    let reopened = Document::from_json(&serialized).unwrap();
    assert_eq!(reopened.content(), &after);
    assert!(reopened.content().program.is_some());
    // Counts stay part of the editable target contract on native round-trip.
    assert!(serialized.contains("vertex_bounds"));
    assert!(serialized.contains("bevel_vertices"));
    assert!(
        serde_json::from_value::<SelectionOperation>(
            json!({"kind":"bevel_vertices","width":0.25,"segments":4,"rounded":true})
        )
        .is_err()
    );
}
