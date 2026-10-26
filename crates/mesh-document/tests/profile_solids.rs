//! Reference regeneration, transaction previews, replay and native recovery.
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
fn profile_solids_regenerate_preview_replay_and_recover() {
    for kind in [
        "profile_extrude_draft",
        "profile_extrude_stepped",
        "profile_hollow",
    ] {
        let params = match kind {
            "profile_extrude_draft" => json!({"height":{"parameter":"h"},"top_offset":0.125}),
            "profile_extrude_stepped" => {
                json!({"stations":[{"height":0,"offset":0},{"height":{"parameter":"h"},"offset":0.125}]})
            }
            _ => {
                json!({"wall":0.125,"floor":0.25,"stations":[{"height":0,"offset":0},{"height":{"parameter":"h"},"offset":0.125}]})
            }
        };
        let program = serde_json::from_value(json!({"version":1,
            "parameters":{"h":{"value":2.0,"min":-1.0,"max":4.0}},
            "steps":[
                {"name":"source","action":{"kind":"profile","outer":{"kind":"polygon","points":[[0,0],[6,0],[6,2],[2,2],[2,6],[0,6]]},"holes":[]}},
                {"name":"solid","action":{"kind":"edit","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":kind,"params":params}}}
            ]})).unwrap();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let commands = vec![Command::DefineProgram { program }];
        let preview = d
            .prepare_commands("define", commands.clone(), &mut Reference)
            .unwrap();
        assert!(d.mesh().faces.is_empty());
        assert!(!preview.preview().mesh.faces.is_empty());
        d.commit(preview).unwrap();
        assert!(!d.resolve_faces("solid.faces").unwrap().is_empty());
        assert!(!d.resolve_faces("solid.outer_walls").unwrap().is_empty());
        let first = d.mesh().clone();
        let replay = d
            .prepare_commands("define", commands, &mut Reference)
            .unwrap();
        assert!(replay.replayed());
        d.commit(replay).unwrap();
        assert_eq!(d.mesh(), &first);
        d.apply_commands(
            "change",
            vec![Command::SetParameters {
                values: BTreeMap::from([("h".into(), 3.0)]),
            }],
            &mut Reference,
        )
        .unwrap();
        let second = d.mesh().clone();
        assert_ne!(first, second);
        d.undo().unwrap();
        assert_eq!(d.mesh(), &first);
        d.redo().unwrap();
        assert_eq!(d.mesh(), &second);
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("h".into(), -0.5)])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.revision(), revision);
        assert_eq!(d.mesh(), &second);
        assert_eq!(
            Document::from_json(&d.to_json().unwrap()).unwrap().mesh(),
            &second
        );
    }
}

fn square() -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let operation = serde_json::from_value(json!({"kind":"primitive","parameters":{"kind":"profile","profile":{"outer":{"kind":"polygon","points":[[0,0],[4,0],[4,4],[0,4]]},"holes":[]}}})).unwrap();
    d.apply("source", vec![operation], &mut Reference).unwrap();
    d
}

#[test]
fn direct_and_selection_keep_authored_near_collapse_offsets() {
    use mesh_document::{Selection, SelectionOperation};
    use mesh_model::{
        Operation, ProfileExtrudeDraftParams, ProfileExtrudeSteppedParams, ProfileHollowParams,
        ProfileStation,
    };
    for kind in [
        "profile_extrude_draft",
        "profile_extrude_stepped",
        "profile_hollow",
    ] {
        for selected in [false, true] {
            let mut d = square();
            let face = *d.mesh().faces.keys().next().unwrap();
            d.apply_commands(
                "name",
                vec![Command::SetSelection {
                    name: "source".into(),
                    selection: Selection::faces([face]),
                }],
                &mut Reference,
            )
            .unwrap();
            let make = |offset| {
                let draft = ProfileExtrudeDraftParams {
                    height: 2.,
                    top_offset: offset,
                };
                let stations = vec![
                    ProfileStation {
                        height: 0.,
                        offset: 0.,
                    },
                    ProfileStation { height: 2., offset },
                ];
                let stepped = ProfileExtrudeSteppedParams {
                    stations: stations.clone(),
                };
                let hollow = ProfileHollowParams {
                    wall: 0.125,
                    floor: 0.25,
                    stations,
                };
                if selected {
                    let operation = match kind {
                        "profile_extrude_draft" => {
                            SelectionOperation::ProfileExtrudeDraft { params: draft }
                        }
                        "profile_extrude_stepped" => {
                            SelectionOperation::ProfileExtrudeStepped { params: stepped }
                        }
                        _ => SelectionOperation::ProfileHollow { params: hollow },
                    };
                    Command::ApplyToSelection {
                        name: "$source".into(),
                        operation,
                        output_prefix: Some("solid".into()),
                    }
                } else {
                    let operation = match kind {
                        "profile_extrude_draft" => Operation::ProfileExtrudeDraft {
                            face,
                            params: draft,
                        },
                        "profile_extrude_stepped" => Operation::ProfileExtrudeStepped {
                            face,
                            params: stepped,
                        },
                        _ => Operation::ProfileHollow {
                            face,
                            params: hollow,
                        },
                    };
                    Command::Operation {
                        operation,
                        output_prefix: Some("solid".into()),
                    }
                }
            };
            // For hollow the cavity collapses before the outer profile.
            let boundary = if kind == "profile_hollow" {
                1.875_f64
            } else {
                2.0_f64
            };
            let near = -f64::from_bits(boundary.to_bits() - 1);
            let before = d.mesh().clone();
            let revision = d.revision();
            assert!(
                d.apply_commands("sliver", vec![make(near)], &mut Reference)
                    .is_err(),
                "{kind} selected={selected}"
            );
            assert_eq!(d.mesh(), &before);
            assert_eq!(d.revision(), revision);
            d.apply_commands("valid", vec![make(-1.5)], &mut Reference)
                .unwrap();
            assert!(!d.resolve_faces("solid.outer_walls").unwrap().is_empty());
        }
    }
}

#[test]
fn program_rejects_unrepresentable_sliver_but_accepts_valid_nearby_offset() {
    let near = -f64::from_bits(2.0_f64.to_bits() - 1);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let program = |offset| {
        serde_json::from_value(json!({"version":1,"parameters":{"o":{"value":offset,"min":-2.,"max":0.}},"steps":[
        {"name":"source","action":{"kind":"profile","outer":{"kind":"polygon","points":[[0,0],[4,0],[4,4],[0,4]]},"holes":[]}},
        {"name":"solid","action":{"kind":"edit","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"profile_extrude_draft","params":{"height":2.,"top_offset":{"parameter":"o"}}}}}
    ]})).unwrap()
    };
    let before = d.mesh().clone();
    assert!(
        d.apply_commands(
            "sliver",
            vec![Command::DefineProgram {
                program: program(near)
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.mesh(), &before);
    d.apply_commands(
        "valid",
        vec![Command::DefineProgram {
            program: program(-1.5),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.resolve_faces("solid.top").unwrap().len(), 1);
}
