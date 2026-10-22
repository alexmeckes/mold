use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::{Value, json};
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
            &Operation::Primitive(Primitive::Box { size: [8., 6., 2.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn target(direction: [i32; 3]) -> Value {
    json!({"source":{"kind":"query","query":{"kind":"normal","direction":direction,"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1})
}
fn edit(kind: &str, through: bool) -> Value {
    match kind {
        "profile_pocket" => {
            json!({"kind":kind,"params":{"anchor":[0,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[{"parameter":"width"},2]},"termination":if through {json!({"kind":"through","exit":target([0,0,-1])})} else {json!({"kind":"blind","depth":{"parameter":"depth"}})},"name":"service"}})
        }
        "integrated_panel_seat" => {
            json!({"kind":kind,"params":{"anchor":[0,0,1],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[{"parameter":"width"},2]},"exit":target([0,0,-1]),"recess_depth":{"parameter":"depth"},"lip_width":0.3,"gap":0.05,"cover_thickness":0.15,"part_spacing":4,"material":2,"gasket":{"width":0.1,"thickness":0.05,"material":3}}})
        }
        _ => json!({"kind":kind,"distance":0.15,"attribute_policy":"generated_charts"}),
    }
}
fn program(kind: &str, through: bool) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":3,"min":1,"max":9},"depth":{"value":0.5,"min":0.1,"max":3}},"steps":[{"name":"body","action":{"kind":"box","size":[8,6,2]}},{"name":"feature","action":{"kind":"edit","target":target([0,0,1]),"operation":edit(kind,through)}}]})).unwrap()
}
fn selection(kind: &str, bottom: FaceId, through: bool) -> SelectionOperation {
    match kind {
        "profile_pocket" => SelectionOperation::ProfilePocket {
            params: profile_pocket::Params {
                anchor: [0., 0., 1.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [3., 2.],
                },
                termination: if through {
                    profile_pocket::Termination::Through { exit_face: bottom }
                } else {
                    profile_pocket::Termination::Blind { depth: 0.5 }
                },
                name: "service".into(),
            },
        },
        "integrated_panel_seat" => SelectionOperation::IntegratedPanelSeat {
            params: integrated_panel::Params {
                anchor: [0., 0., 1.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [3., 2.],
                },
                exit_face: bottom,
                recess_depth: 0.5,
                lip_width: 0.3,
                gap: 0.05,
                cover_thickness: 0.15,
                part_spacing: 4.,
                material: 2,
                gasket: Some(panel_seat::Gasket {
                    width: 0.1,
                    thickness: 0.05,
                    material: 3,
                }),
            },
        },
        "inset_region" => SelectionOperation::InsetRegion {
            distance: 0.15,
            attribute_policy: RegionAttributePolicy::GeneratedCharts,
        },
        _ => SelectionOperation::ExtrudeRegion {
            distance: 0.15,
            attribute_policy: RegionAttributePolicy::GeneratedCharts,
        },
    }
}
#[test]
fn selection_preview_commit_replay_history_and_native_roundtrip_cover_every_new_contract() {
    for (kind, through) in [
        ("profile_pocket", false),
        ("profile_pocket", true),
        ("integrated_panel_seat", true),
        ("inset_region", false),
        ("extrude_region", false),
    ] {
        let mesh = cube();
        let face = select_normal(&mesh, [0., 0., 1.], 0.999).unwrap()[0];
        let bottom = select_normal(&mesh, [0., 0., -1.], 0.999).unwrap()[0];
        let mut d = Document::new(mesh.clone()).unwrap();
        d.set_selection("entry", EntityKind::Face, vec![face.0])
            .unwrap();
        let commands = vec![Command::ApplyToSelection {
            name: "$entry".into(),
            operation: selection(kind, bottom, through),
            output_prefix: Some("feature".into()),
        }];
        let before = d.content().clone();
        let revision = d.revision();
        let prepared = d
            .prepare_commands("feature", commands.clone(), &mut Reference)
            .unwrap();
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        if !kind.ends_with("region") {
            assert!(
                !prepared.preview().outputs["feature.faces"]
                    .entities
                    .is_empty()
            );
        }
        let candidate = prepared.preview().clone();
        d.commit(prepared).unwrap();
        assert_eq!(d.content(), &candidate);
        assert!(
            d.apply_commands("feature", commands, &mut Reference)
                .unwrap()
                .replayed
        );
        let role = if kind == "profile_pocket" {
            if through { "walls" } else { "floor" }
        } else if kind == "integrated_panel_seat" {
            "cover"
        } else {
            "cap"
        };
        assert!(
            !d.resolve_selection(&format!("$feature.{role}"))
                .unwrap()
                .is_empty()
        );
        let saved = d.to_json().unwrap();
        let loaded = Document::from_json(&saved).unwrap();
        assert_eq!(loaded.content(), &candidate);
        assert!(
            loaded
                .capabilities()
                .contains(&"integrated_pockets_v1".into())
        );
        d.undo().unwrap();
        assert_eq!(d.mesh(), &mesh);
        d.redo().unwrap();
        assert_eq!(d.content(), &candidate);
    }
}
#[test]
fn programs_regenerate_profile_dimensions_and_depth_and_fail_atomically() {
    for (kind, through) in [
        ("profile_pocket", false),
        ("profile_pocket", true),
        ("integrated_panel_seat", true),
    ] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram {
                program: program(kind, through),
            }],
            &mut Reference,
        )
        .unwrap();
        let first = d.content().clone();
        d.apply_commands(
            "resize",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 4.), ("depth".into(), 0.7)]),
            }],
            &mut Reference,
        )
        .unwrap();
        let changed = d.content().clone();
        assert_ne!(first.mesh, changed.mesh);
        let role = if kind == "integrated_panel_seat" {
            "cover"
        } else {
            "walls"
        };
        assert!(
            !changed.outputs[&format!("feature.{role}")]
                .entities
                .is_empty()
        );
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            &changed
        );
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "oversized",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("width".into(), 9.)])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &changed);
        assert_eq!(d.revision(), revision);
        if !through || kind == "integrated_panel_seat" {
            assert!(
                d.apply_commands(
                    "deep",
                    vec![Command::SetParameters {
                        values: BTreeMap::from([("depth".into(), 2.5)])
                    }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(d.content(), &changed);
        }
        d.undo().unwrap();
        assert_eq!(d.content(), &first);
        d.redo().unwrap();
        assert_eq!(d.content(), &changed);
    }
}
#[test]
fn semantic_exit_dependencies_and_cardinality_reject_before_publication() {
    for kind in ["profile_pocket", "integrated_panel_seat"] {
        for mode in 0..3 {
            let mut p = serde_json::to_value(program(kind, true)).unwrap();
            let params = &mut p["steps"][1]["action"]["operation"]["params"];
            let exit = if kind == "profile_pocket" {
                &mut params["termination"]["exit"]
            } else {
                &mut params["exit"]
            };
            match mode {
                0 => {
                    *exit = json!({"source":{"kind":"output","step":"future","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1})
                }
                1 => {
                    *exit = json!({"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1})
                }
                _ => {
                    *exit = json!({"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":1,"max_count":6})
                }
            }
            let p: Program = serde_json::from_value(p).unwrap();
            if mode == 0 {
                assert!(p.validate().is_err());
            }
            let mut d = Document::new(PolyMesh::default()).unwrap();
            let before = d.content().clone();
            let revision = d.revision();
            assert!(
                d.apply_commands(
                    "bad-exit",
                    vec![Command::DefineProgram { program: p }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(d.content(), &before);
            assert_eq!(d.revision(), revision);
        }
    }
}
#[test]
fn multi_command_failure_discards_successful_private_pocket() {
    let mesh = cube();
    let face = select_normal(&mesh, [0., 0., 1.], 0.999).unwrap()[0];
    let bottom = select_normal(&mesh, [0., 0., -1.], 0.999).unwrap()[0];
    let mut d = Document::new(mesh).unwrap();
    d.set_selection("entry", EntityKind::Face, vec![face.0])
        .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "atomic",
            vec![
                Command::ApplyToSelection {
                    name: "entry".into(),
                    operation: selection("profile_pocket", bottom, false),
                    output_prefix: Some("pocket".into())
                },
                Command::ApplyToSelection {
                    name: "missing".into(),
                    operation: selection("inset_region", bottom, false),
                    output_prefix: None
                }
            ],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
