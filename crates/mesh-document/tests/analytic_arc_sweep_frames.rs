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
        "analytic-arc-frames-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
    }
}
fn definition(angle: f64, analytic: bool) -> Program {
    let mut value = json!({"version":1,"parameters":{"angle":{"value":angle,"min":-180,"max":180}},"steps":[
        {"name":"route","action":{"kind":"define_arc","center":[0,0,0],"normal":[0,0,1],"start_direction":[1,0,0],"radius":0.5,"sweep_degrees":{"parameter":"angle"},"segments_per_quarter":8}},
        {"name":"section","action":{"kind":"define_profile","outer":{"kind":"circle","center":[0,0],"radius":0.1,"segments":8},"holes":[{"name":"bore","shape":{"kind":"circle","center":[0,0],"radius":0.07,"segments":8}}]}},
        {"name":"tube","action":{"kind":"sweep_path_resources","path":"route","profile":"section","up":[0,0,1],"capped":true,"material":0}}
    ]});
    if analytic {
        value["steps"][2]["action"]["endpoint_frames"] = json!("analytic_arc");
    }
    serde_json::from_value(value).unwrap()
}
fn check_caps(content: &Content, degrees: f64) {
    for (role, theta, outward) in [
        ("start_cap", 0., -1.),
        ("end_cap", degrees.to_radians(), 1.),
    ] {
        let entity = content.outputs[&format!("tube.{role}")].entities[0];
        let EntityRef::Face(id) = entity else {
            panic!("not a face")
        };
        let face = &content.mesh.faces[&id];
        assert_eq!(face.hole_names, ["bore"]);
        let center = [0.5 * theta.cos(), 0.5 * theta.sin(), 0.];
        let tangent = [
            -degrees.signum() * theta.sin(),
            degrees.signum() * theta.cos(),
            0.,
        ];
        let points = face
            .vertices
            .iter()
            .map(|id| content.mesh.vertices[id].map(f64::from))
            .collect::<Vec<_>>();
        for (index, point) in points.iter().enumerate() {
            let delta: [f64; 3] = std::array::from_fn(|k| point[k] - center[k]);
            assert!(
                delta
                    .iter()
                    .zip(tangent)
                    .map(|(a, b)| a * b)
                    .sum::<f64>()
                    .abs()
                    < 2e-7
            );
            let radius = if index < 8 { 0.1 } else { 0.07 };
            assert!((delta.iter().map(|x| x * x).sum::<f64>().sqrt() - radius).abs() < 2e-7);
        }
        let mut normal = [0.; 3];
        for (a, b) in points[..8].iter().zip(points[..8].iter().cycle().skip(1)) {
            for k in 0..3 {
                normal[k] += a[(k + 1) % 3] * b[(k + 2) % 3] - a[(k + 2) % 3] * b[(k + 1) % 3];
            }
        }
        let length = normal.iter().map(|x| x * x).sum::<f64>().sqrt();
        assert!(
            outward * normal.iter().zip(tangent).map(|(a, b)| a * b).sum::<f64>() / length
                > 1. - 1e-10
        );
    }
}
fn build(program: Program) -> Document {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "define",
            vec![Command::DefineProgram { program }],
            &mut Reference::default(),
        )
        .unwrap();
    document
}

#[test]
fn analytic_arc_frames_follow_angle_only_edits_and_signed_fractional_endpoints() {
    let mut document = build(definition(90., true));
    check_caps(document.content(), 90.);
    let before = document.content().clone();
    let mut executor = Reference::default();
    let commands = vec![Command::SetParameters {
        values: BTreeMap::from([("angle".into(), 135.)]),
    }];
    let pending = document
        .prepare_commands("angle-only", commands.clone(), &mut executor)
        .unwrap();
    assert_eq!(document.content(), &before);
    check_caps(pending.preview(), 135.);
    document.commit(pending).unwrap();
    check_caps(document.content(), 135.);
    let replay = document
        .apply_commands("angle-only", commands, &mut executor)
        .unwrap();
    assert!(replay.replayed);
    let restored = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert_eq!(restored.content(), document.content());
    check_caps(restored.content(), 135.);
    for angle in [137.25, -90., -135., -112.3] {
        check_caps(build(definition(angle, true)).content(), angle);
    }
}

#[test]
fn analytic_arc_frames_lower_the_same_authored_f64_source_as_explicit_axes() {
    // Just past the 45-degree sampling station, the tiny final chord cannot
    // retain its direction at f32 precision. Keep that case as a rejection.
    assert!(
        definition(45.00000200000001, true)
            .inspect_path("route", &[])
            .is_err()
    );
    let angle = 47.00000200000001;
    let analytic = definition(angle, true);
    let arc = mesh_model::authored_path::circular_arc_with_tangents(
        [0.; 3],
        [0., 0., 1.],
        [1., 0., 0.],
        0.5,
        angle,
        8,
    )
    .unwrap();
    assert_ne!(angle, (angle as f32) as f64);
    assert_eq!(
        analytic.inspect_path("route", &[]).unwrap().points,
        arc.path.points
    );
    let mut manual = serde_json::to_value(&analytic).unwrap();
    let tube = &mut manual["steps"][2]["action"];
    tube.as_object_mut().unwrap().remove("endpoint_frames");
    tube["start_tangent"] = json!(arc.start_tangent);
    tube["end_tangent"] = json!(arc.end_tangent);
    let document = build(analytic);
    assert_eq!(
        document
            .content()
            .program
            .as_ref()
            .unwrap()
            .definition
            .parameters["angle"]
            .value
            .to_bits(),
        angle.to_bits()
    );
    assert_eq!(
        document.mesh(),
        build(serde_json::from_value(manual).unwrap()).mesh()
    );
}

#[test]
fn analytic_arc_frames_reject_conflicts_unsupported_sources_and_precision_loss_atomically() {
    let original = serde_json::to_value(definition(90., true)).unwrap();
    let mut cases = vec![];
    for key in ["start_tangent", "end_tangent"] {
        let mut case = original.clone();
        case["steps"][2]["action"][key] = json!([0, 1, 0]);
        cases.push(case);
    }
    for source in [
        json!({"kind":"define_path","points":[[0,0,0],[1,0,0]]}),
        json!({"kind":"define_helix","radius":0.5,"pitch":1,"turns":0.25,"segments_per_turn":16}),
    ] {
        let mut case = original.clone();
        case["steps"][0]["action"] = source;
        cases.push(case);
    }
    let mut derived = original.clone();
    derived["steps"][0]["name"] = json!("original");
    derived["steps"].as_array_mut().unwrap().insert(1,json!({"name":"route","action":{"kind":"derive_path","path":"original","edit":{"kind":"trim","start":0,"end":0.5}}}));
    cases.push(derived);
    let mut sampled = original.clone();
    sampled["steps"][0] = json!({"name":"curve","action":{"kind":"define_curve","spans":[{"control_points":[[0,0,0],[1,0,0],[2,0,0],[3,0,0]],"segments":4}]}});
    sampled["steps"].as_array_mut().unwrap().insert(
        1,
        json!({"name":"route","action":{"kind":"sample_curve_path","curve":"curve"}}),
    );
    cases.push(sampled);
    let mut joined = original.clone();
    joined["steps"][0] =
        json!({"name":"first","action":{"kind":"define_path","points":[[0,0,0],[1,0,0]]}});
    joined["steps"].as_array_mut().unwrap().insert(
        1,
        json!({"name":"second","action":{"kind":"define_path","points":[[1,0,0],[2,0,0]]}}),
    );
    joined["steps"].as_array_mut().unwrap().insert(
        2,
        json!({"name":"route","action":{"kind":"join_paths","first":"first","second":"second"}}),
    );
    cases.push(joined);
    let mut forward = original.clone();
    forward["steps"].as_array_mut().unwrap().rotate_right(1);
    cases.push(forward);
    let mut lost = original.clone();
    lost["steps"][0]["action"]["center"] = json!([100000000, 0, 0]);
    cases.push(lost);
    let mut wrong_scope = original.clone();
    let body = wrong_scope["steps"].as_array_mut().unwrap().split_off(1);
    wrong_scope["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"body","action":{"kind":"body","steps":body,"outputs":{}}}));
    cases.push(wrong_scope);
    for case in cases {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        let before = document.content().clone();
        let mut executor = Reference::default();
        let program = serde_json::from_value(case).unwrap();
        assert!(
            document
                .prepare_commands(
                    "invalid",
                    vec![Command::DefineProgram { program }],
                    &mut executor
                )
                .is_err()
        );
        assert_eq!(document.content(), &before);
        assert_eq!(document.revision(), 0);
    }
}

#[test]
fn omitted_analytic_policy_keeps_default_serde_mesh_and_discovery_routes() {
    let program = definition(90., false);
    let legacy = serde_json::to_value(&program).unwrap();
    assert!(!legacy.to_string().contains("endpoint_frames"));
    let mut explicit = legacy.clone();
    explicit["steps"][2]["action"]["endpoint_frames"] = Value::Null;
    let explicit: Program = serde_json::from_value(explicit).unwrap();
    assert_eq!(serde_json::to_value(&explicit).unwrap(), legacy);
    assert_eq!(build(program).mesh(), build(explicit).mesh());
    let description = schema::describe_operation("sweep_path_resources")
        .unwrap()
        .to_string();
    assert!(description.contains("analytic_arc"));
    assert!(description.contains("analytic_arc_sweep_frames_v1"));
    let direct = serde_json::from_value::<mesh_model::Operation>(
        json!({"kind":"open_path_sweep","parameters":{"profile":{"outer":{"kind":"rectangle","center":[0,0],"size":[1,1]},"holes":[]},"path":[[0,0,0],[1,0,0]],"initial_up":[0,0,1],"twist_degrees":0,"material":0,"endpoint_frames":"analytic_arc"}}),
    );
    assert!(direct.is_err());
}
