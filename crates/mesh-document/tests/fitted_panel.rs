use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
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
fn fixture() -> Program {
    serde_json::from_str(include_str!(
        "../../../artifacts/fitted-panels/panel-program.json"
    ))
    .unwrap()
}
#[test]
fn fitted_program_replays_parameters_undo_redo_native_and_atomic_rejection() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: fixture() }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("clearance".into(), 0.07), ("thickness".into(), 0.1)]),
        }],
        &mut Reference,
    )
    .unwrap();
    let after = d.content().clone();
    assert_ne!(before.mesh, after.mesh);
    let rev = d.revision();
    let mut bad = fixture();
    bad.steps.last_mut().unwrap().action=serde_json::from_value(json!({"kind":"edit","target":{"source":{"kind":"output","step":"sheet","role":"faces"},"entity_kind":"face","min_count":1,"max_count":512},"operation":{"kind":"fitted_panel","target_selection":"receiver.front","params":{"projection":{"kind":"directional","direction":[0,0,1]},"max_distance":3,"clearance":0.04,"minimum_separation":0.02,"thickness":0.08,"normal_policy":"interpolated_smooth","ambiguity":"reject","material":2}}})).unwrap();
    assert!(
        d.apply_commands(
            "miss",
            vec![Command::ReplaceProgram { program: bad }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &after);
    assert_eq!(d.revision(), rev);
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &after);
    loaded
        .apply_commands(
            "replay",
            vec![Command::SetParameters {
                values: BTreeMap::from([("clearance".into(), 0.06)]),
            }],
            &mut Reference,
        )
        .unwrap();
    assert!(loaded.capabilities().contains(&"fitted_panels_v1".into()));
    assert!(!loaded.content().outputs["fitted.rim"].entities.is_empty());
}
#[test]
fn face_selection_routes_fitted_panel_and_inspection_is_read_only() {
    let mut program = fixture();
    program.steps.pop();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    // Bake before direct face editing, preserving semantic output selections.
    d.apply_commands("bake", vec![Command::BakeProgram {}], &mut Reference)
        .unwrap();
    let faces = d.resolve_faces("sheet.faces").unwrap();
    let target = d.resolve_faces("receiver.front").unwrap();
    let p = fitted_panel::Params {
        projection: conform::Projection::Directional {
            direction: [0., 0., -1.],
        },
        max_distance: 3.,
        clearance: 0.04,
        minimum_separation: 0.02,
        thickness: 0.08,
        normal_policy: conform::NormalPolicy::InterpolatedSmooth,
        ambiguity: conform::AmbiguityPolicy::Reject,
        material: 2,
    };
    let before = d.to_json().unwrap();
    let r = fitted_panel::inspect(d.mesh(), &faces, &target, &p).unwrap();
    assert!(r.minimum_separation_lower_bound >= 0.02);
    assert_eq!(d.to_json().unwrap(), before);
    d.apply_commands(
        "fit",
        vec![Command::ApplyToSelection {
            name: "sheet.faces".into(),
            operation: SelectionOperation::FittedPanel {
                target_selection: "receiver.front".into(),
                params: p,
            },
            output_prefix: Some("panel".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.resolve_faces("panel.rim").unwrap().is_empty());
}
