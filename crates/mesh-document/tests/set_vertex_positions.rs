use mesh_document::*;
use mesh_model::*;

#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(plan).map_err(|error| error.to_string())
    }
}
fn document() -> Document {
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    Document::new(source).unwrap()
}
fn shifted(mesh: &PolyMesh, distance: f64) -> Operation {
    Operation::SetVertexPositions {
        updates: mesh
            .vertices
            .iter()
            .map(|(&vertex, p)| VertexPositionUpdate {
                vertex,
                position: [f64::from(p[0]) + distance, f64::from(p[1]), f64::from(p[2])],
            })
            .collect(),
        coordinate_bound: 10.,
        max_rounding_error: 1e-7,
    }
}

#[test]
fn discovery_exposes_bounded_direct_only_native_operation() {
    let description = schema::describe_operation("set_vertex_positions").unwrap();
    assert_eq!(description["contract"]["requires_ordinary_session"], true);
    assert_eq!(
        description["contract"]["native_capability"],
        "set_vertex_positions_v1"
    );
    assert_eq!(description["contract"]["limits"]["updates"]["max"], 100000);
    assert!(description["schemas"]["operation"].is_object());
    for form in ["selection_operation", "program_edit", "program_action"] {
        assert!(description["schemas"][form].is_null());
    }
    assert!(schema::operation_names().contains(&"set_vertex_positions".to_owned()));
    let operation = Operation::SetVertexPositions {
        updates: vec![VertexPositionUpdate {
            vertex: VertexId(9_007_199_254_740_993),
            position: [1. / 3., 0., 0.],
        }],
        coordinate_bound: 10.,
        max_rounding_error: 1e-7,
    };
    let wire = serde_json::to_string(&operation).unwrap();
    assert!(wire.contains("9007199254740993"));
    assert_eq!(serde_json::from_str::<Operation>(&wire).unwrap(), operation);
}

#[test]
fn batch_preview_stale_guards_atomic_rejection_reopen_replay_and_history() {
    let mut document = document();
    let mut reference = Reference::default();
    let original = document.content().clone();
    let stale = document
        .prepare("stale", vec![shifted(document.mesh(), 0.5)], &mut reference)
        .unwrap();
    // Nonrepresentable targets exercise authored f64 retention across native
    // serialization, checked conversion and exact request replay matching.
    let operation = shifted(document.mesh(), 0.1);
    let prepared = document
        .prepare("batch", vec![operation.clone()], &mut reference)
        .unwrap();
    assert_eq!(document.content(), &original);
    let preview = prepared.preview().clone();
    let receipt = document.commit(prepared).unwrap();
    assert_eq!(document.content(), &preview);
    assert!(matches!(document.commit(stale), Err(DocumentError::Stale)));
    let calls = reference.calls;
    assert!(
        document
            .apply("batch", vec![operation.clone()], &mut reference)
            .unwrap()
            .replayed
    );
    assert_eq!(reference.calls, calls);
    let saved = document.to_json().unwrap();
    assert!(saved.contains("set_vertex_positions_v1"));
    let mut reopened = Document::from_json(&saved).unwrap();
    assert_eq!(reopened.content(), document.content());
    assert_eq!(
        reopened
            .apply("batch", vec![operation], &mut reference)
            .unwrap()
            .revision,
        receipt.revision
    );
    assert_eq!(reference.calls, calls);
    reopened.undo().unwrap();
    assert_eq!(reopened.content(), &original);
    reopened.redo().unwrap();
    assert_eq!(reopened.content(), &preview);
    let revision = reopened.revision();
    let first = *reopened.mesh().vertices.keys().next().unwrap();
    let invalid = Operation::SetVertexPositions {
        updates: vec![
            VertexPositionUpdate {
                vertex: first,
                position: [0.; 3],
            },
            VertexPositionUpdate {
                vertex: VertexId(u64::MAX),
                position: [0.; 3],
            },
        ],
        coordinate_bound: 10.,
        max_rounding_error: 1e-7,
    };
    assert!(
        reopened
            .apply("invalid", vec![invalid], &mut reference)
            .is_err()
    );
    assert_eq!(reopened.content(), &preview);
    assert_eq!(reopened.revision(), revision);
    assert_eq!(reference.calls, calls);
    assert_eq!(
        Document::from_json(&reopened.to_json().unwrap())
            .unwrap()
            .content(),
        &preview
    );
}
