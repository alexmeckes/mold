//! Focused local asset graph tests using an explicitly selected CPU recipe oracle.
use mesh_document::{
    Command as PartCommand, Executor,
    local_parts::{AssetDocument, Binding, Command, Expression, ParametricDefinition},
    program::{Parameter, Program},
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
        "parametric-local-parts-test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> Result<PolyMesh, String> {
        self.calls += 1;
        if self.fail {
            return Err("injected failure".into());
        }
        mesh_model::evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn literal(value: f64) -> Expression {
    Expression::Literal { value }
}
fn reference(name: &str) -> Expression {
    Expression::Reference { name: name.into() }
}
fn add(left: Expression, right: Expression) -> Expression {
    Expression::Add {
        left: Box::new(left),
        right: Box::new(right),
    }
}
fn program() -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":2.,"min":-10.,"max":20.}},"steps":[{"name":"body","action":{"kind":"box","size":[{"parameter":"width"},2.,2.]}}]})).unwrap()
}
fn define(part: &str) -> Command {
    Command::DefinePart {
        name: part.into(),
        program: program(),
        sockets: BTreeMap::from([("top".into(), Frame::default())]),
    }
}
fn instance(name: &str, part: &str) -> Instance {
    Instance {
        name: name.into(),
        part: part.into(),
        placement: Placement::Frame {
            frame: Frame::default(),
        },
    }
}
fn definition() -> ParametricDefinition {
    ParametricDefinition {
        parameters: BTreeMap::from([(
            "width".into(),
            Parameter {
                value: 2.,
                min: -10.,
                max: 20.,
            },
        )]),
        // Lexical order deliberately places consumer before dependency.
        derived: BTreeMap::from([
            ("height".into(), add(reference("twice"), literal(1.))),
            (
                "twice".into(),
                Expression::Multiply {
                    left: Box::new(reference("width")),
                    right: Box::new(literal(2.)),
                },
            ),
        ]),
        bindings: vec![
            Binding::PartParameter {
                part: "shell".into(),
                parameter: "width".into(),
                value: reference("width"),
            },
            Binding::InstanceTranslation {
                instance: "trim".into(),
                value: [reference("twice"), literal(0.), literal(0.)],
                tolerance: 1e-6,
            },
            Binding::SocketTranslation {
                part: "shell".into(),
                socket: "top".into(),
                value: [literal(0.), literal(0.), reference("height")],
                tolerance: 1e-6,
            },
        ],
    }
}
fn setup() -> (AssetDocument, Reference) {
    let mut asset = AssetDocument::new().unwrap();
    let mut executor = Reference::default();
    asset
        .apply(
            0,
            "sources",
            vec![
                define("shell"),
                define("trim"),
                Command::SetInstances {
                    instances: vec![
                        instance("shell", "shell"),
                        instance("trim", "trim"),
                        Instance {
                            name: "snapped".into(),
                            part: "trim".into(),
                            placement: Placement::Snap {
                                target_instance: "shell".into(),
                                target_socket: "top".into(),
                                source_socket: "top".into(),
                            },
                        },
                    ],
                },
            ],
            &mut executor,
        )
        .unwrap();
    asset
        .apply(
            1,
            "graph",
            vec![Command::SetParametric {
                definition: definition(),
            }],
            &mut executor,
        )
        .unwrap();
    (asset, executor)
}
fn update(value: f64) -> Vec<Command> {
    vec![Command::SetAssetParameters {
        values: BTreeMap::from([("width".into(), value)]),
    }]
}
fn resign(value: &mut serde_json::Value) {
    let bytes = serde_json::to_vec(&value["payload"]).unwrap();
    let hash = bytes.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3)
    });
    value["checksum"] = json!(format!("fnv1a64:{hash:016x}"));
}
#[test]
fn dependency_graph_rejects_missing_cycles_nonfinite_and_resource_excess() {
    let mut d = definition();
    assert_eq!(d.evaluate().unwrap()["height"], 5.);
    assert_eq!(d.dependencies()["derived:height"], vec!["twice"]);
    d.derived.insert("twice".into(), reference("height"));
    assert!(d.evaluate().unwrap_err().to_string().contains("cycle"));
    d.derived.insert("twice".into(), reference("missing"));
    assert!(d.evaluate().unwrap_err().to_string().contains("missing"));
    d.derived.insert(
        "twice".into(),
        Expression::Divide {
            left: Box::new(literal(1.)),
            right: Box::new(literal(0.)),
        },
    );
    assert!(d.evaluate().unwrap_err().to_string().contains("nonfinite"));
    d.derived.clear();
    d.bindings.clear();
    let mut deep = literal(0.);
    for _ in 0..32 {
        deep = Expression::Negate {
            value: Box::new(deep),
        };
    }
    d.derived.insert("deep".into(), deep);
    assert!(d.evaluate().unwrap_err().to_string().contains("depth/node"));
    d.derived.clear();
    for i in 0..128 {
        d.derived.insert(format!("p{i}"), literal(0.));
    }
    assert!(d.evaluate().unwrap_err().to_string().contains("budget"));
}
#[test]
fn shared_update_isolated_preview_and_apply_use_same_candidate_and_preserve_f64() {
    let (mut asset, mut executor) = setup();
    let untouched = asset.part("trim").unwrap().to_json().unwrap();
    let before = asset.to_json().unwrap();
    let calls = executor.calls;
    let preview = asset.preview(2, update(3.), &mut executor);
    assert!(preview.valid, "{:?}", preview.diagnostic);
    assert_eq!(preview.revision, 2);
    let changes = preview.changes.unwrap();
    assert_eq!(changes.affected_parts, vec!["shell"]);
    assert_eq!(changes.moved_instances, vec!["trim", "snapped"]);
    assert_eq!(changes.changed_sockets, vec!["shell.top"]);
    assert_eq!(executor.calls, calls + 1);
    assert_eq!(asset.to_json().unwrap(), before);
    asset.apply(2, "resize", update(3.), &mut executor).unwrap();
    assert_eq!(executor.calls, calls + 2);
    assert_eq!(asset.part("trim").unwrap().to_json().unwrap(), untouched);
    assert_eq!(asset.inspect().evaluated_parameters["height"], 7.);
    let exact = 3.0000000000000004;
    asset.apply(3, "f64", update(exact), &mut executor).unwrap();
    assert_eq!(
        asset.inspect().parametric.unwrap().parameters["width"].value,
        exact
    );
    assert_eq!(
        asset.inspect().parts["shell"]
            .program
            .as_ref()
            .unwrap()
            .parameters["width"]
            .value,
        exact
    );
}
#[test]
fn failed_geometry_executor_and_manual_conflicts_publish_nothing() {
    let (mut asset, mut executor) = setup();
    let before = asset.to_json().unwrap();
    let invalid = asset.preview(2, update(-1.), &mut executor);
    assert!(!invalid.valid);
    assert!(invalid.changes.is_none());
    let diagnostic = invalid.diagnostic.unwrap();
    assert_eq!(diagnostic.part.as_deref(), Some("shell"));
    assert_eq!(diagnostic.entity_scope, "unpublished_asset_candidate");
    let source = diagnostic.source.unwrap();
    assert_eq!(source["code"], "program_failed");
    assert_eq!(source["step"], "body");
    assert_eq!(source["entity_scope"], "unpublished_candidate");
    assert_eq!(source["cause"]["code"], "invalid_geometry");
    assert!(
        asset
            .apply(2, "negative", update(-1.), &mut executor)
            .is_err()
    );
    executor.fail = true;
    assert!(
        asset
            .apply(2, "executor", update(3.), &mut executor)
            .is_err()
    );
    executor.fail = false;
    let manual = Command::EditPart {
        part: "shell".into(),
        commands: vec![PartCommand::SetParameters {
            values: BTreeMap::from([("width".into(), 4.)]),
        }],
    };
    assert!(
        asset
            .apply(2, "manual", vec![manual], &mut executor)
            .is_err()
    );
    assert!(
        asset
            .apply(
                2,
                "bake",
                vec![Command::EditPart {
                    part: "shell".into(),
                    commands: vec![PartCommand::BakeProgram {}]
                }],
                &mut executor
            )
            .is_err()
    );
    let mut instances = asset.inspect().instances;
    if let Placement::Frame { frame } = &mut instances[1].placement {
        frame.translation[0] = 100.;
    }
    assert!(
        asset
            .apply(
                2,
                "manual-placement",
                vec![Command::SetInstances { instances }],
                &mut executor
            )
            .is_err()
    );
    assert_eq!(asset.to_json().unwrap(), before);
    assert_eq!(
        asset
            .preview(1, update(3.), &mut executor)
            .diagnostic
            .unwrap()
            .code,
        "stale_revision"
    );
}
#[test]
fn translation_conversion_uses_explicit_tolerance_and_keeps_rotation() {
    let (mut asset, mut executor) = setup();
    let before = asset.to_json().unwrap();
    let mut d = definition();
    d.bindings[1] = Binding::InstanceTranslation {
        instance: "trim".into(),
        value: [literal(0.1), literal(0.), literal(0.)],
        tolerance: 0.,
    };
    assert!(
        asset
            .apply(
                2,
                "conversion",
                vec![Command::SetParametric {
                    definition: d.clone()
                }],
                &mut executor
            )
            .is_err()
    );
    assert_eq!(asset.to_json().unwrap(), before);
    d.bindings[1] = Binding::InstanceTranslation {
        instance: "trim".into(),
        value: [literal(f64::MIN_POSITIVE), literal(0.), literal(0.)],
        tolerance: 1.,
    };
    assert!(
        asset
            .preview(
                2,
                vec![Command::SetParametric { definition: d }],
                &mut executor
            )
            .diagnostic
            .unwrap()
            .message
            .contains("conversion")
    );
    let rotation = asset.resolve().unwrap().instances[1].frame.rotation;
    asset.apply(2, "move", update(3.), &mut executor).unwrap();
    assert_eq!(
        asset.resolve().unwrap().instances[1].frame.rotation,
        rotation
    );
}
#[test]
fn binding_definitions_execute_new_parts_with_final_values_once() {
    let mut asset = AssetDocument::new().unwrap();
    let mut executor = Reference::default();
    let mut d = definition();
    d.parameters.get_mut("width").unwrap().value = 3.;
    d.bindings.truncate(1);
    asset
        .apply(
            0,
            "together",
            vec![define("shell"), Command::SetParametric { definition: d }],
            &mut executor,
        )
        .unwrap();
    assert_eq!(executor.calls, 1);
    assert_eq!(
        asset.inspect().parts["shell"]
            .program
            .as_ref()
            .unwrap()
            .parameters["width"]
            .value,
        3.
    );
    AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
}
#[test]
fn native_retains_graph_history_replay_and_old_format_without_new_capability() {
    let (mut asset, mut executor) = setup();
    asset.apply(2, "resize", update(3.), &mut executor).unwrap();
    asset.undo(3).unwrap();
    let mut loaded = AssetDocument::from_json(&asset.to_json().unwrap()).unwrap();
    assert_eq!(loaded.inspect().evaluated_parameters["width"], 2.);
    loaded.redo(4).unwrap();
    assert_eq!(loaded.inspect().evaluated_parameters["width"], 3.);
    let calls = executor.calls;
    assert!(
        loaded
            .apply(0, "resize", update(3.), &mut executor)
            .unwrap()
            .replayed
    );
    assert_eq!(executor.calls, calls);
    loaded.undo(5).unwrap();
    loaded.undo(6).unwrap(); // graph now only in redo/retained ledger
    assert!(loaded.inspect().parametric.is_none());
    let text = loaded.to_json().unwrap();
    let mut tamper: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        tamper["payload"]["required_capabilities"],
        json!(["local_parts_v1", "parametric_local_parts_v1"])
    );
    tamper["payload"]["required_capabilities"] = json!(["local_parts_v1"]);
    resign(&mut tamper);
    assert!(AssetDocument::from_json(&serde_json::to_string(&tamper).unwrap()).is_err());
    let mut tamper: serde_json::Value = serde_json::from_str(&text).unwrap();
    tamper["payload"]["records"][2]["commands"][0]["values"]["width"] = json!(4.);
    resign(&mut tamper);
    assert!(AssetDocument::from_json(&serde_json::to_string(&tamper).unwrap()).is_err());
    let mut old = AssetDocument::new().unwrap();
    old.apply(0, "old", vec![define("shell")], &mut executor)
        .unwrap();
    let old_text = old.to_json().unwrap();
    let old_value: serde_json::Value = serde_json::from_str(&old_text).unwrap();
    assert_eq!(
        old_value["payload"]["required_capabilities"],
        json!(["local_parts_v1"])
    );
    assert!(
        old_value["payload"]["snapshots"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s.get("parametric").is_none())
    );
    assert_eq!(
        AssetDocument::from_json(&old_text)
            .unwrap()
            .to_json()
            .unwrap(),
        old_text
    );
}

#[test]
fn preview_preserves_failed_goal_measurements_without_mutation() {
    let (asset, mut executor) = setup();
    let before = asset.to_json().unwrap();
    let commands = vec![Command::EditPart {
        part: "shell".into(),
        commands: vec![PartCommand::CheckGoals {
            goals: vec![mesh_document::guards::Goal::Topology {
                vertices: 0,
                edges: 0,
                faces: 0,
                components: 0,
                closed_components: 0,
            }],
        }],
    }];
    let preview = asset.preview(2, commands, &mut executor);
    assert!(!preview.valid);
    let diagnostic = preview.diagnostic.unwrap();
    assert_eq!(diagnostic.part.as_deref(), Some("shell"));
    let source = diagnostic.source.unwrap();
    assert_eq!(source["code"], "goal_failed");
    assert_eq!(source["report"]["passed"], false);
    assert_eq!(
        source["report"]["results"][0]["measured"],
        json!([8., 12., 6., 1., 1.])
    );
    assert_eq!(asset.to_json().unwrap(), before);
}
