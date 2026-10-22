use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
use std::collections::BTreeMap;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|error| error.to_string())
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
fn rounded_program() -> Program {
    serde_json::from_value(json!({
        "version":1,
        "parameters":{"width":{"value":0.1,"min":0.01,"max":1},"length":{"value":2,"min":2,"max":4}},
        "steps":[
            {"name":"body","action":{"kind":"box","size":[{"parameter":"length"},2,2]}},
            {"name":"rounded","action":{"kind":"edit","target":{
                "source":{"kind":"query","query":{"kind":"edge_bounds","min":[-4,-2,-1],"max":[4,2,-1],"mode":"contained"}},
                "entity_kind":"edge","min_count":4,"max_count":4},
                "operation":{"kind":"rounded_bevel","width":{"parameter":"width"},"segments":4}}}
        ]
    })).unwrap()
}
#[test]
fn semantic_edge_selection_private_prepare_commit_replay_and_history() {
    let mesh = cube();
    let vertex = *mesh.vertices.keys().next().unwrap();
    let edges = mesh
        .edges
        .iter()
        .filter_map(|(&id, edge)| edge.vertices.contains(&vertex).then_some(id.0))
        .collect();
    let mut document = Document::new(mesh.clone()).unwrap();
    document
        .set_selection("corner", EntityKind::Edge, edges)
        .unwrap();
    let commands = vec![Command::ApplyToSelection {
        name: "$corner".into(),
        operation: SelectionOperation::RoundedBevel {
            width: 0.1,
            segments: 4,
        },
        output_prefix: Some("rounded".into()),
    }];
    let before = document.content().clone();
    let revision = document.revision();
    let prepared = document
        .prepare_commands("round", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(document.content(), &before);
    assert_eq!(document.revision(), revision);
    for role in [
        "faces",
        "modified_faces",
        "bevel_faces",
        "junction_faces",
        "termination_faces",
    ] {
        assert!(
            prepared.preview().outputs[&format!("rounded.{role}")]
                .entities
                .iter()
                .all(|entity| matches!(entity, EntityRef::Face(_)))
        );
    }
    assert!(
        !prepared.preview().outputs["rounded.bevel_faces"]
            .entities
            .is_empty()
    );
    assert!(
        !prepared.preview().outputs["rounded.junction_faces"]
            .entities
            .is_empty()
    );
    let candidate = prepared.preview().clone();
    document.commit(prepared).unwrap();
    assert_eq!(document.content(), &candidate);
    assert!(
        document
            .apply_commands("round", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let resolved = document.resolve_selection("$rounded.bevel_faces").unwrap();
    assert_eq!(
        resolved.len(),
        candidate.outputs["rounded.bevel_faces"].entities.len()
    );
    document.undo().unwrap();
    assert_eq!(document.mesh(), &mesh);
    document.redo().unwrap();
    assert_eq!(document.content(), &candidate);
    let loaded = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &candidate);
    assert!(loaded.capabilities().contains(&"rounded_bevel_v1".into()));
}
#[test]
fn program_regenerates_width_and_dimensions_and_rejects_atomically() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "program",
            vec![Command::DefineProgram {
                program: rounded_program(),
            }],
            &mut Reference,
        )
        .unwrap();
    let first = document.content().clone();
    for (request, name, value) in [("width", "width", 0.15), ("length", "length", 3.)] {
        let before = document.content().clone();
        document
            .apply_commands(
                request,
                vec![Command::SetParameters {
                    values: BTreeMap::from([(name.into(), value)]),
                }],
                &mut Reference,
            )
            .unwrap();
        assert_ne!(before.mesh, document.content().mesh);
        assert!(
            !document.content().outputs["rounded.bevel_faces"]
                .entities
                .is_empty()
        );
    }
    let last = document.content().clone();
    assert_ne!(first.mesh, last.mesh);
    let min_x = last
        .mesh
        .vertices
        .values()
        .map(|point| point[0])
        .fold(f32::INFINITY, f32::min);
    let max_x = last
        .mesh
        .vertices
        .values()
        .map(|point| point[0])
        .fold(f32::NEG_INFINITY, f32::max);
    assert_eq!((min_x, max_x), (-1.5, 1.5));
    let before = document.to_json().unwrap();
    let revision = document.revision();
    assert!(
        document
            .apply_commands(
                "bad-width",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("width".into(), 0.9)])
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(document.revision(), revision);
    assert_eq!(document.content(), &last);
    let mut before_payload =
        serde_json::from_str::<serde_json::Value>(&before).unwrap()["payload"].clone();
    let mut after_payload = serde_json::from_str::<serde_json::Value>(&document.to_json().unwrap())
        .unwrap()["payload"]
        .clone();
    // Failed replay may reserve IDs while preserving all published data and receipts.
    before_payload.as_object_mut().unwrap().remove("next_id");
    after_payload.as_object_mut().unwrap().remove("next_id");
    assert!(
        before_payload == after_payload,
        "failed replay changed published checkpoint data"
    );
    assert_eq!(
        Document::from_json(&document.to_json().unwrap())
            .unwrap()
            .content(),
        &last
    );
    document.undo().unwrap();
    document.redo().unwrap();
    assert_eq!(document.content(), &last);
}
#[test]
fn invalid_segments_and_entity_kind_leave_document_unchanged() {
    let mesh = cube();
    let edge = *mesh.edges.keys().next().unwrap();
    let mut document = Document::new(mesh.clone()).unwrap();
    for segments in [0, 1, 17] {
        let before = document.to_json().unwrap();
        assert!(
            document
                .apply(
                    format!("bad-segments-{segments}"),
                    vec![Operation::RoundedBevel {
                        edges: vec![edge],
                        width: 0.1,
                        segments
                    }],
                    &mut Reference
                )
                .is_err()
        );
        assert_eq!(document.to_json().unwrap(), before);
    }
    document
        .set_selection(
            "face",
            EntityKind::Face,
            vec![mesh.faces.keys().next().unwrap().0],
        )
        .unwrap();
    let before = document.to_json().unwrap();
    assert!(
        document
            .apply_commands(
                "wrong-kind",
                vec![Command::ApplyToSelection {
                    name: "face".into(),
                    operation: SelectionOperation::RoundedBevel {
                        width: 0.1,
                        segments: 4
                    },
                    output_prefix: None
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(document.to_json().unwrap(), before);
    assert!(
        serde_json::from_value::<SelectionOperation>(
            json!({"kind":"connected_bevel","width":0.1,"segments":4})
        )
        .is_err()
    );
}
