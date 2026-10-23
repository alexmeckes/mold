use mesh_document::{program::Program, *};
use mesh_model::{irregular_quad_fill::IrregularQuadFillPatch, queries::Query, *};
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
fn base() -> PolyMesh {
    let inner = [
        [0., 0., 0.],
        [1., -0.3, 0.],
        [2., 0., 0.],
        [2.2, 1., 0.],
        [1.3, 2., 0.],
        [0., 1.2, 0.],
    ];
    let mut text = String::new();
    for p in inner.iter().copied().chain(
        inner
            .iter()
            .map(|p| [1. + (p[0] - 1.) * 1.6, 0.8 + (p[1] - 0.8) * 1.6, 0.]),
    ) {
        text.push_str(&format!("v {} {} {}\n", p[0], p[1], p[2]));
    }
    for i in 0..6 {
        let j = (i + 1) % 6;
        text.push_str(&format!("f {} {} {} {}\n", i + 1, i + 7, j + 7, j + 1));
    }
    obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn patch() -> IrregularQuadFillPatch {
    serde_json::from_value(json!({"boundary_anchor":[0,0,0],"anchor_tolerance":0.0001,"projection_normal":[0,0,1],"interior_points":[[1,0.8,0]],"topology":{"kind":"authored","quads":[[6,0,1,2],[6,2,3,4],[6,4,5,0]]},"material":7})).unwrap()
}
fn query() -> Query {
    serde_json::from_value(json!({"kind":"edge_bounds","min":[-0.001,-0.301,0],"max":[2.201,2.001,0],"mode":"contained"})).unwrap()
}
#[test]
fn selection_preview_replay_native_history_and_failed_candidate_are_atomic() {
    let mut d = Document::new(base()).unwrap();
    let edges = mesh_model::queries::evaluate(d.mesh(), &query())
        .unwrap()
        .edges;
    assert_eq!(edges.len(), 6);
    d.apply_commands(
        "select",
        vec![Command::SetSelection {
            name: "gap".into(),
            selection: Selection {
                entities: edges.into_iter().map(EntityRef::Edge).collect(),
            },
        }],
        &mut Reference,
    )
    .unwrap();
    let commands = vec![Command::ApplyToSelection {
        name: "gap".into(),
        operation: SelectionOperation::IrregularQuadFill {
            params: Box::new(patch()),
        },
        output_prefix: Some("cheek".into()),
    }];
    let before = d.content().clone();
    let preview = d
        .prepare_commands("fill", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(preview.preview().mesh.faces.len(), 9);
    d.commit(preview).unwrap();
    assert_eq!(d.content().outputs["cheek.fill"].entities.len(), 3);
    assert_eq!(
        d.content().outputs["cheek.vertices.poles_3"].entities.len(),
        1
    );
    assert_eq!(
        d.content().outputs["cheek.edges.interior"].entities.len(),
        3
    );
    assert!(
        d.apply_commands("fill", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let after = d.content().clone();
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &after);
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    let mut p = patch();
    p.interior_points[0] = [4., 4., 0.];
    let revision = d.revision();
    assert!(
        d.prepare_commands(
            "bad",
            vec![Command::ApplyToSelection {
                name: "gap".into(),
                operation: SelectionOperation::IrregularQuadFill {
                    params: Box::new(p)
                },
                output_prefix: Some("bad".into())
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    // Applied geometry survives a new history branch after undo, including its
    // native capability receipt, even when the current content omits the fill.
    d.undo().unwrap();
    d.apply_commands(
        "branch",
        vec![Command::SetSelection {
            name: "empty".into(),
            selection: Selection::faces([]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
}
fn program() -> Program {
    let mut p = serde_json::to_value(patch()).unwrap();
    p["interior_points"][0][0] = json!({"parameter":"center_x"});
    serde_json::from_value(json!({"version":1,"parameters":{"center_x":{"value":1,"min":0,"max":5}},"steps":[
        {"name":"fill","action":{"kind":"edit","target":{"source":{"kind":"query","query":query()},"entity_kind":"edge","min_count":6,"max_count":6},"operation":{"kind":"irregular_quad_fill","params":p}}},
        {"name":"shade","action":{"kind":"edit","target":{"source":{"kind":"output","step":"fill","role":"fill"},"entity_kind":"face","min_count":3,"max_count":3},"operation":{"kind":"set_face_shading","shading":"smooth"}}}
    ]})).unwrap()
}
#[test]
fn countchecked_semantic_program_regenerates_controls_and_native_replay() {
    let mut d = Document::new(base()).unwrap();
    let commands = vec![Command::DefineProgram { program: program() }];
    d.apply_commands("program", commands.clone(), &mut Reference)
        .unwrap();
    assert!(
        d.apply_commands("program", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(
        d.content().outputs["fill.vertices.poles_3"].entities.len(),
        1
    );
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    let update = vec![Command::SetParameters {
        values: BTreeMap::from([("center_x".into(), 1.1)]),
    }];
    d.apply_commands("wider", update.clone(), &mut Reference)
        .unwrap();
    loaded
        .apply_commands("wider", update, &mut Reference)
        .unwrap();
    assert_eq!(loaded.content(), d.content());
    assert!(d.mesh().vertices.values().any(|p| *p == [1.1, 0.8, 0.]));
    let current = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "fold",
            vec![Command::SetParameters {
                values: BTreeMap::from([("center_x".into(), 4.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &current);
    assert_eq!(d.revision(), revision);
    let mut wrong = program();
    if let program::Action::Edit { target, .. } = &mut wrong.steps[0].action {
        target.entity_kind = EntityKind::Face;
    }
    assert!(wrong.validate().is_err());
    let mut wrong = program();
    if let program::Action::Edit { target, .. } = &mut wrong.steps[0].action {
        target.min_count = 7;
        target.max_count = 7;
    }
    let mut fresh = Document::new(base()).unwrap();
    assert!(
        fresh
            .apply_commands(
                "wrong_count",
                vec![Command::DefineProgram { program: wrong }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(fresh.mesh(), &base());
}
