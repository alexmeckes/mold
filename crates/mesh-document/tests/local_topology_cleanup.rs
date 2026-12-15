use mesh_document::*;
use mesh_model::*;
use serde_json::{Value, json};

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|error| error.to_string())
    }
}
fn execute(source: &PolyMesh, operation: Operation) -> PolyMesh {
    evaluate_reference(&plan(source, &operation).unwrap()).unwrap()
}
fn plane() -> PolyMesh {
    execute(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
    )
}
fn bottom(mesh: &PolyMesh) -> EdgeId {
    *mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| mesh.vertices[v][1] == -1.))
        .unwrap()
        .0
}
fn edge_target() -> Value {
    json!({"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-1,-1,0],"max":[1,-1,0],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1})
}
fn endpoint_target() -> Value {
    json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-1,-1,0],"max":[-1,-1,0]}},"entity_kind":"vertex","min_count":1,"max_count":1})
}
fn program(edit: Value, target: Value) -> program::Program {
    serde_json::from_value(json!({"version":1,"parameters":{"bound":{"value":2,"min":0,"max":3}},"steps":[{"name":"cleanup","action":{"kind":"edit","target":target,"operation":edit}}]})).unwrap()
}

#[test]
fn discovery_has_all_ordinary_forms_and_separate_native_requirement() {
    for kind in ["collapse_edge_to", "rotate_triangle_edge"] {
        let description = schema::describe_operation(kind).unwrap();
        assert_eq!(description["contract"]["requires_ordinary_session"], true);
        assert_eq!(
            description["contract"]["native_capability"],
            "local_topology_cleanup_v1"
        );
        for form in ["operation", "selection_operation", "program_edit"] {
            assert!(description["schemas"][form].is_object(), "{kind}: {form}");
        }
        assert!(description["schemas"]["program_action"].is_null());
    }
}

#[test]
fn endpoint_selection_and_position_direct_forms_change_shape_and_recover() {
    let source = plane();
    let edge = bottom(&source);
    let endpoint = source.edges[&edge]
        .vertices
        .iter()
        .find(|v| source.vertices[v][0] == -1.)
        .copied()
        .unwrap();
    let mut selected = Document::new(source.clone()).unwrap();
    selected
        .apply_commands(
            "endpoint",
            vec![
                Command::SetSelection {
                    name: "edge".into(),
                    selection: Selection {
                        entities: vec![EntityRef::Edge(edge)],
                    },
                },
                Command::SetSelection {
                    name: "endpoint".into(),
                    selection: Selection {
                        entities: vec![EntityRef::Vertex(endpoint)],
                    },
                },
                Command::ApplyToSelection {
                    name: "$edge".into(),
                    operation: SelectionOperation::CollapseEdgeTo {
                        target: mesh_edit::MergeTarget::Vertex {
                            selection: "$endpoint".into(),
                        },
                        max_displacement: 2.,
                    },
                    output_prefix: Some("cleanup".into()),
                },
            ],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(selected.mesh().vertices.len(), 3);
    assert_eq!(
        selected
            .mesh()
            .faces
            .values()
            .next()
            .unwrap()
            .vertices
            .len(),
        3
    );
    assert_eq!(selected.mesh().vertices[&endpoint], [-1., -1., 0.]);
    assert_eq!(
        selected.content().outputs["cleanup.vertices.survivor"]
            .entities
            .len(),
        1
    );
    assert_eq!(
        Document::from_json(&selected.to_json().unwrap())
            .unwrap()
            .content(),
        selected.content()
    );

    let mut direct = Document::new(source).unwrap();
    direct
        .apply(
            "position",
            vec![Operation::CollapseEdgeTo {
                edge,
                target: merge_vertices::Target::Position {
                    position: [0., -1., 0.],
                },
                max_displacement: 1.,
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(direct.mesh().vertices.len(), 3);
    assert!(direct.mesh().vertices.values().any(|p| *p == [0., -1., 0.]));
}

#[test]
fn endpoint_program_regenerates_from_base_and_replays_native() {
    let definition = program(
        json!({"kind":"collapse_edge_to","target":{"kind":"vertex","target":endpoint_target()},"max_displacement":{"parameter":"bound"}}),
        edge_target(),
    );
    let commands = vec![Command::DefineProgram {
        program: definition,
    }];
    let mut document = Document::new(plane()).unwrap();
    document
        .apply_commands("collapse", commands.clone(), &mut Reference)
        .unwrap();
    let mesh = document.mesh().clone();
    document
        .apply_commands(
            "bound",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("bound".into(), 2.5)]),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(document.mesh().vertices, mesh.vertices);
    assert_eq!(document.mesh().faces, mesh.faces);
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert_eq!(reopened.content(), document.content());
    assert!(
        reopened
            .apply_commands("collapse", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    reopened.undo().unwrap();
    reopened.redo().unwrap();
    assert_eq!(reopened.content(), document.content());

    let before = document.content().clone();
    let revision = document.revision();
    assert!(
        document
            .apply_commands(
                "too-small",
                vec![Command::SetParameters {
                    values: std::collections::BTreeMap::from([("bound".into(), 1.)])
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(document.content(), &before);
    assert_eq!(document.revision(), revision);
}

#[test]
fn position_scalars_regenerate_and_primary_and_secondary_counts_are_checked() {
    let mut definition = serde_json::to_value(program(json!({"kind":"collapse_edge_to","target":{"kind":"position","position":[{"parameter":"bound"},-1,0]},"max_displacement":3}), edge_target())).unwrap();
    definition["parameters"]["bound"] = json!({"value":0,"min":-0.5,"max":0.5});
    let mut document = Document::new(plane()).unwrap();
    document
        .apply_commands(
            "position-program",
            vec![Command::DefineProgram {
                program: serde_json::from_value(definition.clone()).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap();
    document
        .apply_commands(
            "position-edit",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("bound".into(), 0.5)]),
            }],
            &mut Reference,
        )
        .unwrap();
    assert!(
        document
            .mesh()
            .vertices
            .values()
            .any(|p| *p == [0.5, -1., 0.])
    );
    Document::from_json(&document.to_json().unwrap()).unwrap();
    definition["steps"][0]["action"]["target"]["max_count"] = json!(2);
    let mut fresh = Document::new(plane()).unwrap();
    assert!(
        fresh
            .apply_commands(
                "bad-primary",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(definition).unwrap()
                }],
                &mut Reference
            )
            .is_err()
    );
    let mut secondary = endpoint_target();
    secondary["max_count"] = json!(2);
    let definition = program(
        json!({"kind":"collapse_edge_to","target":{"kind":"vertex","target":secondary},"max_displacement":2}),
        edge_target(),
    );
    assert!(
        fresh
            .apply_commands(
                "bad-secondary",
                vec![Command::DefineProgram {
                    program: definition
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(fresh.revision(), 0);
}

fn curved_triangles() -> PolyMesh {
    let source = plane();
    let faces = source.faces.keys().copied().collect();
    let mut mesh = execute(&source, Operation::TriangulateFaces { faces });
    let vertex = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .unwrap()
        .0;
    mesh.vertices.get_mut(&vertex).unwrap()[2] = 0.1;
    validate(&mesh).unwrap();
    mesh
}
fn interior(mesh: &PolyMesh) -> EdgeId {
    *mesh
        .edges
        .iter()
        .find(|(_, e)| {
            mesh.faces
                .values()
                .filter(|f| e.vertices.iter().all(|v| f.vertices.contains(v)))
                .count()
                == 2
        })
        .unwrap()
        .0
}

#[test]
fn curved_rotation_program_regenerates_the_original_diagonal_and_recovers() {
    let source = curved_triangles();
    let old_edge = interior(&source);
    let old_pair = source.edges[&old_edge].vertices;
    let target = json!({"source":{"kind":"query","query":{"kind":"sharp_edges","minimum_angle_degrees":0.1,"include_boundary":false}},"entity_kind":"edge","min_count":1,"max_count":1});
    let definition = program(
        json!({"kind":"rotate_triangle_edge","max_deviation":{"parameter":"bound"},"max_normal_angle_degrees":30}),
        target,
    );
    let commands = vec![Command::DefineProgram {
        program: definition,
    }];
    let mut document = Document::new(source.clone()).unwrap();
    document
        .apply_commands("rotate", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(document.mesh().vertices, source.vertices);
    assert!(
        !document
            .mesh()
            .edges
            .values()
            .any(|e| e.vertices == old_pair)
    );
    assert_eq!(
        document.content().outputs["cleanup.edges.rotated"]
            .entities
            .len(),
        1
    );
    let mesh = document.mesh().clone();
    document
        .apply_commands(
            "rotate-bound",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("bound".into(), 2.5)]),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(document.mesh().vertices, mesh.vertices);
    assert_eq!(document.mesh().faces, mesh.faces);
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert_eq!(reopened.content(), document.content());
    assert!(
        reopened
            .apply_commands("rotate", commands, &mut Reference)
            .unwrap()
            .replayed
    );

    let mut selected = Document::new(source).unwrap();
    selected
        .apply_commands(
            "named-rotate",
            vec![
                Command::SetSelection {
                    name: "edge".into(),
                    selection: Selection {
                        entities: vec![EntityRef::Edge(old_edge)],
                    },
                },
                Command::ApplyToSelection {
                    name: "$edge".into(),
                    operation: SelectionOperation::RotateTriangleEdge {
                        max_deviation: 0.2,
                        max_normal_angle_degrees: 30.,
                    },
                    output_prefix: None,
                },
            ],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(selected.mesh().vertices, mesh.vertices);
}

#[test]
fn late_failure_after_valid_cleanup_is_atomic_and_bad_scalar_conversion_rejects() {
    let source = plane();
    let edge = bottom(&source);
    let face = *source.faces.keys().next().unwrap();
    let mut document = Document::new(source).unwrap();
    let before = document.content().clone();
    assert!(
        document
            .apply_commands(
                "late-failure",
                vec![
                    Command::Operation {
                        operation: Operation::CollapseEdgeTo {
                            edge,
                            target: merge_vertices::Target::Position {
                                position: [0., -1., 0.]
                            },
                            max_displacement: 1.
                        },
                        output_prefix: Some("cleanup".into())
                    },
                    Command::ApplyToSelection {
                        name: "$missing".into(),
                        operation: SelectionOperation::RotateTriangleEdge {
                            max_deviation: 0.1,
                            max_normal_angle_degrees: 30.
                        },
                        output_prefix: None
                    },
                ],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(document.content(), &before);
    assert_eq!(document.revision(), 0);
    assert!(document.mesh().faces.contains_key(&face));
    let definition = program(
        json!({"kind":"collapse_edge_to","target":{"kind":"position","position":[0,-1,0]},"max_displacement":1e100}),
        edge_target(),
    );
    assert!(
        document
            .apply_commands(
                "overflow",
                vec![Command::DefineProgram {
                    program: definition
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(document.content(), &before);
}

#[test]
fn documented_cleanup_program_executes_and_regenerates() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    for line in include_str!("../../../docs/examples/local-topology-cleanup.jsonl").lines() {
        let request: Value = serde_json::from_str(line).unwrap();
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
    assert_eq!(document.mesh().vertices.len(), 3);
    Document::from_json(&document.to_json().unwrap()).unwrap();
}
