use mesh_document::{program::Program, *};
use mesh_model::*;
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
fn parameters() -> curved_region_extrude::Params {
    curved_region_extrude::Params {
        direction: [0., 1., 0.],
        offset: [0., 0.35, 0.],
        scale: [0.6, 0.6],
        twist_degrees: 0.,
        segments: 3,
        pivot: [0.; 3],
        tangent: [1., 0., 0.],
    }
}
#[test]
fn nonplanar_selection_preview_replay_history_native_and_late_failure_are_atomic() {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Sphere {
                radius: 1.,
                segments: 16,
                rings: 8,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let ids = select_normal(&m, [0., 1., 0.], 0.9).unwrap();
    assert_eq!(ids.len(), 4);
    let mut d = Document::new(m).unwrap();
    d.set_selection(
        "source",
        EntityKind::Face,
        ids.iter().map(|id| id.0).collect(),
    )
    .unwrap();
    let command = Command::ApplyToSelection {
        name: "$source".into(),
        operation: SelectionOperation::ExtrudeCurvedRegion {
            params: parameters(),
        },
        output_prefix: Some("raised".into()),
    };
    let before = d.content().clone();
    let revision = d.revision();
    let prepared = d
        .prepare_commands("raise", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let preview = prepared.preview().clone();
    d.commit(prepared).unwrap();
    assert_eq!(d.content(), &preview);
    assert_eq!(d.content().outputs["raised.cap"].entities.len(), 4);
    assert_eq!(d.content().outputs["raised.edges.top"].entities.len(), 8);
    assert!(
        d.apply_commands("raise", vec![command.clone()], &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &preview);
    d.undo().unwrap();
    let revision = d.revision();
    let invalid = Command::ApplyToSelection {
        name: "$raised.cap".into(),
        operation: SelectionOperation::ExtrudeCurvedRegion {
            params: curved_region_extrude::Params {
                offset: [0.; 3],
                ..parameters()
            },
        },
        output_prefix: None,
    };
    assert!(
        d.apply_commands("late-failure", vec![command, invalid], &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
fn program() -> Program {
    let v = include_str!("../../../docs/examples/curved-region-extrude.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap())
        .find_map(|v| v["commands"][0].get("program").cloned())
        .unwrap();
    serde_json::from_value(v).unwrap()
}
#[test]
fn nonplanar_count_checked_program_regeneration_rolls_back_invalid_parameters() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "define",
        vec![Command::DefineProgram { program: program() }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("height".into(), 0.45)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(d.content().mesh, before.mesh);
    let updated = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "invalid-height",
            vec![Command::SetParameters {
                values: BTreeMap::from([("height".into(), 0.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &updated);
    assert_eq!(d.revision(), revision);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        &updated
    );
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &updated);
}
