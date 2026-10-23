use mesh_document::*;
use mesh_model::*;
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-only-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn mesh() -> PolyMesh {
    obj::import_obj(
        include_str!("../../../docs/examples/pole-route-source.obj"),
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh
}
fn program() -> program::Program {
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../docs/examples/pole-route.jsonl")
            .lines()
            .nth(2)
            .unwrap(),
    )
    .unwrap();
    serde_json::from_value(request["commands"][0]["program"].clone()).unwrap()
}
#[test]
fn scalar_program_regenerates_replays_and_reopens_with_final_live_outputs() {
    let mut d = Document::new(mesh()).unwrap();
    let mut r = Reference { calls: 0 };
    let commands = vec![Command::DefineProgram { program: program() }];
    let receipt = d.apply_commands("route", commands.clone(), &mut r).unwrap();
    let routed = d.mesh().clone();
    let calls = r.calls;
    let replay = d.apply_commands("route", commands, &mut r).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.outputs, receipt.outputs);
    assert_eq!(r.calls, calls);
    assert_eq!(
        d.resolve_selection("routed.vertices.pole_3").unwrap().len(),
        1
    );
    assert_eq!(
        d.resolve_selection("routed.vertices.pole_5").unwrap().len(),
        1
    );
    assert_eq!(d.resolve_selection("routed.edges.path").unwrap().len(), 2);
    assert_eq!(d.resolve_faces("routed.path").unwrap().len(), 4);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap()).unwrap().mesh(),
        d.mesh()
    );
    d.apply_commands(
        "bound",
        vec![Command::SetParameters {
            values: std::collections::BTreeMap::from([("bound".into(), 0.02)]),
        }],
        &mut r,
    )
    .unwrap();
    assert_eq!(d.mesh().vertices, routed.vertices);
    assert_eq!(d.mesh().faces, routed.faces);
    let edges = |m: &PolyMesh| {
        m.edges
            .values()
            .map(|e| (e.vertices, (e.seam, e.crease.to_bits())))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    assert_eq!(edges(d.mesh()), edges(&routed));
    assert_eq!(
        d.resolve_selection("routed.vertices.pole_3").unwrap().len(),
        1
    );
    assert_eq!(
        d.resolve_selection("routed.vertices.pole_5").unwrap().len(),
        1
    );
    assert_eq!(d.resolve_selection("routed.edges.path").unwrap().len(), 2);
    let regenerated = d.mesh().clone();
    let before = d.content().clone();
    let revision = d.revision();
    let mut broken = program();
    if let program::Action::Edit {
        operation: program::Edit::QuadPoleRoute { params },
        ..
    } = &mut broken.steps[0].action
    {
        params.steps[1].endpoints =
            std::array::from_fn(|_| std::array::from_fn(|_| program::Scalar::Literal(99.)));
    } else {
        panic!("route fixture")
    }
    let calls = r.calls;
    assert!(
        d.apply_commands(
            "broken",
            vec![Command::ReplaceProgram { program: broken }],
            &mut r
        )
        .is_err()
    );
    assert_eq!(r.calls, calls);
    assert_eq!(d.revision(), revision);
    assert_eq!(*d.content(), before);
    d.undo().unwrap();
    d.redo().unwrap();
    assert_eq!(*d.mesh(), regenerated);
}
#[test]
fn selection_later_step_failure_is_atomic_before_executor() {
    let mut d = Document::new(mesh()).unwrap();
    let mut r = Reference { calls: 0 };
    let q = queries::evaluate(
        d.mesh(),
        &queries::Query::EdgeBounds {
            min: [-0.151, 0.999, -0.001],
            max: [1.142, 1.351, 0.001],
            mode: queries::BoundsMode::Contained,
        },
    )
    .unwrap();
    d.set_selection(
        "seed",
        EntityKind::Edge,
        q.edges.iter().map(|e| e.0).collect(),
    )
    .unwrap();
    let mut params: quad_pole_route::Params = serde_json::from_str(include_str!(
        "../../../docs/examples/pole-route-params.json"
    ))
    .unwrap();
    params.steps[1].endpoints = [[99.; 3]; 2];
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::ApplyToSelection {
                name: "seed".into(),
                operation: SelectionOperation::QuadPoleRoute { params },
                output_prefix: Some("route".into())
            }],
            &mut r
        )
        .is_err()
    );
    assert_eq!(r.calls, 0);
    assert_eq!(d.revision(), revision);
    assert_eq!(*d.content(), before);
}
