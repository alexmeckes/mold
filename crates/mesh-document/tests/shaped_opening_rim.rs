use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference {
    calls: usize,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "shaped-opening-rim-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn program() -> Program {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../docs/examples/shaped-opening-rim.jsonl"
    ))
    .unwrap();
    serde_json::from_value(fixture["commands"][0]["program"].clone()).unwrap()
}
#[test]
fn multi_port_parameter_replay_native_undo_and_atomic_failed_replay() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply_commands(
        "program",
        vec![Command::DefineProgram { program: program() }],
        &mut r,
    )
    .unwrap();
    assert_eq!(d.output("access_rim.rim_faces").unwrap().entities.len(), 24);
    assert_eq!(d.output("vent_rim.rim_faces").unwrap().entities.len(), 32);
    assert!(d.capabilities().contains(&"shaped_opening_rims_v1".into()));
    let initial = d.content().clone();
    let commands = vec![Command::SetParameters {
        values: BTreeMap::from([("rim_width".into(), 0.14)]),
    }];
    d.apply_commands("resize", commands.clone(), &mut r)
        .unwrap();
    let resized = d.content().clone();
    assert_ne!(initial.mesh, resized.mesh);
    let calls = r.calls;
    assert!(
        d.apply_commands("resize", commands, &mut r)
            .unwrap()
            .replayed
    );
    assert_eq!(calls, r.calls);
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: BTreeMap::from([("rim_width".into(), 0.8)])
            }],
            &mut r
        )
        .is_err()
    );
    assert_eq!(d.content(), &resized);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    assert_eq!(d.content(), &initial);
    d.redo().unwrap();
    assert_eq!(d.content(), &resized);
    let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &resized);
    let schema = mesh_document::schema::bundle().to_string();
    assert!(schema.contains("shaped_opening_rim"));
    assert!(schema.contains("miter"));
}
#[test]
fn selection_route_and_required_corner_policy_are_explicit() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    let mut p = program();
    p.steps.truncate(2);
    d.apply_commands(
        "prism",
        vec![
            Command::DefineProgram { program: p },
            Command::BakeProgram {},
        ],
        &mut r,
    )
    .unwrap();
    d.apply_commands(
        "selection",
        vec![Command::SelectQuery {
            name: "mouth".into(),
            query: queries::Query::Normal {
                direction: [0., 0., 1.],
                min_dot: 0.999,
            },
        }],
        &mut r,
    )
    .unwrap();
    let command = |hole: &str| Command::ApplyToSelection {
        name: "mouth".into(),
        operation: SelectionOperation::ShapedOpeningRim {
            hole: hole.into(),
            width: 0.1,
            segments: 4,
            profile: opening_rim::Profile::Round,
            corners: opening_rim::Corners::Miter,
        },
        output_prefix: Some(hole.into()),
    };
    let before = d.content().clone();
    assert!(
        d.apply_commands("missing", vec![command("missing")], &mut r)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    d.apply_commands("finish", vec![command("vent"), command("access")], &mut r)
        .unwrap();
    assert_eq!(d.output("access.rim_faces").unwrap().entities.len(), 24);
    validate(d.mesh()).unwrap();
    for corners in [None, Some("round"), Some("rolling_ball")] {
        let mut value = json!({"kind":"shaped_opening_rim","hole":"access","width":0.1,"segments":4,"profile":"round"});
        if let Some(corners) = corners {
            value["corners"] = json!(corners);
        }
        assert!(serde_json::from_value::<SelectionOperation>(value).is_err());
    }
}
