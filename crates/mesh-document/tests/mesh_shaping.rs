use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn target(kind: &str, query: Value, count: usize) -> Value {
    json!({"source":{"kind":"query","query":query},"entity_kind":kind,"min_count":count,"max_count":count})
}
fn cases() -> Vec<(Value, Value, &'static str, f64, f64)> {
    let vertices = target(
        "vertex",
        json!({"kind":"vertex_bounds","min":[-1,-1,0],"max":[1,1,0]}),
        4,
    );
    let edges = target(
        "edge",
        json!({"kind":"edge_bounds","min":[-1,-1,0],"max":[1,1,0],"mode":"contained"}),
        4,
    );
    let top = target(
        "edge",
        json!({"kind":"edge_bounds","min":[-1,1,0],"max":[1,1,0],"mode":"contained"}),
        1,
    );
    let pin = target(
        "vertex",
        json!({"kind":"vertex_bounds","min":[-1,-1,0],"max":[-1,-1,0]}),
        1,
    );
    vec![
        (
            vertices,
            json!({"kind":"shrink_fatten","distance":{"parameter":"value"},"normal_mode":"angle_weighted"}),
            "value",
            0.1,
            0.2,
        ),
        (
            edges.clone(),
            json!({"kind":"circularize_loop","center":[0,0,0],"normal":[0,0,1],"axis":[1,0,0],"radii":[{"parameter":"value"},2],"strength":1}),
            "value",
            2.,
            2.5,
        ),
        (
            edges,
            json!({"kind":"space_loop","pins":pin,"strength":{"parameter":"value"}}),
            "value",
            0.5,
            1.,
        ),
        (
            top,
            json!({"kind":"spin_extrude","center":[0,0,0],"axis":[1,0,0],"angle_degrees":{"parameter":"value"},"axial_distance":0,"segments":4}),
            "value",
            45.,
            90.,
        ),
    ]
}
#[test]
fn all_shaping_programs_regenerate_replay_and_continue_after_native_load() {
    for (target, operation, name, initial, changed) in cases() {
        let kind = operation["kind"].as_str().unwrap().to_string();
        let mut doc = Document::new(plane()).unwrap();
        let program: Program=serde_json::from_value(json!({"version":1,"parameters":{name:{"value":initial,"min":0,"max":180}},"steps":[{"name":"shape","action":{"kind":"edit","target":target,"operation":operation}}]})).unwrap();
        let commands = vec![Command::DefineProgram { program }];
        let before = doc.content().clone();
        let revision = doc.revision();
        let prepared = doc
            .prepare_commands(format!("define-{kind}"), commands.clone(), &mut Reference)
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), revision);
        let initial_content = prepared.preview().clone();
        doc.commit(prepared).unwrap();
        assert_eq!(doc.content(), &initial_content);
        assert!(
            doc.apply_commands(format!("define-{kind}"), commands, &mut Reference)
                .unwrap()
                .replayed
        );
        let update = vec![Command::SetParameters {
            values: BTreeMap::from([(name.into(), changed)]),
        }];
        let mut reopened = Document::from_json(&doc.to_json().unwrap()).unwrap();
        doc.apply_commands("resize", update.clone(), &mut Reference)
            .unwrap();
        reopened
            .apply_commands("resize", update, &mut Reference)
            .unwrap();
        assert_eq!(reopened.content(), doc.content());
        if kind == "shrink_fatten" {
            assert!(doc.mesh().vertices.values().all(|p| p[2] == changed as f32));
        }
        if kind == "circularize_loop" {
            for p in doc.mesh().vertices.values() {
                assert!(
                    ((p[0] as f64 / changed).powi(2) + (p[1] as f64 / 2.).powi(2) - 1.).abs()
                        < 1e-6
                );
            }
        }
        if kind == "space_loop" {
            assert_eq!(doc.mesh(), &plane());
            assert_eq!(
                doc.content().outputs["shape.vertices.pins"].entities.len(),
                1
            );
        }
        if kind == "spin_extrude" {
            assert_eq!(doc.mesh().faces.len(), 5);
            assert_eq!(
                doc.content().outputs["shape.edges.frontier"].entities.len(),
                1
            );
        }
        let updated = doc.content().clone();
        let revision = doc.revision();
        assert!(
            doc.apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: BTreeMap::from([(name.into(), 0.)])
                }],
                &mut Reference
            )
            .is_err(),
            "{kind}"
        );
        assert_eq!(doc.content(), &updated);
        assert_eq!(doc.revision(), revision);
        doc.undo().unwrap();
        assert_eq!(doc.content(), &initial_content);
        doc.redo().unwrap();
        assert_eq!(doc.content(), &updated);
    }
}
#[test]
fn shaping_selection_wrappers_and_late_failure_are_atomic() {
    for (target, operation, _, initial, _) in cases() {
        let kind = operation["kind"].as_str().unwrap().to_string();
        let mut doc = Document::new(plane()).unwrap();
        let target: program::Target = serde_json::from_value(target).unwrap();
        // Queries are resolved by the public query API before a selection command.
        let program::Source::Query { query } = target.source else {
            unreachable!()
        };
        let found = queries::evaluate(doc.mesh(), &query).unwrap();
        doc.set_selection(
            "primary",
            target.entity_kind,
            found
                .vertices
                .iter()
                .map(|v| v.0)
                .chain(found.edges.iter().map(|e| e.0))
                .chain(found.faces.iter().map(|f| f.0))
                .collect(),
        )
        .unwrap();
        let pin = *doc
            .mesh()
            .vertices
            .iter()
            .find(|(_, p)| **p == [-1., -1., 0.])
            .unwrap()
            .0;
        doc.set_selection("pin", EntityKind::Vertex, vec![pin.0])
            .unwrap();
        let mut operation = operation;
        for field in ["distance", "strength", "angle_degrees"] {
            if operation[field].is_object() {
                operation[field] = json!(initial);
            }
        }
        if kind == "circularize_loop" {
            operation["radii"] = json!([2, 2]);
        }
        if kind == "space_loop" {
            operation["pins"] = json!("$pin");
        }
        let operation: SelectionOperation = serde_json::from_value(operation).unwrap();
        let command = Command::ApplyToSelection {
            name: "$primary".into(),
            operation,
            output_prefix: Some("shape".into()),
        };
        let before = doc.content().clone();
        let revision = doc.revision();
        let invalid = Command::Operation {
            operation: Operation::ShrinkFatten {
                vertices: vec![],
                distance: 0.,
                normal_mode: shrink_fatten::NormalMode::AreaWeighted,
            },
            output_prefix: None,
        };
        assert!(
            doc.apply_commands("late", vec![command.clone(), invalid], &mut Reference)
                .is_err()
        );
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), revision);
        doc.apply_commands("ok", vec![command], &mut Reference)
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
    }
}
#[test]
fn pin_target_kind_count_dependency_and_resolution_are_checked() {
    let (target, mut operation, _, _, _) = cases().remove(2);
    operation["strength"] = json!(1);
    let valid = operation["pins"].clone();
    let mut wrong_kind = valid.clone();
    wrong_kind["entity_kind"] = json!("face");
    let mut wrong_count = valid.clone();
    wrong_count["max_count"] = json!(257);
    let mut wrong_dependency = valid.clone();
    wrong_dependency["source"] = json!({"kind":"output","step":"later","role":"vertices.moved"});
    let mut missing = valid.clone();
    missing["source"]["query"]["min"] = json!([9, 9, 9]);
    missing["source"]["query"]["max"] = json!([10, 10, 10]);
    for pins in [
        Value::Null,
        wrong_kind,
        wrong_count,
        wrong_dependency,
        missing,
    ] {
        let mut operation = operation.clone();
        operation["pins"] = pins;
        let program=serde_json::from_value(json!({"version":1,"parameters":{},"steps":[{"name":"space","action":{"kind":"edit","target":target,"operation":operation}}]})).unwrap();
        let mut doc = Document::new(plane()).unwrap();
        let before = doc.content().clone();
        assert!(
            doc.apply_commands(
                "bad-pins",
                vec![Command::DefineProgram { program }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(doc.content(), &before);
    }
}
