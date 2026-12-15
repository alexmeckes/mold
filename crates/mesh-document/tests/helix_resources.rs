//! Helix resources retain authored f64 controls on the CPU reference executor.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "helix-resources-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}

fn program(extra_steps: Vec<Value>) -> Program {
    let mut steps = vec![json!({"name":"coil","action":{
        "kind":"define_helix", "radius":{"parameter":"radius"},
        "pitch":3,"turns":1.25,"segments_per_turn":8,
        "origin":[10,20,30]
    }})];
    steps.extend(extra_steps);
    serde_json::from_value(json!({"version":1,"parameters":{
        "radius":{"value":2.000000000000007,"min":0,"max":4}
    },"steps":steps}))
    .unwrap()
}

#[test]
fn ordinary_helix_inspection_retains_f64_and_can_feed_path_derivation() {
    let p = program(vec![json!({"name":"trimmed","action":{
        "kind":"derive_path","path":"coil","edit":{"kind":"trim","start":0,"end":1}
    }})]);
    let report = p.inspect_path("coil", &[0.]).unwrap();
    assert_eq!(report.points.len(), 11);
    assert_eq!(report.points[0], [10. + 2.000000000000007, 20., 30.]);
    assert_eq!(report.points[10], [10., 20. + 2.000000000000007, 33.75]);
    assert_eq!(report.samples[0].position, report.points[0]);
    let trimmed = p.inspect_path("trimmed", &[]).unwrap();
    assert_eq!(trimmed.points[0], report.points[0]);
    assert!((trimmed.length - 1.).abs() < 1e-12);
}

#[test]
fn helix_only_program_replays_and_failed_parameter_edit_is_atomic() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "helix",
        vec![Command::DefineProgram {
            program: program(vec![]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(d.mesh().vertices.is_empty());
    d.apply_commands(
        "radius",
        vec![Command::SetParameters {
            values: BTreeMap::from([("radius".into(), 3.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let history = d.history();
    assert!(
        d.apply_commands(
            "collapsed",
            vec![Command::SetParameters {
                values: BTreeMap::from([("radius".into(), 0.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert_eq!(d.history(), history);
    for text in [d.to_json().unwrap(), d.to_current_json().unwrap()] {
        let restored = Document::from_json(&text).unwrap();
        assert_eq!(restored.content(), &before);
        assert_eq!(
            restored
                .content()
                .program
                .as_ref()
                .unwrap()
                .definition
                .inspect_path("coil", &[])
                .unwrap()
                .points[0],
            [13., 20., 30.]
        );
    }
}

#[test]
fn helix_resources_reject_forward_and_wrong_kind_references() {
    let mut forward = serde_json::to_value(program(vec![])).unwrap();
    forward["steps"].as_array_mut().unwrap().insert(
        0,
        json!({"name":"derived","action":{
            "kind":"derive_path","path":"coil","edit":{"kind":"trim","start":0,"end":1}
        }}),
    );
    let forward: Program = serde_json::from_value(forward).unwrap();
    assert!(forward.validate().is_err());
    let wrong = program(vec![json!({"name":"wrong","action":{
        "kind":"sample_curve_path","curve":"coil"
    }})]);
    assert!(wrong.validate().is_err());
}

#[test]
fn helix_resource_rejects_eroded_radius_or_rise_at_the_ordinary_boundary() {
    for origin in [[1e7, 0., 0.], [0., 0., 1e7]] {
        let mut spec = serde_json::to_value(program(vec![])).unwrap();
        spec["steps"][0]["action"]["origin"] = json!(origin);
        let p: Program = serde_json::from_value(spec).unwrap();
        let error = p.validate().unwrap_err().to_string();
        assert!(error.contains("ordinary mesh coordinates"), "{error}");
    }
}
