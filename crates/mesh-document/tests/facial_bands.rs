use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
#[path = "../../mesh-model/tests/support/surface_fixture.rs"]
mod support;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn params() -> surface_offset_band::Params {
    let anchors = [(-0.2f32, 0.2f32), (0.3, 0.2), (0.3, 0.5), (-0.2, 0.5)];
    let anchor = |(x, y): (f32, f32)| {
        if x < 0. {
            (FaceId(5), [-x, 1. + x - y, y])
        } else {
            let x = x / 2f32.sqrt();
            (FaceId(6), [1. - x - y, x, y])
        }
    };
    surface_offset_band::Params {
        curve: surface_trace::Params {
            spans: (0..4)
                .map(|i| {
                    let (a, wa) = anchor(anchors[i]);
                    let (b, wb) = anchor(anchors[(i + 1) % 4]);
                    surface_trace::Span {
                        route: if a == b { vec![a] } else { vec![a, b] },
                        start: wa,
                        end: wb,
                    }
                })
                .collect(),
            closed: true,
            mark_seam: false,
        },
        distances: vec![-0.04, 0.04],
        miter_limit: 2.,
        mark_seam: true,
    }
}
fn material_target(material: u32) -> Value {
    json!({"source":{"kind":"query","query":{"kind":"material","material":material}},"entity_kind":"face","min_count":1,"max_count":1})
}
fn program() -> Program {
    let mut controls = serde_json::to_value(params()).unwrap();
    for span in controls["curve"]["spans"].as_array_mut().unwrap() {
        for route in span["route"].as_array_mut().unwrap() {
            *route = material_target(route.as_u64().unwrap() as u32);
        }
    }
    controls["distances"] = json!([{"parameter":"width","scale":-1},{"parameter":"width"}]);
    serde_json::from_value(json!({
        "version":1,"parameters":{"width":{"value":0.04,"min":0.02,"max":0.4}},
        "steps":[{"name":"eyelid","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.6}},"entity_kind":"face","min_count":2,"max_count":2},"operation":{"kind":"surface_offset_band","params":controls}}}]
    })).unwrap()
}
#[test]
fn count_checked_band_program_preview_replay_regeneration_native_and_rollback() {
    let mut d = Document::new(support::fixture(false)).unwrap();
    let before = d.content().clone();
    let commands = vec![Command::DefineProgram { program: program() }];
    let prepared = d
        .prepare_commands("eyelid", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert!(
        !prepared.preview().outputs["eyelid.band"]
            .entities
            .is_empty()
    );
    d.commit(prepared).unwrap();
    let receipt = d
        .apply_commands("eyelid", commands, &mut Reference)
        .unwrap();
    assert!(receipt.replayed);
    assert_eq!(d.content().outputs["eyelid.edges.loop_0"].entities.len(), 6);
    assert_eq!(d.content().outputs["eyelid.edges.loop_1"].entities.len(), 6);
    let old = d.content().clone();
    let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    let commands = vec![Command::SetParameters {
        values: BTreeMap::from([("width".into(), 0.05)]),
    }];
    d.apply_commands("wider", commands.clone(), &mut Reference)
        .unwrap();
    reopened
        .apply_commands("wider", commands, &mut Reference)
        .unwrap();
    assert_eq!(d.content(), reopened.content());
    assert_ne!(
        d.content().outputs["eyelid.edges.loops"],
        old.outputs["eyelid.edges.loops"]
    );
    for (&v, p) in &before.mesh.vertices {
        assert_eq!(&d.mesh().vertices[&v], p);
    }
    let current = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "too-wide",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 0.3)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &current);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &old);
    d.redo().unwrap();
    assert_eq!(d.content(), &current);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        &current
    );
}
#[test]
fn named_corridors_and_band_continuation_survive_native_recovery() {
    let mut d = Document::new(support::fixture(false)).unwrap();
    d.apply_commands(
        "select",
        vec![
            Command::SetSelection {
                name: "patch".into(),
                selection: Selection::faces([FaceId(5), FaceId(6)]),
            },
            Command::SetSelection {
                name: "left".into(),
                selection: Selection::faces([FaceId(5)]),
            },
            Command::SetSelection {
                name: "right".into(),
                selection: Selection::faces([FaceId(6)]),
            },
        ],
        &mut Reference,
    )
    .unwrap();
    let p = params();
    let params = program_facial::SelectionBand {
        curve: program_anatomy::SelectionTrace {
            spans: p
                .curve
                .spans
                .iter()
                .map(|s| program_anatomy::Span {
                    route: s
                        .route
                        .iter()
                        .map(|f| {
                            if *f == FaceId(5) {
                                "left".into()
                            } else {
                                "right".into()
                            }
                        })
                        .collect(),
                    start: s.start,
                    end: s.end,
                })
                .collect(),
            closed: true,
            mark_seam: false,
        },
        distances: p.distances,
        miter_limit: p.miter_limit,
        mark_seam: true,
    };
    let before = d.content().clone();
    let commands = vec![Command::ApplyToSelection {
        name: "patch".into(),
        operation: SelectionOperation::SurfaceOffsetBand {
            params: params.clone(),
        },
        output_prefix: Some("lip".into()),
    }];
    let preview = d
        .prepare_commands("lip", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    d.commit(preview).unwrap();
    assert!(
        d.apply_commands("lip", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    let continuation = vec![Command::ApplyToSelection {
        name: "$lip.band".into(),
        operation: SelectionOperation::SetMaterial { material: 21 },
        output_prefix: Some("finished".into()),
    }];
    d.apply_commands("finish", continuation.clone(), &mut Reference)
        .unwrap();
    reopened
        .apply_commands("finish", continuation, &mut Reference)
        .unwrap();
    assert_eq!(d.content(), reopened.content());
    assert!(d.content().outputs["lip.band"].entities.iter().all(|e| {
        if let EntityRef::Face(f) = e {
            d.mesh().faces[f].material == 21
        } else {
            false
        }
    }));
    d.undo().unwrap();
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    let mut bad = params;
    bad.curve.spans[0].route = vec!["patch".into()];
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "ambiguous-route",
            vec![Command::ApplyToSelection {
                name: "patch".into(),
                operation: SelectionOperation::SurfaceOffsetBand { params: bad },
                output_prefix: None
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
#[test]
fn program_corridor_entries_require_exact_single_face_targets() {
    let mut p = serde_json::to_value(program()).unwrap();
    p["steps"][0]["action"]["operation"]["params"]["curve"]["spans"][0]["route"][0]["max_count"] =
        json!(2);
    assert!(
        serde_json::from_value::<Program>(p)
            .unwrap()
            .validate()
            .is_err()
    );
    let mut p = serde_json::to_value(program()).unwrap();
    p["steps"][0]["action"]["operation"]["params"]["curve"]["spans"][0]["route"][0]["source"] =
        json!({"kind":"output","step":"future","role":"faces"});
    assert!(
        serde_json::from_value::<Program>(p)
            .unwrap()
            .validate()
            .is_err()
    );
    let schema = schema::describe_operation("surface_offset_band").unwrap();
    assert!(schema["schemas"]["operation"].is_object());
    assert!(schema["schemas"]["selection_operation"].is_object());
    let _: Operation = serde_json::from_value(schema["contract"]["example"].clone()).unwrap();
}
