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
        evaluate_reference(plan).map_err(|e| e.to_string())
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
fn individual_selection_preview_replay_native_history_and_late_failure_are_atomic() {
    for inset in [true, false] {
        let mesh = cube();
        let faces = select_normal(&mesh, [0., 0., 1.], 0.999).unwrap();
        let mut doc = Document::new(mesh).unwrap();
        doc.set_selection(
            "top",
            EntityKind::Face,
            faces.iter().map(|id| id.0).collect(),
        )
        .unwrap();
        let command = Command::ApplyToSelection {
            name: "$top".into(),
            operation: if inset {
                SelectionOperation::InsetFacesIndividual { distance: 0.25 }
            } else {
                SelectionOperation::ExtrudeFacesIndividual {
                    distance: 0.5,
                    scale: 0.75,
                }
            },
            output_prefix: Some("panels".into()),
        };
        let before = doc.content().clone();
        let revision = doc.revision();
        let prepared = doc
            .prepare_commands("panels", vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), revision);
        let preview = prepared.preview().clone();
        doc.commit(prepared).unwrap();
        assert_eq!(doc.content(), &preview);
        assert_eq!(doc.content().outputs["panels.cap"].entities.len(), 1);
        assert_eq!(
            doc.content().outputs["panels.source_0.cap"].entities,
            doc.content().outputs["panels.cap"].entities
        );
        assert!(
            doc.apply_commands("panels", vec![command.clone()], &mut Reference)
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
            name: "$panels.cap".into(),
            operation: SelectionOperation::ExtrudeFacesIndividual {
                distance: 0.,
                scale: 1.,
            },
            output_prefix: None,
        };
        assert!(
            doc.apply_commands("late-error", vec![command, invalid], &mut Reference)
                .is_err()
        );
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), revision);
    }
}
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"inset":{"value":0.25,"min":0,"max":1},"height":{"value":0.5,"min":-4,"max":2},"scale":{"value":1,"min":0,"max":2}},"steps":[
        {"name":"body","action":{"kind":"box","size":[2,2,2]}},
        {"name":"panels","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"inset_faces_individual","distance":{"parameter":"inset"}}}},
        {"name":"raised","action":{"kind":"edit","target":{"source":{"kind":"output","step":"panels","role":"cap"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"extrude_faces_individual","distance":{"parameter":"height"},"scale":{"parameter":"scale"}}}}
    ]})).unwrap()
}
#[test]
fn semantic_individual_program_regenerates_parameters_and_rejects_collision_atomically() {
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
            values: BTreeMap::from([
                ("height".into(), 0.75),
                ("scale".into(), 0.75),
                ("inset".into(), 0.125),
            ]),
        }],
        &mut Reference,
    )
    .unwrap();
    let updated = doc.content().clone();
    assert_ne!(before.mesh, updated.mesh);
    for (name, value) in [("height", -3.), ("scale", 0.), ("inset", 1.)] {
        let revision = doc.revision();
        assert!(
            doc.apply_commands(
                format!("bad-{name}"),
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
