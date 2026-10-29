//! Named derived resources retain authored f64 arithmetic and lexical scope.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "curve-driven-test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn base() -> Value {
    json!({"version":1,"parameters":{"cut":{"value":0.5,"min":0,"max":1}},"steps":[
    {"name":"rail","action":{"kind":"define_curve","spans":[{"control_points":[[0,0,0],[0,0,1],[0,0,2],[0,0,3]],"segments":8}]}},
    {"name":"part","action":{"kind":"derive_curve","curve":"rail","edit":{"kind":"split","at":{"span":0,"t":{"parameter":"cut"}},"side":"before"}}},
    {"name":"reverse","action":{"kind":"derive_curve","curve":"part","edit":{"kind":"reverse"}}},
    {"name":"section","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[0.2,0.2]},"holes":[]}},
    {"name":"solid","action":{"kind":"sweep_resources","curve":"reverse","profile":"section","spans":[{"scale":[[1,1],[1,1],[1,1],[1,1]],"twist":[0,0,0,0]}],"up":[0,1,0],"capped":true,"material":3}}
    ]})
}
fn parse(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
#[test]
fn derivation_samples_and_atomic_parameter_regeneration() {
    let p = parse(base());
    let r = p.inspect_curve("reverse").unwrap();
    assert_eq!(r.samples.len(), 9);
    assert_eq!(r.samples[0].position, [0., 0., 1.5]);
    assert_eq!(r.samples.last().unwrap().position, [0., 0., 0.]);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut e = Reference;
    let preview = d
        .prepare_commands(
            "define",
            vec![Command::DefineProgram { program: p }],
            &mut e,
        )
        .unwrap();
    assert!(d.mesh().faces.is_empty());
    d.commit(preview).unwrap();
    assert!(d.output("part.faces").is_none());
    let before = d.content().clone();
    let invalid = vec![Command::SetParameters {
        values: std::collections::BTreeMap::from([("cut".into(), 0.)]),
    }];
    assert!(d.apply_commands("bad", invalid, &mut e).is_err());
    assert_eq!(d.content(), &before);
    d.apply_commands(
        "change",
        vec![Command::SetParameters {
            values: std::collections::BTreeMap::from([("cut".into(), 0.75)]),
        }],
        &mut e,
    )
    .unwrap();
    assert_ne!(d.mesh(), &before.mesh);
    let changed = d.content().clone();
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &changed);
    for text in [d.to_json().unwrap(), d.to_current_json().unwrap()] {
        let loaded = Document::from_json(&text).unwrap();
        assert_eq!(loaded.content(), d.content());
    }
}
#[test]
fn derived_references_remain_earlier_and_local() {
    let mut forward = base();
    forward["steps"][1]["action"]["curve"] = json!("reverse");
    assert!(parse(forward).validate().is_err());
    let mut wrong = base();
    wrong["steps"][2]["action"]["curve"] = json!("section");
    assert!(parse(wrong).validate().is_err());
    let mut bad = base();
    bad["steps"][1]["action"]["edit"]["at"]["t"] = json!(1.1);
    assert!(parse(bad).validate().is_err());
}
#[test]
fn body_cannot_capture_outer_curve_and_trim_keeps_authored_domain() {
    let mut v = base();
    v["steps"][1]["action"]["edit"] =
        json!({"kind":"trim","start":{"span":0,"t":0.25},"end":{"span":0,"t":0.75}});
    let r = parse(v).inspect_curve("part").unwrap();
    assert_eq!(r.samples[0].position, [0., 0., 0.75]);
    assert_eq!(r.samples.last().unwrap().position, [0., 0., 2.25]);
    let mut v = base();
    v["steps"] = json!([v["steps"][0].clone(),{"name":"body","action":{"kind":"body","steps":[{"name":"capture","action":{"kind":"derive_curve","curve":"rail","edit":{"kind":"reverse"}}}],"outputs":{}}}]);
    assert!(parse(v).validate().is_err());
}
#[test]
fn resource_loft_and_repeat_compile_into_legacy_consumers() {
    let mut v = base();
    v["steps"].as_array_mut().unwrap().push(json!({"name":"repeat","action":{"kind":"edit","target":{"source":{"kind":"output","step":"solid","role":"faces"},"entity_kind":"face","min_count":34,"max_count":34},"operation":{"kind":"curve_repeat_resource","curve":"rail","params":{"distribution":{"Count":{"count":2}},"start_margin":0,"end_margin":0,"anchor":[0,0,0],"source_forward":[0,0,1],"source_up":[0,1,0],"orientation":"Fixed","keep_original":false}}}}));
    let mut repeated = Document::new(PolyMesh::default()).unwrap();
    repeated
        .apply_commands(
            "repeat",
            vec![Command::DefineProgram { program: parse(v) }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(repeated.mesh().faces.len(), 68);
    let mut v = base();
    v["steps"].as_array_mut().unwrap().truncate(4);
    v["steps"].as_array_mut().unwrap().push(json!({"name":"loft","action":{"kind":"loft_resources","sections":[{"profile":"section","origin":[0,0,0],"axis_u":[1,0,0],"axis_v":[0,1,0]},{"profile":"section","origin":[0,0,2],"axis_u":[1,0,0],"axis_v":[0,1,0]}],"material":4}}));
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "loft",
        vec![Command::DefineProgram { program: parse(v) }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.mesh().faces.is_empty());
}
#[test]
fn malformed_unused_resources_and_oversized_consumers_reject() {
    let k = 0.5522847498307936;
    let circle = [
        [
            [1., 0., 1e-100],
            [1., k, 1e-100],
            [k, 1., 1e-100],
            [0., 1., 1e-100],
        ],
        [
            [0., 1., 1e-100],
            [-k, 1., 1e-100],
            [-1., k, 1e-100],
            [-1., 0., 1e-100],
        ],
        [
            [-1., 0., 1e-100],
            [-1., -k, 1e-100],
            [-k, -1., 1e-100],
            [0., -1., 1e-100],
        ],
        [
            [0., -1., 1e-100],
            [k, -1., 1e-100],
            [1., -k, 1e-100],
            [1., 0., 1e-100],
        ],
    ];
    let spans = circle
        .into_iter()
        .map(|cp| json!({"control_points":cp,"segments":4}))
        .collect::<Vec<_>>();
    let p = parse(
        json!({"version":1,"parameters":{},"steps":[{"name":"unused","action":{"kind":"define_closed_curve","spans":spans}}]}),
    );
    assert_unused_resource_rejection_is_atomic(p);
    let mut v = base();
    v["steps"].as_array_mut().unwrap().truncate(2);
    v["steps"][1]["action"]["edit"]["at"]["t"] = json!(1e-100);
    assert_unused_resource_rejection_is_atomic(parse(v));
    let mut v = base();
    v["steps"][0]["action"]["spans"] = json!([]);
    assert!(parse(v).validate().is_err());
    let mut v = base();
    v["steps"][1]["action"]["curve"] = json!("missing");
    assert!(parse(v).validate().is_err());
    let mut v = base();
    v["steps"][1]["action"]["edit"]["at"]["t"] = json!(1);
    assert!(parse(v).validate().is_err());
    let mut v = base();
    v["steps"][0]["action"]["kind"] = json!("define_closed_curve");
    assert!(parse(v).validate().is_err());
    let mut v = base();
    v["steps"].as_array_mut().unwrap().push(
        json!({"name":"too_many","action":{"kind":"loft_resources","sections":[],"material":0}}),
    );
    assert!(parse(v).validate().is_err());
}

fn assert_unused_resource_rejection_is_atomic(p: Program) {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let history = d.history();
    let error = d
        .apply_commands(
            "unused-underflow",
            vec![Command::DefineProgram { program: p }],
            &mut Reference,
        )
        .unwrap_err();
    assert!(error.to_string().contains("outside f32 range"), "{error}");
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.history(), history);
}
