use mesh_document::*;
use mesh_model::*;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-only-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn fixture() -> (PolyMesh, EdgeId, u32) {
    let mesh = obj::import_obj(
        include_str!("../../../docs/examples/pole-relocate-source.obj"),
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let selected = queries::evaluate(
        &mesh,
        &queries::Query::EdgeBounds {
            min: [-0.151, 0.999, -0.001],
            max: [1.142, 1.351, 0.001],
            mode: queries::BoundsMode::Contained,
        },
    )
    .unwrap();
    assert_eq!(selected.edges.len(), 1);
    let edge = selected.edges[0];
    assert!(character_topology::relocate_quad_poles(&mesh, edge, 1, 0.01).is_ok());
    (mesh, edge, 1)
}
#[test]
fn named_selection_replay_native_and_atomic_rejection() {
    let (mesh, edge, rotation) = fixture();
    let mut d = Document::new(mesh).unwrap();
    d.set_selection("move", EntityKind::Edge, vec![edge.0])
        .unwrap();
    let commands = vec![Command::ApplyToSelection {
        name: "move".into(),
        operation: SelectionOperation::QuadPoleRelocate {
            rotation,
            max_distance: 0.01,
        },
        output_prefix: Some("moved".into()),
    }];
    let receipt = d
        .apply_commands("move", commands.clone(), &mut Reference)
        .unwrap();
    let replay = d.apply_commands("move", commands, &mut Reference).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.revision, receipt.revision);
    assert_eq!(replay.outputs, receipt.outputs);
    assert_eq!(replay.provenance, receipt.provenance);
    assert_eq!(
        d.resolve_selection("moved.vertices.pole_3").unwrap().len(),
        1
    );
    assert_eq!(
        d.resolve_selection("moved.vertices.pole_5").unwrap().len(),
        1
    );
    let saved = d.to_json().unwrap();
    let loaded = Document::from_json(&saved).unwrap();
    assert_eq!(loaded.mesh(), d.mesh());
    let before = d.content().clone();
    assert!(
        d.apply(
            "bad",
            vec![Operation::QuadPoleRelocate {
                edge,
                rotation,
                max_distance: 0.01
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(&before, d.content());
    d.undo().unwrap();
    d.redo().unwrap();
    assert_eq!(&before, d.content());
}
#[test]
fn count_checked_scalar_program_regenerates() {
    let (mesh, edge, rotation) = fixture();
    let points = mesh.edges[&edge].vertices.map(|v| mesh.vertices[&v]);
    let min = std::array::from_fn::<_, 3, _>(|k| points[0][k].min(points[1][k]) as f64);
    let max = std::array::from_fn::<_, 3, _>(|k| points[0][k].max(points[1][k]) as f64);
    let program = serde_json::json!({"version":1,"parameters":{"bound":{"value":0.01,"min":0.005,"max":0.1}},"steps":[{"name":"moved","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":min,"max":max,"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1},"operation":{"kind":"quad_pole_relocate","rotation":rotation,"max_distance":{"parameter":"bound"}}}}]});
    let mut d = Document::new(mesh).unwrap();
    d.apply_commands(
        "program",
        vec![Command::DefineProgram {
            program: serde_json::from_value(program).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        d.resolve_selection("moved.vertices.pole_3").unwrap().len(),
        1
    );
    d.apply_commands(
        "parameter",
        vec![Command::SetParameters {
            values: std::collections::BTreeMap::from([("bound".into(), 0.02)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(
        d.resolve_selection("moved.vertices.pole_5").unwrap().len(),
        1
    );
    assert!(Document::from_json(&d.to_json().unwrap()).is_ok());
}
