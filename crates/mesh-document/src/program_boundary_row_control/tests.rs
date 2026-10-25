use super::*;
use crate::{Command, Document, Executor, SelectionOperation};
use mesh_model::{OperationPlan, PolyMesh, evaluate_reference};
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
pub(crate) fn params() -> Value {
    json!({"boundary_anchor":[0,0,0],"anchor_tolerance":0.001,"rows":[{"start_station":1,"directions":[[0,1,0],[0,1,0]],"spacing":[0.95,0.95]}],"max_displacement":0.2,"max_distance":0.3,"max_boundary_angle_radians":0.3,"allow_sheet_boundary":true})
}
pub(crate) fn variant_program() -> Program {
    let mut p = params();
    p["rows"][0]["spacing"][0] = json!({"parameter":"spacing"});
    serde_json::from_value(json!({"version":1,"parameters":{"spacing":{"value":0.95,"min":0.01,"max":2}},"steps":[
        {"name":"source","action":{"kind":"game_surface","surface":{"kind":"grid","size":[4,4],"divisions":[4,4]},"origin":[2,2,0],"material":7}},
        {"name":"rows","action":{"kind":"edit","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":16,"max_count":16},"operation":{"kind":"boundary_row_control","pins":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[3,2,0],"max":[3,2,0]}},"entity_kind":"vertex","min_count":1,"max_count":1},"params":p}}}
    ]})).unwrap()
}
#[test]
fn row_program_preview_replay_regenerate_native_and_atomic_rejection() {
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: variant_program(),
    };
    let before = doc.content().clone();
    let prepared = doc
        .prepare_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(&before, doc.content());
    let preview = prepared.preview().clone();
    doc.commit(prepared).unwrap();
    assert_eq!(&preview, doc.content());
    assert!(
        doc.apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let mut reopened = Document::from_json(&doc.to_json().unwrap()).unwrap();
    for d in [&mut doc, &mut reopened] {
        d.apply_commands(
            "change",
            vec![Command::SetParameters {
                values: [("spacing".into(), 0.9)].into(),
            }],
            &mut Reference,
        )
        .unwrap();
    }
    assert_eq!(doc.content(), reopened.content());
    assert_ne!(doc.mesh().vertices, preview.mesh.vertices);
    let changed = doc.content().clone();
    doc.undo().unwrap();
    assert_eq!(doc.content(), &preview);
    doc.redo().unwrap();
    assert_eq!(doc.content(), &changed);
    let snapshot = doc.to_json().unwrap();
    assert!(
        doc.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: [("spacing".into(), 1.9)].into()
            }],
            &mut Reference
        )
        .is_err()
    );
    let mut prior: Value = serde_json::from_str(&snapshot).unwrap();
    let mut after: Value = serde_json::from_str(&doc.to_json().unwrap()).unwrap();
    // Upstream regeneration may reserve IDs; authored state and ledgers stay atomic.
    let prior_id = prior["payload"]
        .as_object_mut()
        .unwrap()
        .remove("next_id")
        .unwrap()
        .as_u64()
        .unwrap();
    let after_id = after["payload"]
        .as_object_mut()
        .unwrap()
        .remove("next_id")
        .unwrap()
        .as_u64()
        .unwrap();
    assert!(
        after_id >= prior_id,
        "failed regeneration rewound allocator"
    );
    assert!(
        after["payload"] == prior["payload"],
        "failed regeneration changed authored native payload"
    );
    Document::from_json(&doc.to_json().unwrap()).unwrap();
}
#[test]
fn named_selection_and_direct_apis_agree() {
    let mut p = variant_program();
    let step = p.steps.pop().unwrap();
    let crate::program::Action::Edit { target, operation } = step.action else {
        unreachable!()
    };
    let Edit::BoundaryRowControl { params, pins } = operation else {
        unreachable!()
    };
    let mut doc = Document::new(PolyMesh::default()).unwrap();
    doc.apply_commands(
        "source",
        vec![
            Command::DefineProgram { program: p.clone() },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let selected = target.resolve(doc.content(), "rows").unwrap();
    let pinned = pins.unwrap().resolve(doc.content(), "rows").unwrap();
    let params = compile(&params, &p).unwrap();
    let faces = selected
        .entities
        .iter()
        .map(|e| match e {
            crate::EntityRef::Face(v) => *v,
            _ => unreachable!(),
        })
        .collect::<Vec<_>>();
    let pins = pinned
        .entities
        .iter()
        .map(|e| match e {
            crate::EntityRef::Vertex(v) => *v,
            _ => unreachable!(),
        })
        .collect::<Vec<_>>();
    let expected = mesh_model::boundary_row_control::build(doc.mesh(), &faces, &pins, &params)
        .unwrap()
        .topology;
    doc.apply_commands(
        "named",
        vec![
            Command::SetSelection {
                name: "patch".into(),
                selection: selected,
            },
            Command::SetSelection {
                name: "pins".into(),
                selection: pinned,
            },
            Command::ApplyToSelection {
                name: "patch".into(),
                operation: SelectionOperation::BoundaryRowControl {
                    pins: Some("pins".into()),
                    params: Box::new(params),
                },
                output_prefix: Some("rows".into()),
            },
        ],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(doc.mesh(), &expected);
}
#[test]
fn scalars_targets_strict_schema_and_discovery() {
    let program = variant_program();
    let precise = 0.950000000000123;
    let mut value = params();
    value["rows"][0]["spacing"][0] = json!(precise);
    let compiled = compile(&serde_json::from_value(value).unwrap(), &program).unwrap();
    assert_eq!(compiled.rows[0].spacing[0], precise);
    for field in [
        "max_displacement",
        "max_distance",
        "max_boundary_angle_radians",
        "anchor_tolerance",
    ] {
        let mut value = params();
        value[field] = json!({"parameter":"spacing","scale":0.75,"offset":0.025000000000321});
        let compiled = serde_json::to_value(
            compile(&serde_json::from_value(value).unwrap(), &program).unwrap(),
        )
        .unwrap();
        assert_eq!(
            compiled[field].as_f64().unwrap(),
            0.95 * 0.75 + 0.025000000000321
        );
    }
    for (key, count) in [("target", 65), ("pins", 82)] {
        let mut bad = serde_json::to_value(&program).unwrap();
        let step = &mut bad["steps"][1]["action"];
        if key == "target" {
            step["target"]["max_count"] = json!(count)
        } else {
            step["operation"]["pins"]["max_count"] = json!(count)
        }
        assert!(
            serde_json::from_value::<Program>(bad)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    let mut bad = params();
    bad["rows"][0]["unexpected"] = json!(true);
    assert!(serde_json::from_value::<Params>(bad).is_err());
    let description = crate::schema::describe_operation("boundary_row_control").unwrap();
    assert_eq!(
        description["contract"]["native_capability"],
        "full_profile_junctions_v1"
    );
    for api in ["operation", "selection_operation", "program_edit"] {
        assert_eq!(
            description["schemas"][api]["properties"]["kind"]["const"],
            "boundary_row_control"
        );
    }
    assert!(description["schemas"]["program_edit"]["$defs"]["Scalar"].is_object());
}
