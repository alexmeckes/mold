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
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn cases() -> Vec<(PolyMesh, Value, Value, f64, f64)> {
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
    let faces = target(
        "face",
        json!({"kind":"normal","direction":[0,0,1],"min_dot":0.999}),
        1,
    );
    let corner = target(
        "vertex",
        json!({"kind":"vertex_bounds","min":[-1,-1,-1],"max":[-1,-1,-1]}),
        1,
    );
    vec![
        (
            plane(),
            edges,
            json!({"kind":"offset_edge_loop","distance":{"parameter":"value"},"miter_limit":4}),
            0.25,
            0.4,
        ),
        (
            plane(),
            faces,
            json!({"kind":"wireframe","width":{"parameter":"value"},"thickness":0.1}),
            0.2,
            0.3,
        ),
        (
            cube(),
            corner,
            json!({"kind":"rounded_bevel_vertices","width":{"parameter":"value"},"segments":4}),
            0.25,
            0.4,
        ),
        (
            plane(),
            vertices,
            json!({"kind":"spherize","center":[0,0,0],"radii":[2,2,2],"strength":{"parameter":"value"}}),
            0.5,
            1.,
        ),
    ]
}
#[test]
fn all_edge_frame_programs_regenerate_replay_and_continue_after_native_load() {
    for (base, target, operation, initial, changed) in cases() {
        let name = "value";
        let kind = operation["kind"].as_str().unwrap().to_string();
        let mut doc = Document::new(base).unwrap();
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
        assert_ne!(
            doc.mesh(),
            &initial_content.mesh,
            "{kind}: regeneration must move geometry"
        );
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
fn edge_frame_selection_wrappers_and_late_failure_are_atomic() {
    for (base, target, operation, initial, _) in cases() {
        let kind = operation["kind"].as_str().unwrap().to_string();
        let mut doc = Document::new(base).unwrap();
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
        let mut operation = operation;
        for field in ["distance", "strength", "width"] {
            if operation[field].is_object() {
                operation[field] = json!(initial);
            }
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
