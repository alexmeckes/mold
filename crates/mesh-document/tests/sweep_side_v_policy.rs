//! Ordinary inline/named cubic sweeps share the exact model UV policy.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "side-v-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture(named: bool, policy: Option<&str>) -> Value {
    let shape = json!({"scale":[[1,1],[1,1],[1,1],[1,1]],"twist":[0,0,0,0]});
    let curve = json!({"control_points":[[0,0,0],[0,0,0.2],[0,0,0.7],[0,0,{"parameter":"height"}]],"segments":4});
    let profile = json!([[-0.2, -0.2], [0.2, -0.2], [0.2, 0.2], [-0.2, 0.2]]);
    let holes =
        json!([{"name":"bore","shape":{"kind":"rectangle","center":[0,0],"size":[0.2,0.2]}}]);
    let mut action;
    let mut steps = vec![];
    if named {
        steps.push(json!({"name":"curve","action":{"kind":"define_curve","spans":[curve]}}));
        steps.push(json!({"name":"section","action":{"kind":"define_profile","outer":{"kind":"polygon","points":profile},"holes":holes}}));
        action = json!({"kind":"sweep_resources","curve":"curve","profile":"section","spans":[shape],"up":[1,0,0],"capped":true,"material":2});
        if let Some(policy) = policy {
            action["side_v_policy"] = json!(policy);
        }
    } else {
        let mut span = curve;
        span["scale"] = shape["scale"].clone();
        span["twist"] = shape["twist"].clone();
        action = json!({"kind":"multi_sweep","params":{"profile":profile,"holes":holes,"spans":[span],"up":[1,0,0],"capped":true,"material":2}});
        if let Some(policy) = policy {
            action["params"]["side_v_policy"] = json!(policy);
        }
    }
    steps.push(json!({"name":"body","action":action}));
    json!({"version":1,"parameters":{"height":{"value":2,"min":1,"max":3}},"steps":steps})
}
fn build(value: Value) -> Document {
    let program: Program = serde_json::from_value(value).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    d
}
#[test]
fn ordinary_cubic_sweep_side_v_inline_named_and_native_roundtrip() {
    let mut meshes = vec![];
    for named in [false, true] {
        let omitted = fixture(named, None);
        let explicit: Program =
            serde_json::from_value(fixture(named, Some("chord_distance"))).unwrap();
        let canonical: Program = serde_json::from_value(omitted.clone()).unwrap();
        assert_eq!(
            serde_json::to_value(explicit).unwrap(),
            serde_json::to_value(canonical).unwrap()
        );
        let legacy = build(omitted);
        let mut d = build(fixture(named, Some("station_index")));
        let before = d.content().mesh.clone();
        assert_eq!(before.vertices, legacy.content().mesh.vertices);
        assert_ne!(before, legacy.content().mesh);
        let source = d.to_json().unwrap();
        let reopened = Document::from_json(&source).unwrap();
        assert_eq!(reopened.content(), d.content());
        assert!(source.contains("station_index"));
        d.apply_commands(
            "longer",
            vec![Command::SetParameters {
                values: std::collections::BTreeMap::from([("height".into(), 3.)]),
            }],
            &mut Reference,
        )
        .unwrap();
        // Material coordinates remain stable while geometry changes.
        assert_ne!(d.content().mesh.vertices, before.vertices);
        let uv = |m: &PolyMesh| {
            m.faces
                .values()
                .map(|f| f.corner_uvs.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(uv(&before), uv(&d.content().mesh));
        meshes.push(before);
        assert!(serde_json::from_value::<Program>(fixture(named, Some("unknown"))).is_err());
    }
    assert_eq!(meshes[0], meshes[1]);
}
