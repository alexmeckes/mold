//! Cutting envelopes, immutable feature controls, read-only section reuse and native recovery.
use super::*;
use crate::precise_features::{Action, Feature, FeatureOperation};
use serde_json::{Value, json};
struct Reference;
impl PreciseExecutor for Reference {
    fn backend_name(&self) -> &str {
        "cutting-test-reference"
    }
    fn execute_precise(
        &mut self,
        plan: &PreciseOperationPlanV1,
    ) -> std::result::Result<PreciseMeshV1, String> {
        precise::execute_reference(plan).map_err(|e| e.to_string())
    }
}
fn document() -> PreciseDocumentV1 {
    let cube = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut legacy = Document::new(cube).unwrap();
    let faces = legacy.mesh().faces.keys().map(|f| f.0).collect();
    legacy
        .set_selection("body", EntityKind::Face, faces)
        .unwrap();
    PreciseDocumentV1::from_legacy(legacy.content()).unwrap()
}
fn target() -> program::Target {
    program::Target {
        source: program::Source::Named {
            name: "body".into(),
        },
        entity_kind: EntityKind::Face,
        min_count: 6,
        max_count: 6,
    }
}
fn plane(z: f64) -> Value {
    json!({"origin":[0.,0.,z],"normal":[0.,0.,1.]})
}
fn params(z: f64) -> Value {
    json!({"plane":plane(z),"keep":"positive","cap":true,"material":7})
}
fn define(z: f64) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::Define {
            features: vec![Feature {
                name: "trim".into(),
                target: Some(target()),
                operation: serde_json::from_value(
                    json!({"operation":"plane_trim","params":params(z)}),
                )
                .unwrap(),
            }],
        },
    }]
}
fn edit(value: Value) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: serde_json::from_value(
            json!({"action":"edit_plane_trim","name":"trim","params":value}),
        )
        .unwrap(),
    }]
}
fn checksum(value: &mut Value) {
    let state: State = serde_json::from_value(value["payload"].clone()).unwrap();
    value["checksum"] = digest(&state).unwrap().into();
}
fn positions(d: &PreciseDocumentV1) -> Vec<[f64; 3]> {
    let mut result = d
        .content()
        .mesh
        .vertices
        .values()
        .copied()
        .collect::<Vec<_>>();
    result.sort_by(|a, b| {
        a[0].total_cmp(&b[0])
            .then(a[1].total_cmp(&b[1]))
            .then(a[2].total_cmp(&b[2]))
    });
    result
}
#[test]
fn precise_cutting_feature_cycle_atomicity_replay_and_native_branches() {
    let mut d = document();
    let before = d.to_json().unwrap();
    let candidate = d
        .prepare("preview".into(), define(0.125), &mut Reference)
        .unwrap();
    assert!(
        candidate
            .preview()
            .mesh
            .vertices
            .values()
            .all(|p| p[2] >= 0.125)
    );
    assert!(exact(
        d.content(),
        &PreciseDocumentV1::from_json(&before).unwrap().content()
    ));
    d.apply("define".into(), define(0.125), &mut Reference)
        .unwrap();
    let original = positions(&d);
    assert!(d.content().outputs.contains_key("trim.positive"));
    assert!(d.content().outputs.contains_key("trim.caps"));
    for (id, z) in [("changed", 0.25), ("returned", 0.125)] {
        d.apply(id.into(), edit(params(z)), &mut Reference).unwrap();
        assert!(d.content().mesh.vertices.values().all(|p| p[2] >= z));
    }
    assert_eq!(positions(&d), original);
    let current = d.content().clone();
    for (id, p) in [
        ("outside", params(2.)),
        ("policy", {
            let mut p = params(0.125);
            p["keep"] = json!("negative");
            p
        }),
        ("cap", {
            let mut p = params(0.125);
            p["cap"] = json!(false);
            p
        }),
        ("material", {
            let mut p = params(0.125);
            p["material"] = json!(9);
            p
        }),
    ] {
        assert!(d.apply(id.into(), edit(p), &mut Reference).is_err());
        assert!(exact(d.content(), &current));
    }
    let native = d.to_json().unwrap();
    assert!(native.contains("precise_cutting_v1"));
    let mut reopened = PreciseDocumentV1::from_json(&native).unwrap();
    assert!(exact(&reopened.state, &d.state));
    assert!(
        reopened
            .apply("define".into(), define(0.125), &mut Reference)
            .unwrap()
            .replayed
    );
    reopened.undo().unwrap();
    let undone = reopened.to_json().unwrap();
    assert!(undone.contains("precise_cutting_v1"));
    let mut branch = PreciseDocumentV1::from_json(&undone).unwrap();
    branch.redo().unwrap();
    assert_eq!(positions(&branch), original);
    branch.undo().unwrap();
    branch
        .apply("new-branch".into(), edit(params(0.375)), &mut Reference)
        .unwrap();
    assert!(!branch.can_redo());
    assert!(PreciseDocumentV1::from_json(&branch.to_json().unwrap()).is_ok());
    // Compact fallback retains the complete request registry and history under the unchanged byte bound.
    let envelope: Envelope = serde_json::from_str(&native).unwrap();
    let compact = serde_json::to_string(&envelope).unwrap();
    let encoded = encode_checkpoint(&envelope, compact.len() as u64).unwrap();
    assert_eq!(encoded, compact);
    assert!(encode_checkpoint(&envelope, compact.len() as u64 - 1).is_err());
    assert!(exact(
        &PreciseDocumentV1::from_json(&encoded).unwrap().state,
        &d.state
    ));
}
#[test]
fn precise_cutting_native_rejects_missing_unknown_forged_and_removed_certificates() {
    let mut d = document();
    d.apply("define".into(), define(0.125), &mut Reference)
        .unwrap();
    let original: Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    for mutation in 0..6 {
        let mut value = original.clone();
        match mutation {
            0 => value["payload"]["required_capabilities"] = json!(["precise_feature_stack_v1"]),
            1 => value["payload"]["required_capabilities"] = json!(["unknown"]),
            2 => {
                value["payload"]["content"]["feature_stack"]["features"][0]["operation"]["params"]
                    ["plane"] = plane(0.25)
            }
            3 => {
                value["payload"]["content"]["feature_stack"]["features"][0]["target"]["max_count"] =
                    json!(5)
            }
            _ => {
                let plans = value["payload"]["history"][0]["plans"]
                    .as_array_mut()
                    .unwrap();
                let mut removed = 0;
                for plan in plans {
                    if let Some(checks) = plan["geometry_checks"].as_array_mut() {
                        removed += checks
                            .iter()
                            .filter(|c| c["kind"] == "cut_placement")
                            .count();
                        checks.retain(|c| c["kind"] != "cut_placement");
                    }
                }
                assert!(removed > 0);
                let history = value["payload"]["history"][0].clone();
                value["payload"]["requests"]["define"] = history;
                if mutation == 5 {
                    value["payload"]["initial"]["mesh"]["next_id"] = json!(999999);
                }
            }
        }
        checksum(&mut value);
        assert!(
            PreciseDocumentV1::from_json(&value.to_string()).is_err(),
            "mutation {mutation}"
        );
    }
}
#[test]
fn precise_cutting_section_is_read_only_revision_bound_and_constructor_usable() {
    let d = document();
    let before = d.to_json().unwrap();
    let report = d
        .inspect_section(&target(), &serde_json::from_value(plane(0.125)).unwrap())
        .unwrap();
    assert_eq!(report.source_revision, 0);
    assert_eq!(d.to_json().unwrap(), before);
    let value = serde_json::to_value(report).unwrap();
    assert_eq!(value["regions"].as_array().unwrap().len(), 1);
    assert!(
        value["regions"][0]["source_faces"]
            .as_array()
            .unwrap()
            .len()
            >= 4
    );
    let source: precise::profile_solid::ProfileSource =
        serde_json::from_value(value["regions"][0]["profile"].clone()).unwrap();
    let mut other =
        PreciseDocumentV1::from_legacy(Document::new(PolyMesh::default()).unwrap().content())
            .unwrap();
    other
        .apply(
            "reused-section".into(),
            vec![Command::PreciseProfileSolid {
                profile: source,
                params: precise::profile_solid::Params::Draft {
                    height: 0.5,
                    top_offset: 0.,
                },
                output_prefix: Some("reused".into()),
            }],
            &mut Reference,
        )
        .unwrap();
    assert!(other.content().outputs.contains_key("reused.faces"));
    let mut incomplete = target();
    incomplete.max_count = 5;
    assert!(
        d.inspect_section(&incomplete, &serde_json::from_value(plane(0.125)).unwrap())
            .is_err()
    );
}
#[test]
fn precise_cutting_direct_envelopes_require_precise_and_complete_targets() {
    let mut d = document();
    let operation=serde_json::from_value(json!({"kind":"precise_plane_bisect","params":{"plane":plane(0.125),"cap":true,"material":7,"separation":0.25}})).unwrap();
    let command = Command::ApplyToTarget {
        target: target(),
        operation,
        output_prefix: Some("halves".into()),
    };
    let mut ordinary = Document::new(d.state.source.clone()).unwrap();
    assert!(
        ordinary
            .apply_commands(
                "ordinary",
                vec![command.clone()],
                &mut crate::MetadataExecutor
            )
            .is_err()
    );
    d.apply("bisect".into(), vec![command], &mut Reference)
        .unwrap();
    assert!(!d.content().outputs["halves.positive"].entities.is_empty());
    assert!(!d.content().outputs["halves.negative"].entities.is_empty());
    assert!(PreciseDocumentV1::from_json(&d.to_json().unwrap()).is_ok());
    let mut source = document();
    let mut incomplete = target();
    incomplete.max_count = 5;
    let invalid = Command::ApplyToTarget {
        target: incomplete,
        operation: SelectionOperation::PrecisePlaneTrim {
            params: serde_json::from_value(params(0.125)).unwrap(),
        },
        output_prefix: None,
    };
    let before = source.to_json().unwrap();
    assert!(
        source
            .apply("incomplete".into(), vec![invalid], &mut Reference)
            .is_err()
    );
    assert_eq!(source.to_json().unwrap(), before);
    // The feature operation's source-domain controls are independent of ordinary program edits.
    let _:FeatureOperation=serde_json::from_value(json!({"operation":"profile_cut","params":{"profile":[[-0.25,-0.25,2.],[0.25,-0.25,2.],[0.25,0.25,2.],[-0.25,0.25,2.]],"direction":[0.,0.,-1.],"depth":4.,"material":7}})).unwrap();
}

#[test]
fn precise_cutting_profile_feature_batch_cycle_preserves_corner_domain() {
    let profile = |half: f64| {
        json!([
            [-half, -half, -2.],
            [half, -half, -2.],
            [half, half, -2.],
            [-half, half, -2.]
        ])
    };
    let params =
        |half: f64| json!({"profile":profile(half),"direction":[0.,0.,1.],"depth":4.,"material":7});
    let mut d = document();
    let feature = Feature {
        name: "bore".into(),
        target: Some(target()),
        operation: serde_json::from_value(json!({"operation":"profile_cut","params":params(0.25)}))
            .unwrap(),
    };
    d.apply(
        "define".into(),
        vec![Command::PreciseFeatureStack {
            action: Action::Define {
                features: vec![feature],
            },
        }],
        &mut Reference,
    )
    .unwrap();
    let original = positions(&d);
    assert!(!d.content().outputs["bore.walls"].entities.is_empty());
    for (id, half) in [("widened", 0.375), ("returned", 0.25)] {
        let action:Action=serde_json::from_value(json!({"action":"edit_batch","edits":[{"action":"edit_profile_cut","name":"bore","params":params(half)}]})).unwrap();
        d.apply(
            id.into(),
            vec![Command::PreciseFeatureStack { action }],
            &mut Reference,
        )
        .unwrap();
    }
    assert_eq!(positions(&d), original);
    let before = d.content().clone();
    let mut changed = params(0.25);
    changed["profile"].as_array_mut().unwrap().pop();
    let action: Action =
        serde_json::from_value(json!({"action":"edit_profile_cut","name":"bore","params":changed}))
            .unwrap();
    assert!(
        d.apply(
            "domain-change".into(),
            vec![Command::PreciseFeatureStack { action }],
            &mut Reference
        )
        .is_err()
    );
    assert!(exact(d.content(), &before));
    let native = d.to_json().unwrap();
    assert!(native.contains("precise_cutting_v1"));
    assert!(native.contains("precise_feature_batch_edits_v1"));
    assert!(exact(
        &PreciseDocumentV1::from_json(&native).unwrap().state,
        &d.state
    ));
}
