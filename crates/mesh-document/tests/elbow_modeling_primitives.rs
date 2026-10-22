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
            "attached_loft",
            include_str!("../../../docs/examples/attached-loft.jsonl"),
        ),
        (
            "variable_shell",
            include_str!("../../../docs/examples/variable-shell.jsonl"),
        ),
        (
            "angled_profile_bevel",
            include_str!("../../../docs/examples/angled-profile-bevel.jsonl"),
        ),
        (
            "nonplanar_quad_fill",
            include_str!("../../../docs/examples/nonplanar-quad-fill.jsonl"),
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
fn all_elbow_modeling_programs_preview_regenerate_replay_and_continue_after_load() {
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
        // Fail inside regeneration of this new primitive, not at the unrelated
        // direct-edit guard for active programs.
        let mut invalid_program = doc.content().program.clone().unwrap().definition;
        let value = serde_json::to_value(&invalid_program).unwrap();
        let mut value = value;
        let edit = value["steps"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|step| step["action"]["operation"]["kind"] == name)
            .unwrap();
        match name {
            "attached_loft" => edit["action"]["operation"]["params"]["sections"] = json!([]),
            "variable_shell" => edit["action"]["operation"]["thickness"] = json!(0),
            "angled_profile_bevel" => {
                edit["action"]["operation"]["profile"] = json!([[0, 1], [0, 1]])
            }
            "nonplanar_quad_fill" => {
                edit["action"]["operation"]["params"]["anchor_tolerance"] = json!(0)
            }
            _ => unreachable!(),
        }
        invalid_program = serde_json::from_value(value).unwrap();
        let invalid = Command::ReplaceProgram {
            program: invalid_program,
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
fn custom_profile_reference_target_rejects_wrong_kind_count_and_forward_dependency() {
    let (_, example) = fixtures()
        .into_iter()
        .find(|(n, _)| *n == "angled_profile_bevel")
        .unwrap();
    let (program, _) = data(example);
    let original = serde_json::to_value(program).unwrap();
    for mode in 0..3 {
        let mut bad = original.clone();
        let step = bad["steps"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|s| s["action"]["operation"]["kind"] == "angled_profile_bevel")
            .unwrap();
        let target = &mut step["action"]["operation"]["reference_face"];
        match mode {
            0 => target["entity_kind"] = json!("vertex"),
            1 => target["max_count"] = json!(2),
            _ => {
                target["source"] =
                    json!({"kind":"output","step":"missing_later_step","role":"faces"})
            }
        }
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        let before = doc.content().clone();
        assert!(
            doc.apply_commands(
                "bad",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(bad).unwrap()
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), 0);
    }
}

#[test]
fn attached_loft_secondary_target_is_count_checked_and_tracks_dependencies() {
    let (_, example) = fixtures()
        .into_iter()
        .find(|(n, _)| *n == "attached_loft")
        .unwrap();
    let (program, _) = data(example);
    let original = serde_json::to_value(program).unwrap();
    for mode in 0..4 {
        let mut bad = original.clone();
        let step = bad["steps"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|s| s["action"]["operation"]["kind"] == "attached_loft")
            .unwrap();
        let target = &mut step["action"]["operation"]["second"];
        match mode {
            0 => target["entity_kind"] = json!("face"),
            1 => target["min_count"] = json!(0),
            2 => target["max_count"] = json!(65),
            _ => {
                target["source"] = json!({"kind":"output","step":"future","role":"edges.frontier"})
            }
        }
        let mut doc = Document::new(PolyMesh::default()).unwrap();
        let before = doc.content().clone();
        assert!(
            doc.apply_commands(
                "bad",
                vec![Command::DefineProgram {
                    program: serde_json::from_value(bad).unwrap()
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(doc.content(), &before);
        assert_eq!(doc.revision(), 0);
    }
}
