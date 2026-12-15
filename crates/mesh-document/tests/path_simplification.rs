use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "simplification-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn program(points: Value, edit: Value, extra: Vec<Value>) -> Program {
    let mut steps = vec![
        json!({"name":"source","action":{"kind":"define_path","points":points}}),
        json!({"name":"simple","action":{"kind":"derive_path","path":"source","edit":edit}}),
    ];
    steps.extend(extra);
    serde_json::from_value(json!({"version":1,"parameters":{"tolerance":{"value":0.125,"min":0,"max":1}},"steps":steps})).unwrap()
}
fn line() -> Value {
    json!([[0, 0, 0], [0.5, 0, 0], [1, 0, 0], [1.5, 0, 0], [2, 0, 0]])
}
#[test]
fn named_path_simplify_retains_source_indices_chords_and_downstream_resources() {
    for (preserve, count) in [(false, 2), (true, 4)] {
        let p = program(
            line(),
            json!({"kind":"simplify","max_deviation":0,"max_stations":4,"preserve_endpoint_chords":preserve}),
            vec![
                json!({"name":"downstream","action":{"kind":"derive_path","path":"simple","edit":{"kind":"trim","start":0.25,"end":1.75}}}),
            ],
        );
        let path = p.inspect_path("simple", &[]).unwrap();
        assert_eq!(path.points.len(), count);
        assert_eq!(path.points.first(), Some(&[0., 0., 0.]));
        assert_eq!(path.points.last(), Some(&[2., 0., 0.]));
        if preserve {
            assert_eq!(path.points[1], [0.5, 0., 0.]);
            assert_eq!(path.points[count - 2], [1.5, 0., 0.]);
        }
        let downstream = p.inspect_path("downstream", &[]).unwrap();
        assert_eq!(downstream.points.first(), Some(&[0.25, 0., 0.]));
        assert_eq!(downstream.points.last(), Some(&[1.75, 0., 0.]));
        assert_eq!(downstream.length, 1.5);
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram { program: p }],
            &mut Reference,
        )
        .unwrap();
        assert!(d.mesh().vertices.is_empty());
        let saved = d.to_json().unwrap();
        assert!(saved.contains("path_simplification_v1"));
        assert_eq!(Document::from_json(&saved).unwrap().content(), d.content());
    }
    let omitted = program(
        line(),
        json!({"kind":"simplify","max_deviation":0,"max_stations":2}),
        vec![],
    );
    assert_eq!(omitted.inspect_path("simple", &[]).unwrap().points.len(), 2);
}
#[test]
fn named_path_simplify_budget_and_unused_representation_reject_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    for (points, edit) in [
        (
            line(),
            json!({"kind":"simplify","max_deviation":0,"max_stations":3,"preserve_endpoint_chords":true}),
        ),
        (
            line(),
            json!({"kind":"simplify","max_deviation":-1,"max_stations":2}),
        ),
        (
            line(),
            json!({"kind":"simplify","max_deviation":0,"max_stations":1}),
        ),
        (
            line(),
            json!({"kind":"simplify","max_deviation":0,"max_stations":514}),
        ),
        (
            json!([[0.1, 0, 0], [0.5, 0, 0], [1, 0, 0]]),
            json!({"kind":"simplify","max_deviation":0,"max_stations":2}),
        ),
    ] {
        let p = program(points, edit, vec![]);
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::DefineProgram { program: p }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), 0);
    }
    let p = program(
        json!([[0, 0, 0], [0.5, 0.125, 0], [1, 0, 0]]),
        json!({"kind":"simplify","max_deviation":{"parameter":"tolerance"},"max_stations":2}),
        vec![],
    );
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    let original = d.content().clone();
    assert!(
        d.apply_commands(
            "tight",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("tolerance".into(), 0.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &original);
    assert_eq!(d.revision(), 1);
}
