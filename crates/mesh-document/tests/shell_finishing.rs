use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn program(shell: bool) -> Program {
    let (source, operation) = if shell {
        (
            json!({"kind":"profile","outer":{"kind":"rectangle","center":[0,0],"size":[4,4]},"holes":[]}),
            json!({"kind":"shell_finish","params":{"thickness":{"parameter":"value"},"material":3,"rim":{"kind":"round","width":{"parameter":"value","scale":0.25},"segments":2}}}),
        )
    } else {
        (
            json!({"kind":"box","size":[0.2,0.2,0.2]}),
            json!({"kind":"curve_repeat","params":{"path":[[0,0,0],[3,0,0],[3,{"parameter":"value"},0]],"distribution":{"Count":{"count":3}},"start_margin":0,"end_margin":0,"anchor":[0,0,0],"source_forward":[1,0,0],"source_up":[0,0,1],"orientation":{"Transported":{"up":[0,0,1],"twist_degrees":{"parameter":"value","scale":10}}},"keep_original":false}}),
        )
    };
    serde_json::from_value(json!({"version":1,"parameters":{"value":{"value":if shell{0.4}else{4.},"min":0,"max":8}},"steps":[{"name":"source","action":source},{"name":"finish","action":{"kind":"edit","target":{"source":{"kind":"output","step":"source","role":"faces"},"entity_kind":"face","min_count":1,"max_count":6},"operation":operation}}]})).unwrap()
}
#[test]
fn scalar_programs_replay_undo_redo_reopen_and_reject_atomically() {
    for shell in [true, false] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram {
                program: program(shell),
            }],
            &mut Reference,
        )
        .unwrap();
        let before = d.content().clone();
        d.apply_commands(
            "resize",
            vec![Command::SetParameters {
                values: BTreeMap::from([("value".into(), if shell { 0.8 } else { 5. })]),
            }],
            &mut Reference,
        )
        .unwrap();
        let after = d.content().clone();
        assert_ne!(before.mesh, after.mesh);
        let rev = d.revision();
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("value".into(), 0.)])
                }],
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
        let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(loaded.content(), &after);
        assert!(!d.content().outputs["finish.faces"].entities.is_empty());
    }
}
#[test]
fn selections_apply_both_operations_and_preserve_atomicity() {
    for shell in [true, false] {
        let primitive = if shell {
            Primitive::Plane { size: [4.; 2] }
        } else {
            Primitive::Box { size: [0.2; 3] }
        };
        let mesh = evaluate_reference(
            &plan(&PolyMesh::default(), &Operation::Primitive(primitive)).unwrap(),
        )
        .unwrap();
        let mut d = Document::new(mesh).unwrap();
        d.apply_commands(
            "select",
            vec![Command::SelectQuery {
                name: "all".into(),
                query: queries::Query::Material { material: 0 },
            }],
            &mut Reference,
        )
        .unwrap();
        let op = if shell {
            SelectionOperation::ShellFinish {
                params: shell_finish::ShellParams {
                    thickness: 0.4,
                    material: 2,
                    rim: shell_finish::RimProfile::Chamfer { width: 0.1 },
                },
            }
        } else {
            SelectionOperation::CurveRepeat {
                params: curve_repeat::CurveRepeatParams {
                    path: vec![[0.; 3], [3., 0., 0.], [3., 4., 0.]],
                    distribution: curve_repeat::CurveDistribution::Spacing { spacing: 3. },
                    start_margin: 0.,
                    end_margin: 0.,
                    anchor: [0.; 3],
                    source_forward: [1., 0., 0.],
                    source_up: [0., 0., 1.],
                    orientation: curve_repeat::CurveOrientation::Fixed,
                    keep_original: false,
                },
            }
        };
        let before = d.content().clone();
        let mut invalid = op.clone();
        match &mut invalid {
            SelectionOperation::ShellFinish { params } => params.thickness = 0.,
            SelectionOperation::CurveRepeat { params } => {
                params.distribution = curve_repeat::CurveDistribution::Count { count: 0 }
            }
            _ => unreachable!(),
        }
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "bad-selection",
                vec![Command::ApplyToSelection {
                    name: "all".into(),
                    operation: invalid,
                    output_prefix: Some("bad".into())
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        d.apply_commands(
            "finish",
            vec![Command::ApplyToSelection {
                name: "all".into(),
                operation: op,
                output_prefix: Some("result".into()),
            }],
            &mut Reference,
        )
        .unwrap();
        let after = d.content().clone();
        assert_ne!(before.mesh, after.mesh);
        assert!(!after.outputs["result.faces"].entities.is_empty());
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &after);
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            &after
        );
    }
}
