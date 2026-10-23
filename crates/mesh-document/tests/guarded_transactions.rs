use mesh_document::{guards::Goal, program::Target, *};
use mesh_model::*;
use serde_json::json;
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn topology(faces: usize) -> Goal {
    Goal::Topology {
        vertices: 8,
        edges: 12,
        faces,
        components: 1,
        closed_components: 1,
    }
}
fn box_command() -> Command {
    Command::Operation {
        operation: Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        output_prefix: Some("box".into()),
    }
}
#[test]
fn goals_see_final_candidate_and_publish_reports_with_retries() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference { calls: 0 };
    let bad = vec![
        Command::CheckGoals {
            goals: vec![topology(5)],
        },
        box_command(),
    ];
    let before = d.content().clone();
    let history = d.history();
    assert!(matches!(
        d.prepare_commands("bad", bad, &mut e),
        Err(DocumentError::Goals(_))
    ));
    assert_eq!(d.content(), &before);
    assert_eq!(d.history(), history);
    assert_eq!(d.revision(), 0);
    assert_eq!(e.calls, 1);
    let commands = vec![
        Command::CheckGoals {
            goals: vec![topology(6)],
        },
        box_command(),
    ];
    let preview = d
        .prepare_commands("good", commands.clone(), &mut e)
        .unwrap();
    assert!(preview.goals().unwrap().passed);
    assert_eq!(d.revision(), 0);
    assert_eq!(preview.preview().mesh.faces.len(), 6);
    let receipt = d.commit(preview).unwrap();
    assert!(receipt.goals.as_ref().unwrap().passed);
    let calls = e.calls;
    let replay = d.apply_commands("good", commands, &mut e).unwrap();
    assert!(replay.replayed);
    let mut expected_replay = receipt;
    expected_replay.replayed = true;
    assert_eq!(replay, expected_replay);
    assert_eq!(e.calls, calls);
    let restored = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(restored.history(), d.history());
}
#[test]
fn invalid_goal_bounds_reject_before_execution_and_deleted_base_pins_fail() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference { calls: 0 };
    let target:Target=serde_json::from_value(json!({"source":{"kind":"vertices","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1}},"entity_kind":"vertex","min_count":4,"max_count":4})).unwrap();
    assert!(
        d.prepare_commands(
            "invalid",
            vec![
                box_command(),
                Command::CheckGoals {
                    goals: vec![Goal::PinnedVertices {
                        target: target.clone(),
                        max_displacement: -1.
                    }]
                }
            ],
            &mut e
        )
        .is_err()
    );
    assert_eq!(e.calls, 0);
    d.apply_commands("box", vec![box_command()], &mut e)
        .unwrap();
    let before = d.to_json().unwrap();
    let face = *d
        .mesh()
        .faces
        .iter()
        .find(|(_, f)| f.vertices.iter().all(|v| d.mesh().vertices[v][2] > 0.))
        .unwrap()
        .0;
    let delete = Operation::DeleteFaces { faces: vec![face] };
    // Deleting a selected face changes the semantic query; pins remain bound to the original base vertices.
    let p = d
        .prepare_commands(
            "base-scope",
            vec![
                Command::Operation {
                    operation: delete,
                    output_prefix: None,
                },
                Command::CheckGoals {
                    goals: vec![Goal::PinnedVertices {
                        target: target.clone(),
                        max_displacement: 0.,
                    }],
                },
            ],
            &mut e,
        )
        .unwrap();
    assert!(p.goals().unwrap().passed);
    let all_faces = d.mesh().faces.keys().copied().collect();
    assert!(matches!(
        d.prepare_commands(
            "deleted-pins",
            vec![
                Command::Operation {
                    operation: Operation::DeleteFaces { faces: all_faces },
                    output_prefix: None
                },
                Command::CheckGoals {
                    goals: vec![Goal::PinnedVertices {
                        target,
                        max_displacement: 0.
                    }]
                }
            ],
            &mut e
        ),
        Err(DocumentError::Goals(_))
    ));
    assert_eq!(before, d.to_json().unwrap());
}
