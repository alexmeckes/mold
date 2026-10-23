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
fn fixture() -> Program {
    let r: Value = include_str!("../../../docs/examples/anatomy-modeling.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["command"] == "apply")
        .unwrap();
    serde_json::from_value(r["commands"][0]["program"].clone()).unwrap()
}
#[test]
fn arap_program_replay_regeneration_native_and_failed_edit_are_atomic() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program: fixture() }];
    let preview = d
        .prepare_commands("bend", commands.clone(), &mut Reference)
        .unwrap();
    assert!(d.mesh().vertices.is_empty());
    assert_eq!(preview.preview().mesh.faces.len(), 2);
    d.commit(preview).unwrap();
    assert_eq!(
        d.content().outputs["bend.vertices.handles"].entities.len(),
        1
    );
    assert!(
        d.apply_commands("bend", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let old = d.content().clone();
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    let update = vec![Command::SetParameters {
        values: BTreeMap::from([("bend".into(), 0.2)]),
    }];
    d.apply_commands("larger", update.clone(), &mut Reference)
        .unwrap();
    loaded
        .apply_commands("larger", update, &mut Reference)
        .unwrap();
    assert_eq!(d.content(), loaded.content());
    assert!(d.mesh().vertices.values().any(|p| *p == [1., 1., 0.2]));
    for p in d.mesh().vertices.values().filter(|p| p[1] == -1.) {
        assert_eq!(p[2], 0.);
    }
    let current = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: BTreeMap::from([("bend".into(), 1.)])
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
}
fn square() -> PolyMesh {
    obj::import_obj(
        "v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\nf 1 2 3\nf 1 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh
}
#[test]
fn traced_selection_preserves_order_seams_recovery_and_native_continuation() {
    let mut d = Document::new(square()).unwrap();
    let ids: Vec<_> = d.mesh().faces.keys().copied().collect();
    d.apply_commands(
        "select",
        vec![
            Command::SetSelection {
                name: "faces".into(),
                selection: Selection::faces(ids.clone()),
            },
            Command::SetSelection {
                name: "a".into(),
                selection: Selection::faces([ids[0]]),
            },
            Command::SetSelection {
                name: "b".into(),
                selection: Selection::faces([ids[1]]),
            },
        ],
        &mut Reference,
    )
    .unwrap();
    let params = program_anatomy::SelectionTrace {
        spans: vec![program_anatomy::Span {
            route: vec!["a".into(), "b".into()],
            start: [0.5, 0.5, 0.],
            end: [0., 0.5, 0.5],
        }],
        closed: false,
        mark_seam: true,
    };
    let op = SelectionOperation::SurfaceTrace {
        params: params.clone(),
    };
    let commands = vec![Command::ApplyToSelection {
        name: "faces".into(),
        operation: op,
        output_prefix: Some("cut".into()),
    }];
    let before = d.content().clone();
    let prepared = d
        .prepare_commands("cut", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(prepared.preview().mesh.vertices.len(), 7);
    d.commit(prepared).unwrap();
    assert_eq!(d.content().outputs["cut.edges.cut"].entities.len(), 2);
    for e in &d.content().outputs["cut.edges.cut"].entities {
        if let EntityRef::Edge(e) = e {
            assert!(d.mesh().edges[e].seam);
        } else {
            panic!("wrong output entity")
        }
    }
    assert!(
        d.apply_commands("cut", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(d.content(), loaded.content());
    let after = d.content().clone();
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    let mut wrong = params;
    wrong.spans[0].route.reverse();
    assert!(
        d.apply_commands(
            "wrong",
            vec![Command::ApplyToSelection {
                name: "faces".into(),
                operation: SelectionOperation::SurfaceTrace { params: wrong },
                output_prefix: None
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
}
#[test]
fn semantic_targets_and_new_catalogue_are_strict() {
    let mut p = fixture();
    p.validate().unwrap();
    if let program::Action::Edit {
        operation: program::Edit::ArapDeform { handles, .. },
        ..
    } = &mut p.steps[2].action
    {
        handles[0].target.entity_kind = EntityKind::Face;
    } else {
        panic!()
    }
    assert!(p.validate().is_err());
    let mut p = fixture();
    if let program::Action::Edit {
        operation: program::Edit::ArapDeform { handles, .. },
        ..
    } = &mut p.steps[2].action
    {
        handles[0].target.source = program::Source::Output {
            step: "future".into(),
            role: "vertices".into(),
        };
    }
    assert!(p.validate().is_err());
    for name in [
        "surface_trace",
        "curve_sculpt",
        "arap_deform",
        "quad_junction",
    ] {
        let schema = schema::describe_operation(name).unwrap();
        assert!(schema["schemas"]["selection_operation"].is_object());
        assert_eq!(
            schema["contract"]["native_capability"],
            "anatomy_modeling_tools_v1"
        );
        let mut op = schema["contract"]["example"].clone();
        let _: Operation = serde_json::from_value(op.clone()).unwrap();
        op["parameters"]["unexpected"] = json!(true);
        assert!(serde_json::from_value::<Operation>(op).is_err());
    }
    let p = fixture();
    let mut v = serde_json::to_value(p).unwrap();
    v["steps"][2]["action"]["operation"] = json!({"kind":"surface_trace","params":{"spans":[{"route":[{"source":{"kind":"output","step":"triangles","role":"faces"},"entity_kind":"face","min_count":1,"max_count":2}],"start":[0.5,0.5,0.],"end":[0.,0.5,0.5]}],"closed":false,"mark_seam":true}});
    // The primary target is also a vertex target: neither it nor a multi-face
    // route entry can silently stand in for an ordered triangle corridor.
    assert!(
        serde_json::from_value::<Program>(v)
            .unwrap()
            .validate()
            .is_err()
    );
}

#[test]
fn solved_junction_program_regenerates_replays_and_rejects_atomically() {
    let request: Value = include_str!("../../../docs/examples/solved-quad-junction.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["command"] == "apply")
        .unwrap();
    let program: Program =
        serde_json::from_value(request["commands"][0]["program"].clone()).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram {
        program: program.clone(),
    }];
    d.apply_commands("solve", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(
        d.content().outputs["junction.vertices.poles_3"]
            .entities
            .len(),
        2
    );
    assert!(
        d.apply_commands("solve", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    loaded
        .apply_commands(
            "tighten",
            vec![Command::SetParameters {
                values: BTreeMap::from([("residual".into(), 1e-6)]),
            }],
            &mut Reference,
        )
        .unwrap();
    let old = loaded.content().clone();
    let mut bad = serde_json::to_value(program).unwrap();
    bad["steps"][2]["action"]["operation"]["params"]["iterations"] = json!(1);
    assert!(
        loaded
            .apply_commands(
                "bad",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(bad).unwrap()
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(*loaded.content(), old);
}
