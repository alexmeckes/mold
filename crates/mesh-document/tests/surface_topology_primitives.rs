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

fn vertex(point: [f64; 3]) -> serde_json::Value {
    json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":point,"max":point}},"entity_kind":"vertex","min_count":1,"max_count":1})
}

#[test]
fn ordered_semantic_vertices_regenerate_replay_and_recover_atomically() {
    let line = include_str!("../../../docs/examples/connect-vertex-path.jsonl")
        .lines()
        .nth(1)
        .unwrap();
    let request: serde_json::Value = serde_json::from_str(line).unwrap();
    let commands: Vec<Command> = serde_json::from_value(request["commands"].clone()).unwrap();
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands("connect-path", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(document.mesh().faces.len(), 7);
    assert_eq!(
        document.content().outputs["cut.edges.cut"].entities.len(),
        1
    );
    assert_eq!(
        document.content().outputs["cut.vertices.reused"]
            .entities
            .len(),
        2
    );
    assert!(
        document.content().outputs["cut.vertices.inserted"]
            .entities
            .is_empty()
    );
    let mut reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert_eq!(reopened.content(), document.content());
    assert!(
        reopened
            .apply_commands("connect-path", commands, &mut Reference)
            .unwrap()
            .replayed
    );

    let before = reopened.content().clone();
    let revision = reopened.revision();
    let face = *reopened.mesh().faces.keys().next().unwrap();
    assert!(reopened.apply_commands("late-failure", vec![
        Command::Operation { operation: Operation::SetMaterial { faces: vec![face], material: 99 }, output_prefix: None },
        Command::ApplyToTarget {
            target: serde_json::from_value(json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":2,"max_count":2})).unwrap(),
            operation: SelectionOperation::ConnectVertexPath { vertices: vec!["missing".into(), "missing".into()] },
            output_prefix: Some("bad".into()),
        },
    ], &mut Reference).is_err());
    assert_eq!(reopened.content(), &before);
    assert_eq!(reopened.revision(), revision);

    // An otherwise valid edit cannot use an unordered multi-vertex target.
    let mut program: serde_json::Value = serde_json::from_str(line).unwrap();
    program["commands"][0]["program"]["steps"][1]["action"]["operation"]["vertices"][0]["max_count"] =
        json!(2);
    let invalid: Vec<Command> = serde_json::from_value(program["commands"].clone()).unwrap();
    let mut fresh = Document::new(PolyMesh::default()).unwrap();
    assert!(
        fresh
            .apply_commands("invalid-count", invalid, &mut Reference)
            .is_err()
    );
    assert!(fresh.mesh().faces.is_empty());

    // Regeneration resolves every semantic vertex again from the immutable base.
    let old = document.content().outputs["cut.vertices.reused"].clone();
    document
        .apply_commands(
            "resize",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("height".into(), 3.)]),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(
        document.content().outputs["cut.vertices.reused"]
            .entities
            .len(),
        2
    );
    assert_ne!(document.content().outputs["cut.vertices.reused"], old);
}

#[test]
fn selection_path_preserves_order_and_source_positions_and_discovery_forms() {
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *source.faces.keys().next().unwrap();
    let corners = source.faces[&face].vertices.clone();
    let mut document = Document::new(source.clone()).unwrap();
    let mut commands = vec![Command::SetSelection {
        name: "surface".into(),
        selection: Selection::faces([face]),
    }];
    for (name, id) in [("start", corners[0]), ("end", corners[2])] {
        commands.push(Command::SetSelection {
            name: name.into(),
            selection: Selection {
                entities: vec![EntityRef::Vertex(id)],
            },
        });
    }
    commands.push(Command::ApplyToSelection {
        name: "$surface".into(),
        operation: SelectionOperation::ConnectVertexPath {
            vertices: vec!["$start".into(), "$end".into()],
        },
        output_prefix: Some("path".into()),
    });
    let receipt = document
        .apply_commands("selection-path", commands, &mut Reference)
        .unwrap();
    assert_eq!(document.mesh().vertices, source.vertices);
    assert_eq!(document.mesh().faces.len(), 2);
    assert!(
        receipt
            .provenance
            .last()
            .unwrap()
            .face_ancestry
            .values()
            .all(|ancestors| ancestors == &vec![face])
    );
    for operation in [
        "knife_vertex_path",
        "connect_vertex_path",
        "subdivide_surface_faces",
    ] {
        let description = schema::describe_operation(operation).unwrap();
        assert_eq!(
            description["contract"]["requires_ordinary_session"],
            json!(true)
        );
        for form in ["operation", "selection_operation", "program_edit"] {
            assert!(
                description["schemas"][form].is_object(),
                "{operation} {form}"
            );
        }
        assert!(description["schemas"]["program_action"].is_null());
    }
    let program: program::Program = serde_json::from_value(json!({
        "version":1,"parameters":{},"steps":[{"name":"cut","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"connect_vertex_path","vertices":[vertex([-1.,-1.,0.]),vertex([1.,1.,0.])]}}}]
    })).unwrap();
    program.validate().unwrap();
}
