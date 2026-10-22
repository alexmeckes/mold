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
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"reach":{"value":2,"min":0.1,"max":5},"thickness":{"value":1,"min":0.1,"max":5}},"steps":[
        {"name":"body","action":{"kind":"box","size":[8,6,4]}},
        {"name":"ear","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"edge_flange","edge":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-4,-3,2],"max":[4,-3,2],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1},"params":{"span":[1,3],"reach":{"parameter":"reach"},"thickness":{"parameter":"thickness"}}}}}
    ]})).unwrap()
}
#[test]
fn semantic_edge_target_regenerates_replays_persists_and_rejects_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program: program() }];
    let receipt = d
        .apply_commands("define", commands.clone(), &mut Reference)
        .unwrap();
    assert!(!receipt.replayed);
    let initial = d.content().clone();
    assert_eq!(initial.outputs["ear.top"].entities.len(), 1);
    assert_eq!(initial.outputs["ear.edges.root"].entities.len(), 1);
    assert_eq!(initial.outputs["ear.edges.remaining"].entities.len(), 2);
    assert!(
        d.apply_commands("define", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("reach".into(), 3.), ("thickness".into(), 2.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let updated = d.content().clone();
    assert_ne!(updated.mesh, initial.mesh);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        &updated
    );
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "too-thick",
            vec![Command::SetParameters {
                values: BTreeMap::from([("thickness".into(), 5.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &updated);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &initial);
    d.redo().unwrap();
    assert_eq!(d.content(), &updated);
    let mut bad = serde_json::to_value(program()).unwrap();
    bad["steps"][1]["action"]["operation"]["edge"]["max_count"] = json!(0);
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
fn selection_preview_commit_and_late_failure_preserve_the_document() {
    let mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = select_normal(&mesh, [0., 0., 1.], 0.999).unwrap()[0];
    let edge = mesh
        .edges
        .iter()
        .find_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][1] == -3. && mesh.vertices[v][2] == 2.)
                .then_some(id)
        })
        .unwrap();
    let mut d = Document::new(mesh).unwrap();
    d.set_selection("support", EntityKind::Face, vec![face.0])
        .unwrap();
    d.set_selection("edge", EntityKind::Edge, vec![edge.0])
        .unwrap();
    let command = Command::ApplyToSelection {
        name: "$support".into(),
        operation: SelectionOperation::EdgeFlange {
            edge_selection: "$edge".into(),
            params: edge_flange::Params {
                span: [1., 3.],
                reach: 2.,
                thickness: 1.,
            },
        },
        output_prefix: Some("ear".into()),
    };
    let before = d.content().clone();
    let revision = d.revision();
    let prepared = d
        .prepare_commands("ear", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let preview = prepared.preview().clone();
    d.commit(prepared).unwrap();
    assert_eq!(d.content(), &preview);
    assert!(
        d.apply_commands("ear", vec![command.clone()], &mut Reference)
            .unwrap()
            .replayed
    );
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    let failure = Command::ApplyToSelection {
        name: "$support".into(),
        operation: SelectionOperation::EdgeFlange {
            edge_selection: "$ear.edges.root".into(),
            params: edge_flange::Params {
                span: [1., 3.],
                reach: 2.,
                thickness: 5.,
            },
        },
        output_prefix: None,
    };
    let revision = d.revision();
    assert!(
        d.apply_commands("late-failure", vec![command, failure], &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
