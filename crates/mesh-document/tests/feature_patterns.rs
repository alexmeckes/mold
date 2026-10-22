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
fn target(normal: [i32; 3]) -> serde_json::Value {
    json!({"source":{"kind":"query","query":{"kind":"normal","direction":normal,"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1})
}
fn program(through: bool) -> Program {
    let feature = if through {
        json!({"kind":"pocket","params":{"anchor":[-3,0,2],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[{"parameter":"width"},2]},"termination":{"kind":"through","exit":target([0,0,-1])},"name":"cuts"}})
    } else {
        json!({"kind":"raised_profile","params":{"anchor":[-3,0,2],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[{"parameter":"width"},2]},"height":{"parameter":"height"},"name":"pads"}})
    };
    serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":1,"min":0.5,"max":3},"height":{"value":0.75,"min":0.1,"max":2},"spacing":{"value":3,"min":0,"max":100}},"steps":[{"name":"body","action":{"kind":"box","size":[12,10,4]}},{"name":"pattern","action":{"kind":"edit","target":target([0,0,1]),"operation":{"kind":"feature_pattern","params":{"feature":feature,"placement":{"kind":"linear","step":[{"parameter":"spacing"},0],"count":3}}}}}]})).unwrap()
}
#[test]
fn parameterized_pad_and_through_cut_patterns_regenerate_and_reopen() {
    for through in [false, true] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram {
                program: program(through),
            }],
            &mut Reference,
        )
        .unwrap();
        let original = d.content().clone();
        d.apply_commands(
            "resize",
            vec![Command::SetParameters {
                values: BTreeMap::from([
                    ("width".into(), 1.5),
                    ("spacing".into(), 3.5),
                    ("height".into(), 1.25),
                ]),
            }],
            &mut Reference,
        )
        .unwrap();
        let updated = d.content().clone();
        assert_ne!(original.mesh, updated.mesh);
        let role = if through { "walls" } else { "cap" };
        assert_eq!(
            updated.outputs[&format!("pattern.instance_0.{role}")]
                .entities
                .len(),
            if through { 4 } else { 1 }
        );
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            &updated
        );
        let rev = d.revision();
        assert!(
            d.apply_commands(
                "invalid-middle",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("spacing".into(), 100.)])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.revision(), rev);
        assert_eq!(d.content(), &updated);
        d.undo().unwrap();
        assert_eq!(d.content(), &original);
        d.redo().unwrap();
        assert_eq!(d.content(), &updated);
    }
}
#[test]
fn later_program_step_consumes_first_instance_role_after_all_instances() {
    let mut p = serde_json::to_value(program(false)).unwrap();
    p["steps"].as_array_mut().unwrap().push(json!({"name":"extend_first","action":{"kind":"edit","target":{"source":{"kind":"output","step":"pattern","role":"instance_0.cap"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"extrude","offset":[0,0,0.25]}}}));
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram {
            program: serde_json::from_value(p).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.resolve_selection("extend_first.cap").unwrap().len(), 1);
    assert_eq!(
        d.resolve_selection("pattern.instance_2.cap").unwrap().len(),
        1
    );
    d.apply_commands(
        "spacing",
        vec![Command::SetParameters {
            values: BTreeMap::from([("spacing".into(), 3.5)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.resolve_selection("extend_first.cap").unwrap().len(), 1);
}
#[test]
fn selection_preview_replay_history_and_middle_failure_are_atomic() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box {
                size: [12., 10., 4.],
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let mut d = Document::new(m.clone()).unwrap();
    d.set_selection("support", EntityKind::Face, vec![face.0])
        .unwrap();
    let params = mesh_model::feature_pattern::Params {
        feature: mesh_model::feature_pattern::Feature::RaisedProfile {
            params: raised_profile::Params {
                anchor: [-3., 0., 2.],
                tangent: [1., 0., 0.],
                profile: mesh_model::ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [1., 2.],
                },
                height: 0.75,
                name: "pads".into(),
            },
        },
        placement: mesh_model::feature_pattern::Placement::Linear {
            step: [3., 0.],
            count: 3,
        },
    };
    let command = |params| Command::ApplyToSelection {
        name: "support".into(),
        operation: SelectionOperation::FeaturePattern { params },
        output_prefix: Some("array".into()),
    };
    let before = d.content().clone();
    let mut bad = params.clone();
    bad.placement = mesh_model::feature_pattern::Placement::Explicit {
        offsets: vec![[0., 0.], [100., 0.], [3., 0.]],
    };
    assert!(
        d.apply_commands("bad", vec![command(bad)], &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    let commands = vec![command(params)];
    let prepared = d
        .prepare_commands("pattern", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    let preview = prepared.preview().clone();
    d.commit(prepared).unwrap();
    assert_eq!(d.content(), &preview);
    assert!(
        d.apply_commands("pattern", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(d.resolve_selection("array.cap").unwrap().len(), 3);
    assert_eq!(
        d.resolve_selection("array.edges.instance_0.cap")
            .unwrap()
            .len(),
        4
    );
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        &preview
    );
    d.undo().unwrap();
    assert_eq!(d.mesh(), &m);
    d.redo().unwrap();
    assert_eq!(d.content(), &preview);
}
