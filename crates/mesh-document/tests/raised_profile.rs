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
fn target() -> serde_json::Value {
    json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1})
}
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":2,"min":1,"max":9},"height":{"value":1,"min":0.1,"max":3}},"steps":[{"name":"body","action":{"kind":"box","size":[8,6,4]}},{"name":"pad","action":{"kind":"edit","target":target(),"operation":{"kind":"raised_profile","params":{"anchor":[0,0,2],"tangent":[1,0,0],"profile":{"kind":"rectangle","center":[0,0],"size":[{"parameter":"width"},2]},"height":{"parameter":"height"},"name":"pad"}}}}]})).unwrap()
}
#[test]
fn program_regenerates_dimensions_and_height_persists_and_rejects_count_and_geometry_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: program() }],
        &mut Reference,
    )
    .unwrap();
    let original = d.content().clone();
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("width".into(), 3.), ("height".into(), 2.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let updated = d.content().clone();
    assert_ne!(original.mesh, updated.mesh);
    assert_eq!(updated.outputs["pad.cap"].entities.len(), 1);
    assert_eq!(updated.outputs["pad.walls"].entities.len(), 4);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        &updated
    );
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "oversize",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 9.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &updated);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &original);
    d.redo().unwrap();
    assert_eq!(d.content(), &updated);
    let mut bad = serde_json::to_value(program()).unwrap();
    bad["steps"][1]["action"]["target"]["max_count"] = json!(0);
    let mut empty = Document::new(PolyMesh::default()).unwrap();
    assert!(
        empty
            .apply_commands(
                "bad-count",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(bad).unwrap()
                }],
                &mut Reference
            )
            .is_err()
    );
    assert!(empty.mesh().faces.is_empty());
}
#[test]
fn semantic_selection_preview_replay_history_and_failure_leave_document_atomic() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let mut d = Document::new(m.clone()).unwrap();
    d.set_selection("support", EntityKind::Face, vec![face.0])
        .unwrap();
    let commands = vec![Command::ApplyToSelection {
        name: "$support".into(),
        operation: SelectionOperation::RaisedProfile {
            params: raised_profile::Params {
                anchor: [0., 0., 2.],
                tangent: [1., 0., 0.],
                profile: mesh_model::ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [2.; 2],
                },
                height: 1.,
                name: "pad".into(),
            },
        },
        output_prefix: Some("pad".into()),
    }];
    let before = d.content().clone();
    let prepared = d
        .prepare_commands("pad", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    let preview = prepared.preview().clone();
    d.commit(prepared).unwrap();
    assert_eq!(d.content(), &preview);
    assert!(
        d.apply_commands("pad", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(d.resolve_selection("$pad.cap").unwrap().len(), 1);
    assert_eq!(d.resolve_selection("$pad.edges.cap").unwrap().len(), 4);
    let saved = d.to_json().unwrap();
    assert_eq!(Document::from_json(&saved).unwrap().content(), &preview);
    d.undo().unwrap();
    assert_eq!(d.mesh(), &m);
    d.redo().unwrap();
    assert_eq!(d.content(), &preview);
}
