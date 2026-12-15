use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::json;
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "catenary-document-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        mesh_model::evaluate_reference(plan).map_err(|error| error.to_string())
    }
}
fn definition(sweep: bool) -> Program {
    let mut steps = vec![
        json!({"name":"cable","action":{"kind":"define_catenary","start":[-1,0,0],"end":[1,0,0],"gravity_direction":[0,0,-1],"length":{"parameter":"length"},"segments":32,"max_chord_deficit":0.001}}),
    ];
    if sweep {
        steps.extend([
            json!({"name":"profile","action":{"kind":"define_profile","outer":{"kind":"circle","center":[0,0],"radius":0.025,"segments":8},"holes":[]}}),
            json!({"name":"tube","action":{"kind":"sweep_path_resources","path":"cable","profile":"profile","up":[0,1,0],"capped":true,"material":0}}),
        ]);
    }
    serde_json::from_value(json!({"version":1,"parameters":{"length":{"value":2.200000000000001,"min":2,"max":3}},"steps":steps})).unwrap()
}
fn chord_sum(points: &[[f64; 3]]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            (0..3)
                .map(|k| (pair[1][k] - pair[0][k]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .sum()
}
#[test]
fn catenary_named_path_keeps_authored_f64_chords_and_parameter_edits() {
    let program = definition(false);
    let original = program.inspect_path("cable", &[]).unwrap();
    assert_eq!(original.points.len(), 33);
    assert_eq!(original.points[0], [-1., 0., 0.]);
    assert_eq!(original.points[32], [1., 0., 0.]);
    assert!(original.points[16][2] < 0.);
    assert_eq!(original.length, chord_sum(&original.points));
    assert!(original.length < 2.200000000000001);
    assert!(2.200000000000001 - original.length <= 0.001);
    for i in 0..33 {
        assert!((original.points[i][0] + original.points[32 - i][0]).abs() < 1e-12);
        assert!((original.points[i][2] - original.points[32 - i][2]).abs() < 1e-12);
    }
    let expected = mesh_model::catenary::path(
        [-1., 0., 0.],
        [1., 0., 0.],
        [0., 0., -1.],
        2.200000000000001,
        32,
        0.001,
    )
    .unwrap();
    assert_eq!(original.points, expected.points);
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let mut executor = Reference::default();
    document
        .apply_commands(
            "define",
            vec![Command::DefineProgram { program }],
            &mut executor,
        )
        .unwrap();
    assert!(document.mesh().vertices.is_empty());
    assert_eq!(executor.calls, 0);
    let before = document.content().clone();
    let commands = vec![Command::SetParameters {
        values: BTreeMap::from([("length".into(), 2.4)]),
    }];
    let pending = document
        .prepare_commands("slack", commands.clone(), &mut executor)
        .unwrap();
    let prospective = pending
        .preview()
        .program
        .as_ref()
        .unwrap()
        .definition
        .inspect_path("cable", &[])
        .unwrap();
    assert!(prospective.points[16][2] < original.points[16][2]);
    assert_eq!(document.content(), &before);
    document.commit(pending).unwrap();
    let saved = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert_eq!(saved.content(), document.content());
    assert!(
        document
            .apply_commands("slack", commands, &mut executor)
            .unwrap()
            .replayed
    );
    document.undo().unwrap();
    assert_eq!(document.content(), &before);
    document.redo().unwrap();
    assert_eq!(document.content(), saved.content());
}
#[test]
fn catenary_path_sweeps_derives_and_respects_existing_consumer_budget() {
    let mut document = Document::new(PolyMesh::default()).unwrap();
    let mut executor = Reference::default();
    document
        .apply_commands(
            "tube",
            vec![Command::DefineProgram {
                program: definition(true),
            }],
            &mut executor,
        )
        .unwrap();
    assert!(!document.mesh().faces.is_empty());
    assert!(executor.calls > 0);
    mesh_model::validate(document.mesh()).unwrap();
    let mut value = serde_json::to_value(definition(false)).unwrap();
    value["steps"].as_array_mut().unwrap().push(json!({"name":"trimmed","action":{"kind":"derive_path","path":"cable","edit":{"kind":"trim","start":0.1,"end":1.9}}}));
    let derived: Program = serde_json::from_value(value).unwrap();
    let report = derived.inspect_path("trimmed", &[]).unwrap();
    assert!((report.length - 1.8).abs() < 1e-12);
    let contract = schema::program_resource_contracts();
    let limits = &contract["sweep_path_resources"]["path_station_limits"];
    assert_eq!(limits["minimum"], *mesh_model::sweep::PATH_STATIONS.start());
    assert_eq!(limits["maximum"], *mesh_model::sweep::PATH_STATIONS.end());
    assert_eq!(limits["implicit_resampling"], false);
    let original = document.content().clone();
    for (segments, should_fit) in [(63, true), (64, false), (128, false)] {
        let mut value = serde_json::to_value(definition(true)).unwrap();
        value["steps"][0]["action"]["segments"] = json!(segments);
        let program: Program = serde_json::from_value(value).unwrap();
        assert_eq!(
            program.inspect_path("cable", &[]).unwrap().points.len(),
            segments + 1
        );
        let outcome = document.prepare_commands(
            "consumer-limit",
            vec![Command::ReplaceProgram { program }],
            &mut executor,
        );
        assert_eq!(
            outcome.is_ok(),
            should_fit,
            "source has {segments} intervals"
        );
        assert_eq!(document.content(), &original);
    }
}
#[test]
fn invalid_unused_catenaries_reject_without_publication_or_tolerance_changes() {
    let original = serde_json::to_value(definition(false)).unwrap();
    let mut cases = vec![];
    for (field, value) in [
        ("length", json!(2.0)),
        ("length", json!(5.0)),
        ("gravity_direction", json!([0, 0, 0])),
        ("gravity_direction", json!([1, 0, 0])),
        ("segments", json!(1)),
        ("segments", json!(513)),
        ("max_chord_deficit", json!(0)),
        ("max_chord_deficit", json!(1e-12)),
    ] {
        let mut case = original.clone();
        case["steps"][0]["action"][field] = value;
        cases.push(case);
    }
    let mut lost = original.clone();
    lost["steps"][0]["action"]["start"] = json!([100000000, 0, 0]);
    lost["steps"][0]["action"]["end"] = json!([100000002, 0, 0]);
    cases.push(lost);
    for case in cases {
        let mut document = Document::new(PolyMesh::default()).unwrap();
        let before = document.content().clone();
        let mut executor = Reference::default();
        assert!(
            document
                .prepare_commands(
                    "bad",
                    vec![Command::DefineProgram {
                        program: serde_json::from_value(case).unwrap()
                    }],
                    &mut executor
                )
                .is_err()
        );
        assert_eq!(document.content(), &before);
        assert_eq!(document.revision(), 0);
        assert_eq!(executor.calls, 0);
    }
}
#[test]
fn catenary_discovery_publishes_program_only_shape_and_actual_chord_semantics() {
    let description = schema::describe_operation("define_catenary").unwrap();
    let text = description.to_string();
    for field in [
        "start",
        "end",
        "gravity_direction",
        "length",
        "segments",
        "max_chord_deficit",
        "catenary_paths_v1",
    ] {
        assert!(text.contains(field), "{field}");
    }
    assert!(text.contains("program_action_only"));
    let program = definition(false);
    let encoded = serde_json::to_value(&program).unwrap();
    assert_eq!(
        serde_json::from_value::<Program>(encoded.clone()).unwrap(),
        program
    );
    assert_eq!(
        encoded["steps"][0]["action"]["length"],
        json!({"parameter":"length","scale":1.0,"offset":0.0})
    );
    assert_eq!(
        program.parameters["length"].value.to_bits(),
        2.200000000000001f64.to_bits()
    );
    let wrong = serde_json::from_value::<mesh_model::Operation>(
        json!({"kind":"define_catenary","start":[-1,0,0],"end":[1,0,0],"gravity_direction":[0,0,-1],"length":2.2,"segments":32,"max_chord_deficit":0.001}),
    );
    assert!(wrong.is_err());
}
