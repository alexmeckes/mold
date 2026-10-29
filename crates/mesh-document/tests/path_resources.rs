//! Named sampled path contracts on the explicit CPU reference executor.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "path-resources-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn program(steps: Vec<Value>) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"length":{"value":4.000000000000001,"min":0,"max":8}},"steps":steps})).unwrap()
}
fn path() -> Value {
    json!({"name":"path","action":{"kind":"define_path","points":[[0,0,0],[{"parameter":"length"},0,0],[{"parameter":"length"},4,0]]}})
}
fn trimmed() -> Value {
    json!({"name":"trimmed","action":{"kind":"derive_path","path":"path","edit":{"kind":"trim","start":1,"end":6}}})
}
#[test]
fn named_paths_preserve_f64_distance_domains_and_recover_atomically() {
    let p = program(vec![
        path(),
        trimmed(),
        json!({"name":"rounded","action":{"kind":"derive_path","path":"path","edit":{"kind":"fillet","normal":[0,0,1],"radius":0.5,"intervals":4}}}),
    ]);
    let report = p.inspect_path("path", &[1., 5.]).unwrap();
    assert_eq!(
        report.points[1][0].to_bits(),
        4.000000000000001f64.to_bits()
    );
    assert_eq!(report.samples[0].position, [1., 0., 0.]);
    assert_eq!(p.inspect_path("trimmed", &[]).unwrap().length, 5.);
    assert!(p.inspect_path("rounded", &[]).unwrap().points.len() > 3);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    assert!(d.mesh().vertices.is_empty());
    let original = d.content().clone();
    d.apply_commands(
        "length",
        vec![Command::SetParameters {
            values: BTreeMap::from([("length".into(), 5.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let changed = d.content().clone();
    assert_ne!(original, changed);
    let revision = d.revision();
    let history = d.history();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: BTreeMap::from([("length".into(), 0.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &changed);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.history(), history);
    d.undo().unwrap();
    assert_eq!(d.content(), &original);
    d.redo().unwrap();
    assert_eq!(d.content(), &changed);
    for text in [d.to_json().unwrap(), d.to_current_json().unwrap()] {
        let loaded = Document::from_json(&text).unwrap();
        assert_eq!(loaded.content(), &changed);
        assert_eq!(
            loaded
                .content()
                .program
                .as_ref()
                .unwrap()
                .definition
                .inspect_path("path", &[1.])
                .unwrap()
                .samples[0]
                .position,
            [1., 0., 0.]
        );
    }
}
#[test]
fn wrong_kind_forward_scope_and_unused_lowering_fail_before_publication() {
    let cases = vec![
        vec![trimmed(), path()],
        vec![
            json!({"name":"unused","action":{"kind":"define_path","points":[[100000000,0,0],[100000001,0,0]]}}),
        ],
        vec![
            json!({"name":"profile","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[1,1]},"holes":[]}}),
            json!({"name":"sample","action":{"kind":"sample_curve_path","curve":"profile"}}),
        ],
        vec![
            path(),
            json!({"name":"body","action":{"kind":"body","steps":[trimmed()]}}),
        ],
        vec![
            path(),
            json!({"name":"joined","action":{"kind":"join_paths","first":"path","second":"path"}}),
        ],
    ];
    for steps in cases {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "bad",
                vec![Command::DefineProgram {
                    program: program(steps)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
#[test]
fn sampled_cubics_split_join_and_offset_are_composable() {
    let p = program(vec![
        json!({"name":"cubic","action":{"kind":"define_curve","spans":[{"control_points":[[0,0,0],[1,0,0],[2,0,0],[3,0,0]],"segments":4}]}}),
        json!({"name":"sampled","action":{"kind":"sample_curve_path","curve":"cubic"}}),
        json!({"name":"a","action":{"kind":"derive_path","path":"sampled","edit":{"kind":"split","distance":1.25,"side":"before"}}}),
        json!({"name":"b","action":{"kind":"derive_path","path":"sampled","edit":{"kind":"split","distance":1.25,"side":"after"}}}),
        json!({"name":"joined","action":{"kind":"join_paths","first":"a","second":"b"}}),
        json!({"name":"offset","action":{"kind":"derive_path","path":"joined","edit":{"kind":"offset","normal":[0,0,1],"distance":0.5,"join":{"kind":"miter","limit":4},"end":{"kind":"butt"}}}}),
    ]);
    assert_eq!(p.inspect_path("joined", &[]).unwrap().length, 3.);
    let offset = p.inspect_path("offset", &[]).unwrap();
    assert_eq!(offset.points.first().unwrap(), &[0., 0.5, 0.]);
    assert_eq!(offset.points.last().unwrap(), &[3., 0.5, 0.]);
}
#[test]
fn repeated_split_join_dependency_graph_has_bounded_resolution_work() {
    let mut steps = vec![path()];
    let mut source = "path".to_string();
    for i in 0..16 {
        let a = format!("before{i}");
        let b = format!("after{i}");
        let joined = format!("join{i}");
        for (name, side) in [(&a, "before"), (&b, "after")] {
            steps.push(json!({"name":name,"action":{"kind":"derive_path","path":source,"edit":{"kind":"split","distance":1,"side":side}}}));
        }
        steps.push(json!({"name":joined,"action":{"kind":"join_paths","first":a,"second":b}}));
        source = joined;
    }
    let error = program(steps).validate().unwrap_err().to_string();
    assert!(error.contains("4096 definition visits"), "{error}");
}
#[test]
fn sampled_path_consumers_generate_and_deform_named_meshes() {
    let p = program(vec![
        json!({"name":"rail","action":{"kind":"define_path","points":[[0,0,0],[4,0,0]]}}),
        json!({"name":"sweep_rail","action":{"kind":"define_path","points":[[0,10,0],[4,10,0]]}}),
        json!({"name":"profile","action":{"kind":"define_profile","outer":{"kind":"rectangle","center":[0,0],"size":[0.2,0.2]},"holes":[]}}),
        json!({"name":"cube","action":{"kind":"box","size":[2,2,2]}}),
        json!({"name":"swept","action":{"kind":"sweep_path_resources","path":"sweep_rail","profile":"profile","up":[0,0,1],"capped":true,"material":7}}),
        json!({"name":"deformed","action":{"kind":"edit","target":{"source":{"kind":"output","step":"cube","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6},"operation":{"kind":"path_deform_resource","path":"rail","params":{"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"target_up":[0,0,1],"source_domain":[-1,1],"length_policy":"stretch"}}}}),
    ]);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "consume",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.resolve_faces("$cube.faces").unwrap().len(), 6);
    assert!(d.mesh().faces.values().any(|f| f.material == 7));
    let restored = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(restored.content(), d.content());
}
#[test]
fn authored_path_workflow_fixture_builds_with_reference_executor() {
    let p: Program = serde_json::from_str(include_str!(
        "../../../docs/examples/path-shaping/program.json"
    ))
    .unwrap();
    p.validate().unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "workflow",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.mesh().faces.is_empty());
}
