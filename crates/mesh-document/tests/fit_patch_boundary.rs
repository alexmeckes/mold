use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn program_value() -> serde_json::Value {
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../docs/examples/fit-patch-boundary.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    request["commands"][0]["program"].clone()
}
fn program() -> Program {
    serde_json::from_value(program_value()).unwrap()
}
#[test]
fn scalar_regeneration_private_preview_history_replay_and_native() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program: program() }];
    let prepared = d
        .prepare_commands("build", commands.clone(), &mut Reference)
        .unwrap();
    assert!(d.mesh().faces.is_empty());
    let receipt = d.commit(prepared).unwrap();
    assert_eq!(receipt.backend, "test-reference");
    let built = d.content().clone();
    assert_eq!(d.resolve_selection("$fit.patch").unwrap().len(), 4);
    assert_eq!(
        d.resolve_selection("$fit.vertices.interior").unwrap().len(),
        1
    );
    let center = d
        .mesh()
        .vertices
        .iter()
        .find(|(_, p)| p[0].abs() < 1e-6 && p[1].abs() < 1e-6)
        .unwrap();
    assert!(center.1[2] > 0.01);
    assert!(
        d.apply_commands("build", commands.clone(), &mut Reference)
            .unwrap()
            .replayed
    );
    d.apply_commands(
        "change",
        vec![Command::SetParameters {
            values: [("lift".into(), 0.05)].into(),
        }],
        &mut Reference,
    )
    .unwrap();
    let changed = d.content().clone();
    assert_ne!(changed.mesh, built.mesh);
    d.undo().unwrap();
    assert_eq!(d.content(), &built);
    d.redo().unwrap();
    assert_eq!(d.content(), &changed);
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), d.content());
    let before = loaded.content().clone();
    let rev = loaded.revision();
    assert!(
        loaded
            .apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: [("lift".into(), 1.)].into()
                }],
                &mut Reference
            )
            .is_err()
    );
    assert_eq!(&before, loaded.content());
    assert_eq!(loaded.revision(), rev);
    assert!(
        loaded
            .apply_commands("build", commands, &mut Reference)
            .unwrap()
            .replayed
    );
}
#[test]
fn semantic_pin_target_count_kind_and_scalar_conversion_are_atomic() {
    let mut p = program_value();
    let target = json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[0,0,0],"max":[0,0,0]}},"entity_kind":"vertex","min_count":1,"max_count":1});
    p["steps"][3]["action"]["operation"]["pins"] = target;
    p["steps"][3]["action"]["operation"]["pins"]["max_count"] = json!(4096);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "pin",
        vec![Command::DefineProgram {
            program: serde_json::from_value(p.clone()).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    let pinned = d.resolve_selection("$fit.vertices.pins").unwrap();
    assert_eq!(pinned.len(), 1);
    assert!(d.mesh().vertices.values().any(|p| *p == [0.; 3]));
    for case in 0..5 {
        let mut bad = p.clone();
        let operation = &mut bad["steps"][3]["action"]["operation"];
        match case {
            0 => operation["pins"]["min_count"] = json!(2),
            1 => operation["pins"]["entity_kind"] = json!("face"),
            2 => operation["strength"] = json!(1e-100),
            3 => operation["tolerance"] = json!(1e100),
            _ => operation["pins"]["max_count"] = json!(4097),
        }
        let mut empty = Document::new(PolyMesh::default()).unwrap();
        let before = empty.content().clone();
        assert!(
            empty
                .apply_commands(
                    "bad",
                    vec![Command::DefineProgram {
                        program: serde_json::from_value(bad).unwrap()
                    }],
                    &mut Reference
                )
                .is_err(),
            "case {case}"
        );
        assert_eq!(&before, empty.content());
    }
    let contract = &schema::contracts()["fit_patch_boundary"];
    assert_eq!(contract["native_capability"], "fit_patch_boundary_v1");
    let _: Operation = serde_json::from_value(contract["example"].clone()).unwrap();
}
#[test]
fn selection_wrapper_resolves_separate_named_vertex_pins() {
    let mut p = program_value();
    p["steps"][3]["action"]["operation"]["pins"] = json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[0,0,0],"max":[0,0,0]}},"entity_kind":"vertex","min_count":1,"max_count":1});
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "build",
        vec![Command::DefineProgram {
            program: serde_json::from_value(p).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    // Author a no-op contour from current represented boundary positions.
    let mut positions = d
        .mesh()
        .vertices
        .values()
        .copied()
        .filter(|p| p[0].abs() == 0.75 || p[1].abs() == 0.75)
        .collect::<Vec<_>>();
    positions.sort_by(|a, b| a[1].atan2(a[0]).total_cmp(&b[1].atan2(b[0])));
    let landmarks = positions
        .iter()
        .enumerate()
        .map(|(i, &source)| loop_shaping::CurveLandmark {
            source,
            point_index: i as u32,
            pinned: false,
        })
        .collect();
    let operation = SelectionOperation::FitPatchBoundary {
        points: positions,
        landmarks,
        pins: Some("$fit.vertices.interior".into()),
        strength: 1.,
        params: arap_deform::Params {
            iterations: 128,
            tolerance: 1e-4,
        },
    };
    let before = d.mesh().clone();
    d.apply_commands(
        "selection",
        vec![
            Command::BakeProgram {},
            Command::ApplyToSelection {
                name: "$fit.patch".into(),
                operation,
                output_prefix: Some("again".into()),
            },
        ],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.mesh(), &before);
    assert_eq!(
        d.resolve_selection("$again.vertices.pins").unwrap().len(),
        1
    );
}
