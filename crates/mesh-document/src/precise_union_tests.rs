//! One bounded union regeneration and native recovery case; no history matrix.
use super::*;
use crate::precise_features::{Action, Feature, FeatureOperation, ParameterEdit};

struct Reference;
impl PreciseExecutor for Reference {
    fn backend_name(&self) -> &str {
        "union-test-reference"
    }
    fn execute_precise(
        &mut self,
        plan: &PreciseOperationPlanV1,
    ) -> std::result::Result<PreciseMeshV1, String> {
        precise::execute_reference(plan).map_err(|e| e.to_string())
    }
}
fn target(step: &str) -> program::Target {
    program::Target {
        source: program::Source::Output {
            step: step.into(),
            role: "faces".into(),
        },
        entity_kind: EntityKind::Face,
        min_count: 8,
        max_count: 8,
    }
}
fn constructor(name: &str, x: f64, y: f64, material: u32) -> Feature {
    Feature {
        name: name.into(),
        target: None,
        operation: FeatureOperation::ProfileSolid {
            profile: precise::profile_solid::ProfileSource {
                outer: vec![[x, y], [x + 2., y], [x + 2., y + 1.], [x, y + 1.]],
                holes: vec![],
                material,
                shading: mesh_model::FaceShading::Flat,
                colors: None,
                uv1: true,
                detail_roles: false,
            },
            params: precise::profile_solid::Params::Draft {
                height: 1.,
                top_offset: 0.,
            },
        },
    }
}
fn placement(z: f64) -> precise::placement::Params {
    precise::placement::Params {
        matrix: [[0.6, -0.8, 0.], [0.8, 0.6, 0.], [0., 0., 1.]],
        offset: [-5.1, -7.5, z],
    }
}
fn checksum(value: &mut serde_json::Value) {
    let state: State = serde_json::from_value(value["payload"].clone()).unwrap();
    value["checksum"] = digest(&state).unwrap().into();
}
#[test]
fn precise_solid_union_stack_regeneration_atomicity_and_one_native_roundtrip() {
    let legacy = Document::new(PolyMesh::default()).unwrap();
    let mut d = PreciseDocumentV1::from_legacy(legacy.content()).unwrap();
    let define = vec![Command::PreciseFeatureStack {
        action: Action::Define {
            features: vec![
                constructor("body", 0., 0., 3),
                constructor("tool", 10., -0.5, 7),
                Feature {
                    name: "joined".into(),
                    target: Some(target("body")),
                    operation: FeatureOperation::SolidUnion {
                        tool: target("tool"),
                        tool_placement: placement(0.25),
                    },
                },
            ],
        },
    }];
    d.apply("define".into(), define, &mut Reference).unwrap();
    let original = d.content().mesh.clone();
    assert!(!d.content().outputs["joined.source"].entities.is_empty());
    assert!(!d.content().outputs["joined.tool"].entities.is_empty());
    assert!(d.content().mesh.faces.values().any(|f| f.material == 3));
    assert!(d.content().mesh.faces.values().any(|f| f.material == 7));
    // Both the constructor and private operand placement remain editable in one regeneration.
    d.apply(
        "edit".into(),
        vec![Command::PreciseFeatureStack {
            action: Action::EditBatch {
                edits: vec![
                    ParameterEdit::ProfileSolid {
                        name: "body".into(),
                        params: precise::profile_solid::Params::Draft {
                            height: 1.125,
                            top_offset: 0.,
                        },
                    },
                    ParameterEdit::SolidUnion {
                        name: "joined".into(),
                        tool_placement: placement(0.375),
                    },
                ],
            },
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(d.content().mesh, original);
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply(
            "invalid".into(),
            vec![Command::PreciseFeatureStack {
                action: Action::EditSolidUnion {
                    name: "joined".into(),
                    tool_placement: placement(3.)
                },
            }],
            &mut Reference
        )
        .is_err()
    );
    assert!(exact(d.content(), &before));
    assert_eq!(d.revision(), revision);
    assert!(
        d.apply(
            "forbidden".into(),
            vec![Command::ApplyToTarget {
                target: target("body"),
                operation: SelectionOperation::PreciseSolidUnion {
                    tool: target("tool"),
                    tool_placement: placement(0.375),
                },
                output_prefix: None,
            }],
            &mut Reference
        )
        .is_err()
    );
    let native = d.to_json().unwrap();
    let reopened = PreciseDocumentV1::from_json(&native).unwrap();
    assert!(exact(&reopened.state, &d.state));
    let mut forged: serde_json::Value = serde_json::from_str(&native).unwrap();
    forged["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap()
        .retain(|c| c != "precise_solid_union_v1");
    checksum(&mut forged);
    assert!(PreciseDocumentV1::from_json(&forged.to_string()).is_err());
    // The capability is retained even when only a removed request branch needs union.
    let mut request_only = d.state.clone();
    request_only.content = request_only.initial.clone();
    request_only.history.clear();
    request_only.cursor = 0;
    assert!(
        required_capabilities(&request_only)
            .iter()
            .any(|c| c == "precise_solid_union_v1")
    );
}
