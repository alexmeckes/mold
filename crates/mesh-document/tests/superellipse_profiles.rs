//! Superellipse programs and recovery through the explicit CPU reference executor.
use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use serde_json::json;
use std::collections::BTreeMap;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "superellipse-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn program(resource: bool) -> Program {
    let outer = json!({
        "kind": "superellipse", "center": [0, 0], "segments": 16,
        "width": {"parameter": "width"}, "height": 4, "exponent": {"parameter": "exponent"}
    });
    let opening = json!({
        "kind": "superellipse", "center": [0, 0], "segments": 8,
        "width": 1, "height": 0.5, "exponent": 3
    });
    let kind = if resource {
        "define_profile"
    } else {
        "profile"
    };
    let mut steps = vec![json!({
        "name": "section", "action": {
            "kind": kind, "outer": outer, "holes": [{"name": "opening", "shape": opening}]
        }
    })];
    if resource {
        steps.push(
            json!({"name":"plate","action":{"kind":"append_profile_resource","profile":"section"}}),
        );
    }
    serde_json::from_value(json!({
        "version": 1,
        "parameters": {
            "width": {"value": 6.000000000000001, "min": 0, "max": 10},
            "exponent": {"value": 4, "min": 1, "max": 9}
        },
        "steps": steps
    }))
    .unwrap()
}

#[test]
fn superellipse_profiles_and_resources_replay_and_reject_invalid_edits_atomically() {
    for resource in [false, true] {
        let p = program(resource);
        if resource {
            let report = p.inspect_profile("section").unwrap();
            assert_eq!(report.source.outer.points[0], [3.0000000000000004, 0.]);
            assert_eq!(report.source.holes[0].name, "opening");
        }
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "profile",
            vec![Command::DefineProgram { program: p }],
            &mut Reference,
        )
        .unwrap();
        assert!(
            d.mesh()
                .faces
                .values()
                .any(|f| f.hole_names.contains(&"opening".to_owned()))
        );
        let before = d.content().clone();
        d.apply_commands(
            "reshape",
            vec![Command::SetParameters {
                values: BTreeMap::from([("exponent".into(), 6.)]),
            }],
            &mut Reference,
        )
        .unwrap();
        let after = d.content().clone();
        assert_ne!(before.mesh, after.mesh);
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("exponent".into(), 9.)])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.revision(), revision);
        assert_eq!(d.content(), &after);
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &after);
        for text in [d.to_json().unwrap(), d.to_current_json().unwrap()] {
            let restored = Document::from_json(&text).unwrap();
            assert_eq!(restored.content(), &after);
            assert!(
                restored
                    .capabilities()
                    .contains(&"superellipse_profiles_v1".into())
            );
        }
    }
}
