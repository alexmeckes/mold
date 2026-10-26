//! Reference execution exercises regeneration and transactional/native recovery.
use mesh_document::{Command, Document, Executor};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::json;
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-only-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
#[test]
fn planar_offset_program_regeneration_roles_failure_and_native_recovery() {
    for kind in ["profile_offset_joined", "profile_offset_band"] {
        let params = if kind == "profile_offset_joined" {
            json!({"distance":{"parameter":"d"},"join":{"kind":"miter","limit":4.0}})
        } else {
            json!({"inner_distance":0.0,"outer_distance":{"parameter":"d"},"join":{"kind":"miter","limit":4.0}})
        };
        let program = serde_json::from_value(json!({"version":1,
            "parameters":{"d":{"value":0.125,"min":-1.0,"max":1.0}},
            "steps":[
                {"name":"source","action":{"kind":"profile","outer":{"kind":"polygon","points":[[0,0],[6,0],[6,2],[2,2],[2,6],[0,6]]},"holes":[]}},
                {"name":"offset","action":{"kind":"edit","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":kind,"params":params}}}
            ]})).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        assert_eq!(d.resolve_faces("offset.component_0").unwrap().len(), 1);
        let first = d.mesh().clone();
        d.apply_commands(
            "change",
            vec![Command::SetParameters {
                values: BTreeMap::from([("d".into(), 0.25)]),
            }],
            &mut Reference,
        )
        .unwrap();
        assert_ne!(d.mesh(), &first);
        let second = d.mesh().clone();
        d.undo().unwrap();
        assert_eq!(d.mesh(), &first);
        d.redo().unwrap();
        assert_eq!(d.mesh(), &second);
        let saved = d.to_json().unwrap();
        assert_eq!(Document::from_json(&saved).unwrap().mesh(), &second);
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("d".into(), 2.0)])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.revision(), revision);
        assert_eq!(d.mesh(), &second);
    }
}

// Preparation reserves planned IDs even when a later operation rejects. All
// published content, revisions, history and successful-request receipts stay exact.
fn assert_failed_preparation_is_atomic(before: &str, d: &Document) {
    let mut before: serde_json::Value = serde_json::from_str(before).unwrap();
    let mut after: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    let before_id = before["payload"]["next_id"].as_u64().unwrap();
    let after_id = after["payload"]["next_id"].as_u64().unwrap();
    assert!(after_id >= before_id);
    before["payload"].as_object_mut().unwrap().remove("next_id");
    after["payload"].as_object_mut().unwrap().remove("next_id");
    assert_eq!(after["payload"], before["payload"]);
}

fn assert_empty_offset_outputs(d: &Document) {
    for role in ["offset.faces", "offset.components"] {
        assert!(d.content().outputs[role].entities.is_empty());
        assert!(
            d.resolve_faces(role)
                .unwrap_err()
                .to_string()
                .contains("selection is empty")
        );
    }
}

fn event_program(distance: f64) -> mesh_document::program::Program {
    serde_json::from_value(json!({"version":1,
        "parameters":{"d":{"value":distance,"min":-3.0,"max":0.0}},
        "steps":[
            {"name":"source","action":{"kind":"profile","outer":{"kind":"polygon","points":[[0,0],[4,0],[4,4],[0,4]]},"holes":[]}},
            {"name":"offset","action":{"kind":"edit","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"profile_offset_joined","params":{"distance":{"parameter":"d"},"join":{"kind":"miter","limit":4.0}}}}}
        ]})).unwrap()
}

#[test]
fn authored_f64_event_parameter_rejects_tiny_survivor_and_recovers_exact_disappearance() {
    let near = -f64::from_bits(2.0_f64.to_bits() - 1);
    assert_ne!(near, -2.0);
    assert_eq!(near as f32, -2.0);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.to_json().unwrap();
    assert!(
        d.apply_commands(
            "near",
            vec![Command::DefineProgram {
                program: event_program(near)
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_failed_preparation_is_atomic(&before, &d);
    d.apply_commands(
        "exact",
        vec![Command::DefineProgram {
            program: event_program(-2.0),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(d.mesh().faces.is_empty());
    assert_empty_offset_outputs(&d);
    let saved = d.to_json().unwrap();
    assert_eq!(
        Document::from_json(&saved).unwrap().to_json().unwrap(),
        saved
    );
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "near_parameter",
            vec![Command::SetParameters {
                values: BTreeMap::from([("d".into(), near)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), revision);
    assert_failed_preparation_is_atomic(&saved, &d);
}

#[test]
fn authored_f64_event_distance_survives_direct_and_selection_wrappers() {
    use mesh_document::{Selection, SelectionOperation};
    use mesh_model::{
        Operation, Primitive, Profile, ProfileOffsetJoin, ProfileOffsetJoinedParams, ProfileShape,
    };
    let near = -f64::from_bits(2.0_f64.to_bits() - 1);
    for selected in [false, true] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply(
            "square",
            vec![Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon {
                        points: vec![[0., 0.], [4., 0.], [4., 4.], [0., 4.]],
                    },
                    holes: vec![],
                },
            })],
            &mut Reference,
        )
        .unwrap();
        let face = *d.mesh().faces.keys().next().unwrap();
        d.apply_commands(
            "name",
            vec![Command::SetSelection {
                name: "square".into(),
                selection: Selection::faces([face]),
            }],
            &mut Reference,
        )
        .unwrap();
        let make_command = |distance| {
            let params = ProfileOffsetJoinedParams {
                distance,
                join: ProfileOffsetJoin::Miter { limit: 4.0 },
            };
            if selected {
                Command::ApplyToSelection {
                    name: "$square".into(),
                    operation: SelectionOperation::ProfileOffsetJoined { params },
                    output_prefix: Some("offset".into()),
                }
            } else {
                Command::Operation {
                    operation: Operation::ProfileOffsetJoined { face, params },
                    output_prefix: Some("offset".into()),
                }
            }
        };
        let before = d.to_json().unwrap();
        assert!(
            d.apply_commands("near", vec![make_command(near)], &mut Reference)
                .is_err(),
            "selection wrapper: {selected}"
        );
        assert_failed_preparation_is_atomic(&before, &d);
        d.apply_commands("exact", vec![make_command(-2.0)], &mut Reference)
            .unwrap();
        assert!(d.mesh().faces.is_empty());
        assert_empty_offset_outputs(&d);
        let saved = d.to_json().unwrap();
        assert_eq!(
            Document::from_json(&saved).unwrap().to_json().unwrap(),
            saved
        );
    }
}
