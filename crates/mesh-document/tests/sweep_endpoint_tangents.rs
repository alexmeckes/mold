use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "endpoint-tangents-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
    }
}
fn definition(resources: bool, controlled: bool) -> Program {
    let profile = json!({"kind":"rectangle","center":[0,0],"size":[0.25,0.25]});
    let mut steps = if resources {
        vec![
            json!({"name":"route","action":{"kind":"define_path","points":[[0,0,0],[0,0,2],[0,0,4]]}}),
            json!({"name":"profile","action":{"kind":"define_profile","outer":profile,"holes":[]}}),
            json!({"name":"tube","action":{"kind":"sweep_path_resources","path":"route","profile":"profile","up":[0,1,0],"capped":true,"material":0}}),
        ]
    } else {
        vec![
            json!({"name":"profile","action":{"kind":"profile","outer":profile,"holes":[]}}),
            json!({"name":"tube","action":{"kind":"edit","target":{"source":{"kind":"output","step":"profile","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"sweep","path":[[0,0,0],[0,0,2],[0,0,4]],"initial_up":[0,1,0],"twist_degrees":0}}}),
        ]
    };
    if controlled {
        let action = &mut steps.last_mut().unwrap()["action"];
        let controls = if resources {
            action
        } else {
            &mut action["operation"]
        };
        controls["start_tangent"] =
            json!([{"parameter":"lean","scale":1.0000000000000002,"offset":1e-17},0,1]);
        controls["end_tangent"] = json!([0, 0, 1]);
    }
    serde_json::from_value(json!({"version":1,"parameters":{"lean":{"value":0.10000000000000002,"min":0,"max":0.5}},"steps":steps})).unwrap()
}
fn cap_normal(document: &Document, role: &str) -> [f64; 3] {
    let face = document.resolve_faces(&format!("tube.{role}")).unwrap()[0];
    let points = &document.mesh().faces[&face].vertices;
    let p = |i: usize| document.mesh().vertices[&points[i]].map(f64::from);
    let a = p(0);
    let b = p(1);
    let c = p(2);
    let u = std::array::from_fn::<_, 3, _>(|i| b[i] - a[i]);
    let v = std::array::from_fn::<_, 3, _>(|i| c[i] - a[i]);
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let length = n.iter().map(|x| x * x).sum::<f64>().sqrt();
    n.map(|x| x / length)
}
fn assert_start(document: &Document, lean: f64) {
    let represented = (lean * 1.0000000000000002 + 1e-17) as f32;
    let length = (1. + f64::from(represented).powi(2)).sqrt();
    let expected = [-f64::from(represented) / length, 0., -1. / length];
    for (actual, expected) in cap_normal(document, "start_cap").into_iter().zip(expected) {
        assert!((actual - expected).abs() < 2e-6, "{actual} vs {expected}");
    }
    for (actual, expected) in cap_normal(document, "end_cap")
        .into_iter()
        .zip([0., 0., 1.])
    {
        assert!((actual - expected).abs() < 2e-6);
    }
}

#[test]
fn authored_endpoint_tangents_regenerate_parameters_and_reopen_losslessly() {
    for resources in [false, true] {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        let mut executor = Reference::default();
        let program = definition(resources, true);
        let authored = serde_json::to_value(&program).unwrap();
        document
            .apply_commands(
                "define",
                vec![Command::DefineProgram { program }],
                &mut executor,
            )
            .unwrap();
        assert_start(&document, 0.10000000000000002);
        assert_eq!(
            serde_json::to_value(&document.content().program.as_ref().unwrap().definition).unwrap(),
            authored
        );
        let before = document.content().clone();
        let prepared = document
            .prepare_commands(
                "lean",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("lean".into(), 0.2)]),
                }],
                &mut executor,
            )
            .unwrap();
        assert_eq!(document.content(), &before);
        document.commit(prepared).unwrap();
        assert_start(&document, 0.2);
        let changed = document.content().clone();
        let calls = executor.calls;
        assert!(
            document
                .apply_commands(
                    "bad-bound",
                    vec![Command::SetParameters {
                        values: BTreeMap::from([("lean".into(), 0.75)])
                    }],
                    &mut executor
                )
                .is_err()
        );
        assert_eq!(executor.calls, calls);
        assert_eq!(document.content(), &changed);
        let restored = Document::from_json(&document.to_json().unwrap()).unwrap();
        assert_eq!(restored.content(), document.content());
        assert_start(&restored, 0.2);
        document.undo().unwrap();
        assert_eq!(document.content(), &before);
        document.redo().unwrap();
        assert_eq!(document.content(), &changed);
    }
}

#[test]
fn omitted_endpoint_controls_keep_legacy_serde_and_mesh_and_invalid_lowering_is_atomic() {
    for resources in [false, true] {
        let legacy = definition(resources, false);
        let plain = serde_json::to_value(&legacy).unwrap();
        assert!(!plain.to_string().contains("start_tangent"));
        assert!(!plain.to_string().contains("end_tangent"));
        let mut explicit = plain.clone();
        let action = &mut explicit["steps"]
            .as_array_mut()
            .unwrap()
            .last_mut()
            .unwrap()["action"];
        let controls = if resources {
            action
        } else {
            &mut action["operation"]
        };
        controls["start_tangent"] = Value::Null;
        controls["end_tangent"] = Value::Null;
        let explicit: Program = serde_json::from_value(explicit).unwrap();
        assert_eq!(serde_json::to_value(&explicit).unwrap(), plain);
        let mut a = Document::new(PolyMesh::default()).unwrap();
        let mut b = Document::new(PolyMesh::default()).unwrap();
        a.apply_commands(
            "legacy",
            vec![Command::DefineProgram { program: legacy }],
            &mut Reference::default(),
        )
        .unwrap();
        b.apply_commands(
            "explicit-none",
            vec![Command::DefineProgram { program: explicit }],
            &mut Reference::default(),
        )
        .unwrap();
        assert_eq!(a.mesh(), b.mesh());
        for tangent in [
            json!([0, 0, 0]),
            json!([0, 0, -1]),
            json!([1e-50, 0, 1]),
            json!([1e300, 0, 1]),
        ] {
            let mut bad = serde_json::to_value(definition(resources, true)).unwrap();
            let action = &mut bad["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"];
            let controls = if resources {
                action
            } else {
                &mut action["operation"]
            };
            controls["start_tangent"] = tangent;
            let before = a.content().clone();
            assert!(
                a.prepare_commands(
                    "invalid",
                    vec![Command::ReplaceProgram {
                        program: serde_json::from_value(bad).unwrap()
                    }],
                    &mut Reference::default()
                )
                .is_err()
            );
            assert_eq!(a.content(), &before);
        }
    }
}

#[test]
fn endpoint_control_discovery_routes_direct_selection_and_scalar_program_forms() {
    for operation in ["sweep", "open_path_sweep", "sweep_path_resources"] {
        let description = schema::describe_operation(operation).unwrap();
        let text = description.to_string();
        assert!(text.contains("start_tangent"));
        assert!(text.contains("end_tangent"));
        assert!(text.contains("sampled_open_sweep_tangents_v1"));
    }
}
