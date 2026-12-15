use mesh_document::*;
use mesh_model::*;
use serde_json::json;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|error| error.to_string())
    }
}

fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn target(kind: &str, count: usize) -> serde_json::Value {
    json!({"source":{"kind":"query","query":{"kind":format!("{kind}_bounds"),"min":[-1,-1,0],"max":[1,1,0],"mode":"contained"}},"entity_kind":kind,"min_count":count,"max_count":count})
}

#[test]
fn discovery_publishes_direct_selection_and_scalar_program_forms() {
    for operation in [
        "split_surface_edges",
        "knife_surface_path",
        "cut_surface_loop",
    ] {
        let description = schema::describe_operation(operation).unwrap();
        assert_eq!(description["contract"]["requires_ordinary_session"], true);
        assert_eq!(
            description["contract"]["native_capability"],
            "surface_triangle_cutting_v1"
        );
        for form in ["operation", "selection_operation", "program_edit"] {
            assert!(
                description["schemas"][form].is_object(),
                "{operation}: {form}"
            );
        }
        assert!(description["schemas"]["program_action"].is_null());
    }
}

#[test]
fn scalar_cuts_regenerate_from_base_replay_and_recover() {
    let cases = [
        (
            "knife_surface_path",
            json!({"kind":"knife_surface_path","points":[[-1,{"parameter":"offset"},0],[1,{"parameter":"offset"},0]]}),
            target("face", 1),
        ),
        (
            "cut_surface_loop",
            json!({"kind":"cut_surface_loop","points":[[-0.5,-0.5,0],[0.5,-0.5,0],[0.5,{"parameter":"offset"},0],[-0.5,{"parameter":"offset"},0],[-0.5,-0.5,0]]}),
            target("face", 1),
        ),
        (
            "split_surface_edges",
            json!({"kind":"split_surface_edges","fractions":[{"parameter":"offset"}]}),
            target("edge", 4),
        ),
    ];
    for (kind, edit, target) in cases {
        let source = plane();
        let original_vertices = source.vertices.clone();
        let program = serde_json::from_value(json!({
            "version":1,"parameters":{"offset":{"value":0.25,"min":0.125,"max":0.5}},
            "steps":[{"name":"cut","action":{"kind":"edit","target":target,"operation":edit}}]
        }))
        .unwrap();
        let commands = vec![Command::DefineProgram { program }];
        let mut document = Document::new(source).unwrap();
        document
            .apply_commands(kind, commands.clone(), &mut Reference)
            .unwrap();
        for (id, point) in &original_vertices {
            assert_eq!(document.mesh().vertices[id], *point);
        }
        if kind == "cut_surface_loop" {
            assert!(!document.content().outputs["cut.inside"].entities.is_empty());
            assert!(
                !document.content().outputs["cut.outside"]
                    .entities
                    .is_empty()
            );
            assert_eq!(
                document.content().outputs["cut.edges.cut"],
                document.content().outputs["cut.edges.boundary"]
            );
        }
        document
            .apply_commands(
                "regenerate",
                vec![Command::SetParameters {
                    values: std::collections::BTreeMap::from([("offset".into(), 0.5)]),
                }],
                &mut Reference,
            )
            .unwrap();
        let regenerated = document.content().clone();
        let mut recovered = Document::from_json(&document.to_json().unwrap()).unwrap();
        assert_eq!(recovered.content(), &regenerated);
        assert!(
            recovered
                .apply_commands(kind, commands, &mut Reference)
                .unwrap()
                .replayed
        );
        recovered.undo().unwrap();
        recovered.redo().unwrap();
        assert_eq!(recovered.content(), &regenerated);
    }
}

#[test]
fn selection_cut_and_late_failure_are_atomic() {
    let source = plane();
    let face = *source.faces.keys().next().unwrap();
    let mut document = Document::new(source).unwrap();
    let before = document.content().clone();
    let revision = document.revision();
    assert!(
        document
            .apply_commands(
                "bad-cut",
                vec![
                    Command::SetSelection {
                        name: "surface".into(),
                        selection: Selection::faces([face])
                    },
                    Command::ApplyToSelection {
                        name: "$surface".into(),
                        operation: SelectionOperation::KnifeSurfacePath {
                            points: vec![[-1., 0., 0.], [1., 0., 0.]],
                        },
                        output_prefix: Some("cut".into())
                    },
                    Command::ApplyToSelection {
                        name: "$missing".into(),
                        operation: SelectionOperation::CutSurfaceLoop {
                            points: vec![
                                [-0.5, -0.5, 0.],
                                [0.5, -0.5, 0.],
                                [0., 0.5, 0.],
                                [-0.5, -0.5, 0.]
                            ],
                        },
                        output_prefix: None
                    },
                ],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(document.content(), &before);
    assert_eq!(document.revision(), revision);
}

#[test]
fn documented_program_loop_resolves_roles_and_regenerates() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    for line in include_str!("../../../docs/examples/surface-triangle-cutting.jsonl").lines() {
        let request: serde_json::Value = serde_json::from_str(line).unwrap();
        if request["command"] == "apply" {
            assert_eq!(
                request["expected_revision"].as_u64().unwrap(),
                document.revision()
            );
            let commands: Vec<Command> =
                serde_json::from_value(request["commands"].clone()).unwrap();
            document
                .apply_commands(
                    request["request_id"].as_str().unwrap(),
                    commands,
                    &mut Reference,
                )
                .unwrap();
        } else if request["command"] == "resolve" {
            assert!(
                !document.content().outputs[request["name"].as_str().unwrap()]
                    .entities
                    .is_empty()
            );
        }
    }
    assert_eq!(document.revision(), 2);
    Document::from_json(&document.to_json().unwrap()).unwrap();
}
