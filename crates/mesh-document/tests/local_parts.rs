//! Explicit CPU recipe oracle; asset ownership/transaction tests do not select a GPU fallback.
use mesh_document::{
    Command as MeshCommand, DocumentError, Executor,
    local_parts::{AssetDocument, AssetError, Command},
    program::Program,
};
use mesh_model::{
    OperationPlan, PolyMesh,
    assembly::{Frame, Instance, Placement},
};
use serde_json::json;
use std::collections::BTreeMap;
#[derive(Default)]
struct Reference {
    calls: usize,
    fail: bool,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "local-parts-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        if self.fail {
            return Err("injected backend failure".into());
        }
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":2.,"min":1.,"max":4.}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}]})).unwrap()
}
fn define(name: &str) -> Command {
    Command::DefinePart {
        name: name.into(),
        program: program(),
        sockets: BTreeMap::from([(
            "seat".into(),
            Frame {
                translation: [0., 0., 1.],
                ..Frame::default()
            },
        )]),
    }
}
fn edit(name: &str, width: f64) -> Command {
    Command::EditPart {
        part: name.into(),
        commands: vec![MeshCommand::SetParameters {
            values: BTreeMap::from([("width".into(), width)]),
        }],
    }
}
fn frame(name: &str, part: &str, translation: [f32; 3]) -> Instance {
    Instance {
        name: name.into(),
        part: part.into(),
        placement: Placement::Frame {
            frame: Frame {
                translation,
                ..Frame::default()
            },
        },
    }
}
fn setup() -> (AssetDocument, Reference) {
    let mut asset = AssetDocument::new().unwrap();
    let mut executor = Reference::default();
    asset
        .apply(
            0,
            "define",
            vec![
                define("body"),
                define("trim"),
                Command::SetInstances {
                    instances: vec![
                        frame("body", "body", [0.; 3]),
                        frame("trim", "trim", [0.; 3]),
                    ],
                },
            ],
            &mut executor,
        )
        .unwrap();
    (asset, executor)
}
#[test]
fn overlapping_origin_parts_are_independent_and_only_edited_part_regenerates() {
    let (mut asset, mut executor) = setup();
    assert_eq!(
        asset
            .part("body")
            .unwrap()
            .mesh()
            .vertices
            .values()
            .collect::<Vec<_>>(),
        asset
            .part("trim")
            .unwrap()
            .mesh()
            .vertices
            .values()
            .collect::<Vec<_>>()
    );
    let untouched = asset.part("trim").unwrap().to_json().unwrap();
    let body = asset.part("body").unwrap().content().clone();
    let calls = executor.calls;
    let output = asset.resolve().unwrap();
    assert_eq!(output.parts.len(), 2);
    assert_eq!(output.instances.len(), 2);
    assert!(output.parts.values().all(|p| p.pivot == [0.; 3]));
    asset
        .apply(1, "resize", vec![edit("body", 3.)], &mut executor)
        .unwrap();
    assert_eq!(executor.calls, calls + 1);
    let inspection = asset.inspect();
    assert_eq!(
        inspection.parts["body"]
            .program
            .as_ref()
            .unwrap()
            .parameters["width"]
            .value,
        3.
    );
    assert_eq!(
        inspection.parts["body"].outputs["body.faces"]
            .entities
            .len(),
        6
    );
    assert_ne!(&body, asset.part("body").unwrap().content());
    assert_eq!(untouched, asset.part("trim").unwrap().to_json().unwrap());
    let target=serde_json::from_value(json!({"source":{"kind":"output","step":"body","role":"faces"},"entity_kind":"face","min_count":6,"max_count":6})).unwrap();
    let resolved = asset.resolve_target("body", &target).unwrap();
    assert_eq!(resolved.asset_id, asset.id());
    assert_eq!(resolved.revision, 2);
    assert_eq!(resolved.part, "body");
    assert_eq!(resolved.resolution.candidate_count, 6);
}
#[test]
fn invalid_inner_edit_executor_failure_stale_replay_and_conflict_are_atomic() {
    let (mut asset, mut executor) = setup();
    let before = asset.to_json().unwrap();
    let error = asset
        .apply(
            1,
            "invalid",
            vec![edit("body", 3.), edit("trim", 100.)],
            &mut executor,
        )
        .unwrap_err();
    assert!(matches!(error,AssetError::Part{part,..} if part=="trim"));
    assert_eq!(asset.to_json().unwrap(), before);
    executor.fail = true;
    assert!(matches!(
        asset.apply(1, "failure", vec![edit("body", 3.)], &mut executor),
        Err(AssetError::Part { .. })
    ));
    executor.fail = false;
    assert_eq!(asset.to_json().unwrap(), before);
    let commands = vec![edit("body", 3.)];
    asset
        .apply(1, "edit", commands.clone(), &mut executor)
        .unwrap();
    let calls = executor.calls;
    assert!(
        asset
            .apply(1, "edit", commands.clone(), &mut executor)
            .unwrap()
            .replayed
    );
    assert!(matches!(
        asset.apply(1, "new-stale", commands.clone(), &mut executor),
        Err(AssetError::Document(DocumentError::Stale))
    ));
    assert!(
        asset
            .apply(2, "edit", commands, &mut executor)
            .unwrap()
            .replayed
    );
    assert_eq!(executor.calls, calls);
    assert_eq!(asset.revision(), 2);
    assert!(matches!(
        asset.apply(2, "edit", vec![edit("body", 2.)], &mut executor),
        Err(AssetError::Document(DocumentError::RequestConflict))
    ));
}
#[test]
fn placement_dependencies_validate_after_whole_batch_without_contacts() {
    let mut asset = AssetDocument::new().unwrap();
    let mut executor = Reference::default();
    assert!(asset.resolve().is_err());
    let instances = vec![
        frame("base", "body", [4., 0., 0.]),
        Instance {
            name: "trim".into(),
            part: "trim".into(),
            placement: Placement::Snap {
                target_instance: "base".into(),
                target_socket: "seat".into(),
                source_socket: "seat".into(),
            },
        },
    ];
    asset
        .apply(
            0,
            "batch",
            vec![
                Command::SetInstances {
                    instances: instances.clone(),
                },
                define("trim"),
                define("body"),
            ],
            &mut executor,
        )
        .unwrap();
    assert_eq!(
        asset.resolve().unwrap().instances[1].frame.translation,
        [4., 0., 0.]
    );
    let before = asset.to_json().unwrap();
    assert!(
        asset
            .apply(
                1,
                "remove",
                vec![Command::RemovePart {
                    part: "body".into()
                }],
                &mut executor
            )
            .is_err()
    );
    assert_eq!(asset.to_json().unwrap(), before);
    let mut reversed = instances;
    reversed.reverse();
    assert!(
        asset
            .apply(
                1,
                "cycle",
                vec![Command::SetInstances {
                    instances: reversed
                }],
                &mut executor
            )
            .is_err()
    );
    let mut invalid = Frame::default();
    invalid.rotation[0][0] = 2.;
    assert!(
        asset
            .apply(
                1,
                "frame",
                vec![Command::SetInstances {
                    instances: vec![Instance {
                        name: "bad".into(),
                        part: "body".into(),
                        placement: Placement::Frame { frame: invalid }
                    }]
                }],
                &mut executor
            )
            .is_err()
    );
    assert_eq!(asset.to_json().unwrap(), before);
    asset
        .apply(
            1,
            "empty",
            vec![
                Command::RemovePart {
                    part: "body".into(),
                },
                Command::RemovePart {
                    part: "trim".into(),
                },
                Command::SetInstances { instances: vec![] },
            ],
            &mut executor,
        )
        .unwrap();
    assert!(asset.inspect().parts.is_empty());
    assert!(asset.resolve().is_err());
}
fn resign(value: &mut serde_json::Value) {
    let bytes = serde_json::to_vec(&value["payload"]).unwrap();
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    value["checksum"] = json!(format!("fnv1a64:{hash:016x}"));
}
#[test]
fn native_roundtrip_retains_identity_history_branch_receipts_and_detects_tamper() {
    let (mut asset, mut executor) = setup();
    let commands = vec![edit("body", 3.)];
    asset
        .apply(1, "resize", commands.clone(), &mut executor)
        .unwrap();
    asset.undo(2).unwrap();
    let text = asset.to_json().unwrap();
    let mut loaded = AssetDocument::from_json(&text).unwrap();
    assert_eq!(loaded.id(), asset.id());
    assert_eq!(loaded.revision(), 3);
    assert!(loaded.can_redo());
    loaded.redo(3).unwrap();
    assert_ne!(
        loaded.part("body").unwrap().mesh(),
        asset.part("body").unwrap().mesh()
    );
    loaded.undo(4).unwrap();
    assert_eq!(
        loaded.part("body").unwrap().mesh(),
        asset.part("body").unwrap().mesh()
    );
    loaded
        .apply(5, "branch", vec![edit("trim", 2.5)], &mut executor)
        .unwrap();
    let mut reopened = AssetDocument::from_json(&loaded.to_json().unwrap()).unwrap();
    let calls = executor.calls;
    assert!(
        reopened
            .apply(6, "resize", commands, &mut executor)
            .unwrap()
            .replayed
    );
    assert_eq!(executor.calls, calls);
    assert!(!reopened.can_redo());
    let mut history_tamper: serde_json::Value = serde_json::from_str(&text).unwrap();
    history_tamper["payload"]["history"] = json!([0]);
    history_tamper["payload"]["cursor"] = json!(1);
    history_tamper["payload"]["current"] = history_tamper["payload"]["records"][0]["after"].clone();
    resign(&mut history_tamper);
    let error = AssetDocument::from_json(&serde_json::to_string(&history_tamper).unwrap())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("latest committed branch"), "{error}");
    let mut replay_tamper: serde_json::Value = serde_json::from_str(&text).unwrap();
    replay_tamper["payload"]["records"][1]["commands"][0]["commands"][0]["values"]["width"] =
        json!(3.5);
    resign(&mut replay_tamper);
    let error = AssetDocument::from_json(&serde_json::to_string(&replay_tamper).unwrap())
        .err()
        .unwrap();
    let mut cause: Option<&dyn std::error::Error> = Some(&error);
    let mut messages = Vec::new();
    while let Some(error) = cause {
        messages.push(error.to_string());
        cause = error.source();
    }
    assert!(
        messages
            .iter()
            .any(|message| message.contains("replay mismatch")),
        "{}",
        messages.join(": ")
    );
    let mut tamper: serde_json::Value = serde_json::from_str(&text).unwrap();
    tamper["payload"]["revision"] = json!(99);
    assert!(AssetDocument::from_json(&serde_json::to_string(&tamper).unwrap()).is_err());
    let mut missing: serde_json::Value = serde_json::from_str(&text).unwrap();
    missing["payload"]["required_capabilities"] = json!([]);
    resign(&mut missing);
    let error = AssetDocument::from_json(&serde_json::to_string(&missing).unwrap())
        .err()
        .unwrap()
        .to_string();
    assert!(error.contains("local_parts_v1"), "{error}");
    let dir = std::env::temp_dir().join(format!(
        "mesh-local-parts-{}-{}",
        std::process::id(),
        asset.id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("asset.meshparts");
    loaded.save(&path).unwrap();
    assert_eq!(AssetDocument::load(&path).unwrap().id(), loaded.id());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn empty_asset_roundtrip_and_duplicate_part_mutation_guard() {
    let mut asset = AssetDocument::new().unwrap();
    let recovered = AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
    assert_eq!(recovered.id(), asset.id());
    assert_eq!(recovered.revision(), 0);
    assert!(recovered.resolve().is_err());
    let mut executor = Reference::default();
    assert!(
        asset
            .apply(
                0,
                "duplicate",
                vec![define("body"), edit("body", 3.)],
                &mut executor
            )
            .is_err()
    );
    assert_eq!(executor.calls, 0);
    assert_eq!(asset.revision(), 0);
    asset
        .apply(0, "part", vec![define("body")], &mut executor)
        .unwrap();
    assert!(asset.resolve().is_err());
    assert_eq!(
        AssetDocument::from_json(&asset.to_json().unwrap())
            .unwrap()
            .inspect()
            .parts
            .len(),
        1
    );
}

#[test]
fn native_replay_preserves_valid_actual_executor_arithmetic_without_cpu_reevaluation() {
    struct OffsetExecutor;
    impl Executor for OffsetExecutor {
        fn backend_name(&self) -> &str {
            "test-custom-arithmetic"
        }
        fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
            let mut output = mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())?;
            // A uniform tiny translation is a valid output with unchanged
            // topology. It models an executor's distinct represented arithmetic,
            // and deliberately differs from evaluating this plan on the CPU.
            for point in output.vertices.values_mut() {
                point[0] += 0.0001;
            }
            Ok(output)
        }
    }
    let mut asset = AssetDocument::new().unwrap();
    asset
        .apply(
            0,
            "define",
            vec![
                define("body"),
                Command::SetInstances {
                    instances: vec![frame("placed", "body", [0.; 3])],
                },
            ],
            &mut OffsetExecutor,
        )
        .unwrap();
    let actual = asset.part("body").unwrap().mesh().clone();
    assert!(actual.vertices.values().any(|p| p[0] != -1. && p[0] != 1.));
    let loaded = AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
    assert_eq!(loaded.part("body").unwrap().mesh(), &actual);
    assert_eq!(loaded.resolve().unwrap().parts["body"].mesh, actual);
}

#[test]
fn bounded_undo_retains_older_request_receipts() {
    let mut asset = AssetDocument::new().unwrap();
    let mut executor = Reference::default();
    let commands = vec![Command::SetInstances { instances: vec![] }];
    for revision in 0..130 {
        asset
            .apply(
                revision,
                format!("metadata-{revision}"),
                commands.clone(),
                &mut executor,
            )
            .unwrap();
    }
    let mut loaded = AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
    for _ in 0..128 {
        loaded.undo(loaded.revision()).unwrap();
    }
    assert!(!loaded.can_undo());
    assert!(matches!(
        loaded.undo(loaded.revision()),
        Err(AssetError::Document(DocumentError::NoHistory))
    ));
    let revision = loaded.revision();
    assert!(
        loaded
            .apply(0, "metadata-0", commands.clone(), &mut executor)
            .unwrap()
            .replayed
    );
    assert_eq!(loaded.revision(), revision);
    loaded
        .apply(revision, "new-branch", commands, &mut executor)
        .unwrap();
    let recovered = AssetDocument::from_json(&loaded.to_json().unwrap()).unwrap();
    assert!(!recovered.can_redo());
    assert_eq!(executor.calls, 0);
}

#[test]
fn prepared_candidate_publishes_once_without_recipe_execution_and_replays() {
    let (mut asset, mut executor) = setup();
    let before = asset.to_json().unwrap();
    let calls = executor.calls;
    let (prepared, preview) = asset
        .prepare(1, vec![edit("body", 3.)], &mut executor)
        .unwrap();
    assert!(preview.valid);
    assert!(executor.calls > calls);
    assert_eq!(asset.to_json().unwrap(), before);
    let calls = executor.calls;
    executor.fail = true;
    let receipt = asset.commit_prepared(&prepared, "prepared-edit").unwrap();
    assert_eq!(receipt.revision, 2);
    assert!(!receipt.replayed);
    assert_eq!(executor.calls, calls);
    let committed = asset.to_json().unwrap();
    assert!(matches!(
        asset.commit_prepared(&prepared, "prepared-edit"),
        Err(AssetError::Document(DocumentError::RequestConflict))
    ));
    assert_eq!(asset.to_json().unwrap(), committed);
    assert!(matches!(
        asset.commit_prepared(&prepared, "second-publication"),
        Err(AssetError::Document(DocumentError::Stale))
    ));
    // Restoring identical persistent IDs and revisions creates a distinct runtime incarnation.
    let mut reopened = AssetDocument::from_json(&committed).unwrap();
    assert!(matches!(
        reopened.commit_prepared(&prepared, "prepared-edit"),
        Err(AssetError::Document(DocumentError::Stale))
    ));
    asset.undo(2).unwrap();
    assert!(matches!(
        asset.commit_prepared(&prepared, "after-undo"),
        Err(AssetError::Document(DocumentError::Stale))
    ));
    asset.redo(3).unwrap();
    assert_eq!(
        asset.part("body").unwrap().to_json().unwrap(),
        reopened.part("body").unwrap().to_json().unwrap()
    );
}

#[test]
fn prepared_candidate_rejects_request_conflicts_and_failed_prepare_is_atomic() {
    let (mut asset, mut executor) = setup();
    let (prepared, _) = asset
        .prepare(1, vec![edit("body", 3.)], &mut executor)
        .unwrap();
    assert!(matches!(
        asset.commit_prepared(&prepared, "define"),
        Err(AssetError::Document(DocumentError::RequestConflict))
    ));
    let before = asset.to_json().unwrap();
    executor.fail = true;
    assert!(
        asset
            .prepare(1, vec![edit("body", 3.)], &mut executor)
            .is_err()
    );
    assert_eq!(asset.to_json().unwrap(), before);
    asset
        .commit_prepared(&prepared, "valid-after-failure")
        .unwrap();
}

#[test]
fn prepared_candidate_cannot_claim_an_identical_direct_apply_or_other_candidate_receipt() {
    let (mut asset, mut executor) = setup();
    let commands = vec![edit("body", 3.)];
    let (first, _) = asset.prepare(1, commands.clone(), &mut executor).unwrap();
    let (second, _) = asset.prepare(1, commands.clone(), &mut executor).unwrap();
    asset.commit_prepared(&first, "first-candidate").unwrap();
    assert!(matches!(
        asset.commit_prepared(&second, "first-candidate"),
        Err(AssetError::Document(DocumentError::RequestConflict))
    ));
    let (third, _) = asset.prepare(2, commands.clone(), &mut executor).unwrap();
    assert!(matches!(
        asset.commit_prepared(&third, "first-candidate"),
        Err(AssetError::Document(DocumentError::RequestConflict))
    ));
    asset.apply(2, "direct", commands, &mut executor).unwrap();
    assert!(matches!(
        asset.commit_prepared(&third, "direct"),
        Err(AssetError::Document(DocumentError::RequestConflict))
    ));
}

#[test]
fn asset_compact_checkpoint_full_history_replay_and_tamper() {
    let (mut asset, mut executor) = setup();
    let commands = vec![edit("body", 3.)];
    asset
        .apply(1, "compact-resize", commands.clone(), &mut executor)
        .unwrap();
    asset.undo(2).unwrap();
    let original = asset.to_json().unwrap();
    let compact = asset.to_compact_json().unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&original).unwrap(),
        serde_json::from_str::<serde_json::Value>(&compact).unwrap()
    );
    assert!(compact.len() < original.len());
    let mut loaded = AssetDocument::from_json(&compact).unwrap();
    assert_eq!(loaded.to_json().unwrap(), original);
    loaded.redo(3).unwrap();
    loaded.undo(4).unwrap();
    let calls = executor.calls;
    assert!(
        loaded
            .apply(5, "compact-resize", commands, &mut executor)
            .unwrap()
            .replayed
    );
    assert_eq!(executor.calls, calls);
    let mut tamper: serde_json::Value = serde_json::from_str(&compact).unwrap();
    tamper["payload"]["cursor"] = json!(999);
    resign(&mut tamper);
    assert!(AssetDocument::from_json(&serde_json::to_string(&tamper).unwrap()).is_err());
    tamper["checksum"] = json!("bad-checksum");
    assert!(AssetDocument::from_json(&serde_json::to_string(&tamper).unwrap()).is_err());
    assert_eq!(asset.to_json().unwrap(), original);
}
