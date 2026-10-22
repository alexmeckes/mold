use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::{Value, json};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixtures() -> [(&'static str, &'static str); 4] {
    [
        (
            "offset_internal_edge_loop",
            include_str!("../../../docs/examples/offset-internal-edge-loop.jsonl"),
        ),
        (
            "resample_boundary",
            include_str!("../../../docs/examples/resample-boundary.jsonl"),
        ),
        (
            "curved_bridge",
            include_str!("../../../docs/examples/curved-bridge.jsonl"),
        ),
        (
            "surface_wireframe",
            include_str!("../../../docs/examples/surface-wireframe.jsonl"),
        ),
    ]
}

fn data(session: &str) -> (Program, Vec<Command>) {
    let lines: Vec<Value> = session
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let program = lines
        .iter()
        .find_map(|r| r["commands"][0].get("program"))
        .unwrap();
    let update = lines
        .iter()
        .find(|r| r["commands"][0]["command"] == "set_parameters")
        .unwrap();
    (
        serde_json::from_value(program.clone()).unwrap(),
        serde_json::from_value(update["commands"].clone()).unwrap(),
    )
}
#[test]
fn all_loop_connection_programs_preview_regenerate_replay_and_continue_after_load() {
    for (name, session) in fixtures() {
        let (program, update) = data(session);
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        let commands = vec![Command::DefineProgram { program }];
        let before = doc.content().clone();
        let prepared = doc
            .prepare_commands(name, commands.clone(), &mut Reference)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), 0);
        let initial = prepared.preview().clone();
        doc.commit(prepared).unwrap();
        assert!(
            doc.apply_commands(name, commands, &mut Reference)
                .unwrap()
                .replayed
        );
        let mut reopened = Document::from_json(&doc.to_json().unwrap()).unwrap();
        doc.apply_commands("regenerate", update.clone(), &mut Reference)
            .unwrap();
        reopened
            .apply_commands("regenerate", update, &mut Reference)
            .unwrap();
        assert_eq!(doc.content(), reopened.content());
        assert_ne!(doc.mesh(), &initial.mesh, "{name}");
        let changed = doc.content().clone();
        let rev = doc.revision();
        let invalid = Command::Operation {
            operation: Operation::ResampleBoundary {
                edges: vec![],
                seed: VertexId(0),
                pins: vec![],
                count: 0,
            },
            output_prefix: None,
        };
        assert!(
            doc.apply_commands("invalid", vec![invalid], &mut Reference)
                .is_err()
        );
        assert_eq!(doc.content(), &changed);
        assert_eq!(doc.revision(), rev);
        doc.undo().unwrap();
        assert_eq!(doc.content(), &initial);
        doc.redo().unwrap();
        assert_eq!(doc.content(), &changed);
    }
}
#[test]
fn secondary_targets_require_kind_cardinality_and_prior_dependencies() {
    for (name, session) in fixtures() {
        let (program, _) = data(session);
        let original = serde_json::to_value(&program).unwrap();
        let field = match name {
            "offset_internal_edge_loop" => "side_faces",
            "resample_boundary" => "seed",
            "curved_bridge" => "second",
            _ => continue,
        };
        for mode in 0..3 {
            let mut bad = original.clone();
            let step = bad["steps"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|s| s["action"]["operation"]["kind"] == name)
                .unwrap();
            let target = &mut step["action"]["operation"][field];
            match mode {
                0 => target["entity_kind"] = json!(if field == "seed" { "face" } else { "vertex" }),
                1 => target["min_count"] = json!(0),
                _ => {
                    target["source"] =
                        json!({"kind":"output","step":"missing_later_step","role":"faces"})
                }
            }
            let mut doc = Document::new(PolyMesh::default()).unwrap();
            let before = doc.content().clone();
            let bad: Program = serde_json::from_value(bad).unwrap();
            assert!(
                doc.apply_commands(
                    "bad",
                    vec![Command::DefineProgram { program: bad }],
                    &mut Reference
                )
                .is_err(),
                "{name} mode{mode}"
            );
            assert_eq!(doc.content(), &before);
            assert_eq!(doc.revision(), 0);
        }
    }
}

#[test]
fn resample_count_replacement_updates_named_loop_and_reopens() {
    let (_, session) = fixtures()
        .into_iter()
        .find(|(name, _)| *name == "resample_boundary")
        .unwrap();
    let (program, _) = data(session);
    let mut document = Document::new(PolyMesh::default()).unwrap();
    document
        .apply_commands(
            "initial",
            vec![Command::DefineProgram {
                program: program.clone(),
            }],
            &mut Reference,
        )
        .unwrap();
    let original = document.content().clone();
    let mut changed = serde_json::to_value(program).unwrap();
    let step = changed["steps"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|s| s["action"]["operation"]["kind"] == "resample_boundary")
        .unwrap();
    let output_name = format!("{}.edges.loop", step["name"].as_str().unwrap());
    step["action"]["operation"]["count"] = json!(12);
    document
        .apply_commands(
            "replace",
            vec![Command::ReplaceProgram {
                program: serde_json::from_value(changed).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(document.content().outputs[&output_name].entities.len(), 12);
    assert_ne!(document.mesh().vertices.len(), original.mesh.vertices.len());
    let reopened = Document::from_json(&document.to_json().unwrap()).unwrap();
    assert_eq!(document.content(), reopened.content());
    document.undo().unwrap();
    assert_eq!(document.content(), &original);
}
