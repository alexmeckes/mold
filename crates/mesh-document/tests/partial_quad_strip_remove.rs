use mesh_document::*;
use mesh_model::*;
use serde_json::json;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn source() -> PolyMesh {
    obj::import_obj(
        include_str!("../../../docs/examples/partial-strip-source.obj"),
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh
}
fn invalid_params() -> mesh_model::partial_quad_strip_remove::Params {
    serde_json::from_value(json!({"row":[[0,2,0],[1,2,0],[2,2,0],[3,2,0]],"patch":{"boundary_anchor":[0,0,0],"anchor_tolerance":0.0001,"interior_points":[],"topology":{"kind":"authored","quads":[[0,1,2,3]]},"max_distance":0.1},"end_transitions":[[0],[1]]})).unwrap()
}
#[test]
fn failing_selection_operation_and_prior_commands_are_atomic() {
    let source = source();
    let mut d = Document::new(source).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let commands = vec![
        Command::SetSelection {
            name: "patch".into(),
            selection: Selection::faces(d.mesh().faces.keys().copied()),
        },
        Command::ApplyToSelection {
            name: "$patch".into(),
            operation: SelectionOperation::PartialQuadStripRemove {
                params: Box::new(invalid_params()),
            },
            output_prefix: Some("removed".into()),
        },
    ];
    assert!(
        d.apply_commands("invalid-open-row", commands, &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert!(d.resolve_selection("$patch").is_err());
    assert!(d.resolve_selection("$removed.core").is_err());
}
fn params() -> mesh_model::partial_quad_strip_remove::Params {
    serde_json::from_str(include_str!(
        "../../../docs/examples/partial-strip-params.json"
    ))
    .unwrap()
}
fn program() -> program::Program {
    let mut controls = serde_json::to_value(params()).unwrap();
    controls["patch"]["max_distance"] = json!({"parameter":"error"});
    serde_json::from_value(json!({"version":1,"parameters":{"error":{"value":0.1,"min":0.05,"max":0.2}},"steps":[{"name":"simplified","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.99}},"entity_kind":"face","min_count":20,"max_count":20},"operation":{"kind":"partial_quad_strip_remove","params":controls}}}]})).unwrap()
}
#[test]
fn authored_partial_removal_replays_and_regenerates_after_native_roundtrip() {
    let mut d = Document::new(source()).unwrap();
    let command = Command::DefineProgram { program: program() };
    d.apply_commands("row", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(d.mesh().faces.len(), 18);
    assert_eq!(d.resolve_selection("$simplified.core").unwrap().len(), 1);
    assert_eq!(
        d.resolve_selection("$simplified.transition_start")
            .unwrap()
            .len(),
        10
    );
    assert_eq!(
        d.resolve_selection("$simplified.transition_end")
            .unwrap()
            .len(),
        7
    );
    assert!(
        d.apply_commands("row", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let before = d.content().clone();
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &before);
    loaded
        .apply_commands(
            "error",
            vec![Command::SetParameters {
                values: [("error".into(), 0.15)].into(),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(loaded.mesh().faces.len(), 18);
    loaded.undo().unwrap();
    assert_eq!(loaded.content(), &before);
    loaded.redo().unwrap();
    loaded
        .apply_commands(
            "continue",
            vec![
                Command::BakeProgram {},
                Command::ApplyToSelection {
                    name: "$simplified.core".into(),
                    operation: SelectionOperation::QuadInsetBand {
                        params: mesh_model::quad_inset_band::QuadInsetBandParams {
                            rings: vec![mesh_model::quad_inset_band::QuadInsetRing {
                                fraction: 0.1,
                                normal_offset: 0.,
                            }],
                        },
                    },
                    output_prefix: Some("continued".into()),
                },
            ],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(loaded.resolve_selection("$continued.cap").unwrap().len(), 1);
}
