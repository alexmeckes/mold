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
fn transformed() -> region_extrude_transform::Params {
    region_extrude_transform::Params {
        offset: [0., 0., 1.],
        scale: [0.75, 0.75],
        twist_degrees: 30.,
        segments: 3,
        pivot: [0., 0., 1.],
        tangent: [1., 0., 0.],
    }
}
fn primitive(p: Primitive) -> PolyMesh {
    evaluate_reference(&plan(&PolyMesh::default(), &Operation::Primitive(p)).unwrap()).unwrap()
}
#[test]
fn selection_preview_replay_history_native_and_late_failure_are_atomic_for_both_extrusions() {
    for boundary in [false, true] {
        let mesh = primitive(if boundary {
            Primitive::Plane { size: [2.; 2] }
        } else {
            Primitive::Box { size: [2.; 3] }
        });
        let (kind, entities, op) = if boundary {
            (
                EntityKind::Edge,
                mesh.edges.keys().map(|id| id.0).collect(),
                SelectionOperation::ExtrudeEdges {
                    offset: [0., 0., 1.],
                    segments: 3,
                },
            )
        } else {
            (
                EntityKind::Face,
                select_normal(&mesh, [0., 0., 1.], 0.999)
                    .unwrap()
                    .iter()
                    .map(|id| id.0)
                    .collect(),
                SelectionOperation::ExtrudeRegionTransform {
                    params: transformed(),
                },
            )
        };
        let mut d = Document::new(mesh).unwrap();
        d.set_selection("source", kind, entities).unwrap();
        let command = Command::ApplyToSelection {
            name: "$source".into(),
            operation: op,
            output_prefix: Some("raised".into()),
        };
        let before = d.content().clone();
        let revision = d.revision();
        let prepared = d
            .prepare_commands("raise", vec![command.clone()], &mut Reference)
            .unwrap();
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        let preview = prepared.preview().clone();
        d.commit(prepared).unwrap();
        assert_eq!(d.content(), &preview);
        assert!(!d.content().outputs["raised.edges.top"].entities.is_empty());
        assert!(
            d.apply_commands("raise", vec![command.clone()], &mut Reference)
                .unwrap()
                .replayed
        );
        let saved = d.to_json().unwrap();
        let loaded = Document::from_json(&saved).unwrap();
        assert_eq!(loaded.content(), d.content());
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &preview);
        d.undo().unwrap();
        let revision = d.revision();
        let invalid = Command::ApplyToSelection {
            name: "$raised.edges.top".into(),
            operation: SelectionOperation::ExtrudeEdges {
                offset: [0., 0., 0.],
                segments: 1,
            },
            output_prefix: None,
        };
        assert!(
            d.apply_commands("late-failure", vec![command, invalid], &mut Reference)
                .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
fn program(boundary: bool) -> Program {
    let source = if boundary {
        json!({"kind":"plane","size":[2,2]})
    } else {
        json!({"kind":"box","size":[2,2,2]})
    };
    let query = if boundary {
        json!({"kind":"edge_bounds","min":[-1,-1,0],"max":[1,1,0],"mode":"contained"})
    } else {
        json!({"kind":"normal","direction":[0,0,1],"min_dot":0.999})
    };
    let target = json!({"source":{"kind":"query","query":query},"entity_kind":if boundary{"edge"}else{"face"},"min_count":if boundary{4}else{1},"max_count":if boundary{4}else{1}});
    let operation = if boundary {
        json!({"kind":"extrude_edges","offset":[0,0,{"parameter":"height"}],"segments":3})
    } else {
        json!({"kind":"extrude_region_transform","params":{"offset":[0,0,{"parameter":"height"}],"scale":[0.75,0.75],"twist_degrees":30,"segments":3,"pivot":[0,0,1],"tangent":[1,0,0]}})
    };
    serde_json::from_value(json!({"version":1,"parameters":{"height":{"value":1,"min":0,"max":2}},"steps":[{"name":"source","action":source},{"name":"raised","action":{"kind":"edit","target":target,"operation":operation}}]})).unwrap()
}
#[test]
fn count_checked_programs_regenerate_and_invalid_parameters_roll_back() {
    for boundary in [false, true] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram {
                program: program(boundary),
            }],
            &mut Reference,
        )
        .unwrap();
        let before = d.content().clone();
        d.apply_commands(
            "resize",
            vec![Command::SetParameters {
                values: BTreeMap::from([("height".into(), 1.5)]),
            }],
            &mut Reference,
        )
        .unwrap();
        assert_ne!(d.content().mesh, before.mesh);
        let updated = d.content().clone();
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "invalid-height",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("height".into(), 0.)])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &updated);
        assert_eq!(d.revision(), revision);
        let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(loaded.content(), &updated);
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &updated);
    }
}
