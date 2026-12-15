//! Typed clothoid resource integration; model math owns geometry/precision checks.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "clothoid-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture(start: Value, segments: u32) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"length":{"value":2,"min":1,"max":4}},"steps":[
        {"name":"easement","action":{"kind":"define_clothoid","start":start,"start_direction":[1,0,0],"normal":[0,0,1],"length":{"parameter":"length"},"start_curvature":0,"end_curvature":0,"segments":segments}},
        {"name":"trimmed","action":{"kind":"derive_path","path":"easement","edit":{"kind":"trim","start":0.25,"end":1.75}}},
        {"name":"section","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[0.2,0.2]},"holes":[]}},
        {"name":"rail","action":{"kind":"sweep_path_resources","path":"easement","profile":"section","up":[0,0,1],"capped":true,"material":3}}
    ]})).unwrap()
}
#[test]
fn clothoid_resources_inspect_consume_edit_and_native_recover() {
    let p = fixture(json!([0, 0, 0]), 4);
    let path = p.inspect_path("easement", &[]).unwrap();
    assert_eq!(
        path.points,
        vec![
            [0., 0., 0.],
            [0.5, 0., 0.],
            [1., 0., 0.],
            [1.5, 0., 0.],
            [2., 0., 0.]
        ]
    );
    assert_eq!(p.inspect_path("trimmed", &[]).unwrap().length, 1.5);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.mesh().faces.is_empty());
    assert!(d.output("easement.faces").is_none());
    assert!(d.output("rail.faces").is_some());
    d.apply_commands(
        "longer",
        vec![Command::SetParameters {
            values: std::collections::BTreeMap::from([("length".into(), 3.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let text = d.to_json().unwrap();
    assert!(text.contains("clothoid_paths_v1"));
    assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
}
#[test]
fn clothoid_unused_definitions_keep_checked_ordinary_precision_and_domains() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let original = d.content().clone();
    for p in [
        fixture(json!([100000000, 0, 0]), 4),
        fixture(json!([0, 0, 0]), 1),
        fixture(json!([0, 0, 0]), 513),
    ] {
        // Retain ONLY the unused source definition; consumers cannot hide a failure.
        let mut p = p;
        p.steps.truncate(1);
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::DefineProgram { program: p }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &original);
        assert_eq!(d.revision(), 0);
    }
    let mut p = fixture(json!([0, 0, 0]), 4);
    p.steps.truncate(1);
    let mut value = serde_json::to_value(&p).unwrap();
    value["steps"][0]["action"]["normal"] = json!([0, 0, 0]);
    let p: Program = serde_json::from_value(value).unwrap();
    assert!(p.validate().is_err());
}
