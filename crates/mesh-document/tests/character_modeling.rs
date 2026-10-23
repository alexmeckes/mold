use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, plan: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(plan).map_err(|e| e.to_string())
    }
}
fn fixture() -> Program {
    let line: Value = include_str!("../../../docs/examples/character-shaping.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["command"] == "apply")
        .unwrap();
    serde_json::from_value(line["commands"][0]["program"].clone()).unwrap()
}
fn empty() -> Document {
    Document::new(PolyMesh::default()).unwrap()
}
#[test]
fn masked_shape_semantic_targets_preview_replay_regenerate_native_undo_and_redo() {
    let mut doc = empty();
    let commands = vec![Command::DefineProgram { program: fixture() }];
    let before = doc.content().clone();
    let prepared = doc
        .prepare_commands("shape", commands.clone(), &mut Reference)
        .unwrap();
    assert_eq!(doc.content(), &before);
    assert_eq!(doc.revision(), 0);
    let initial = prepared.preview().clone();
    doc.commit(prepared).unwrap();
    assert_eq!(doc.content(), &initial);
    assert!(
        doc.apply_commands("shape", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    assert_eq!(
        doc.content().outputs["shape.vertices.moved"].entities.len(),
        4
    );
    assert_eq!(
        doc.content().outputs["shape.vertices.pinned"]
            .entities
            .len(),
        4
    );
    for p in doc.mesh().vertices.values() {
        assert!(p[0] == -1. || p[0] == 1.1);
    }
    let mut reopened = Document::from_json(&doc.to_json().unwrap()).unwrap();
    let update = vec![Command::SetParameters {
        values: BTreeMap::from([("amount".into(), 0.4), ("mask_weight".into(), 0.75)]),
    }];
    doc.apply_commands("regenerate", update.clone(), &mut Reference)
        .unwrap();
    reopened
        .apply_commands("regenerate", update, &mut Reference)
        .unwrap();
    assert_eq!(reopened.content(), doc.content());
    for p in doc.mesh().vertices.values() {
        assert!(p[0] == -1. || p[0] == 1.3);
    }
    let changed = doc.content().clone();
    let revision = doc.revision();
    assert!(
        doc.apply_commands(
            "bad-weight",
            vec![Command::SetParameters {
                values: BTreeMap::from([("mask_weight".into(), -0.1)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(doc.content(), &changed);
    assert_eq!(doc.revision(), revision);
    doc.undo().unwrap();
    assert_eq!(doc.content(), &initial);
    doc.redo().unwrap();
    assert_eq!(doc.content(), &changed);
}
#[test]
fn secondary_seed_pin_and_mask_targets_validate_kind_counts_dependencies_and_coverage() {
    let original = serde_json::to_value(fixture()).unwrap();
    for field in ["seeds", "pins", "masks"] {
        for mode in 0..5 {
            let mut value = original.clone();
            let operation = &mut value["steps"][1]["action"]["operation"];
            let target = if field == "masks" {
                &mut operation[field][0]["target"]
            } else {
                &mut operation[field]
            };
            match mode {
                0 => target["entity_kind"] = json!("face"),
                1 => target["min_count"] = json!(0),
                2 => target["max_count"] = json!(16385),
                3 => {
                    target["source"] =
                        json!({"kind":"output","step":"future","role":"vertices.moved"})
                }
                _ => {
                    target["source"] = json!({"kind":"query","query":{"kind":"vertex_bounds","min":[9,9,9],"max":[10,10,10]}})
                }
            }
            let mut doc = empty();
            let before = doc.content().clone();
            let result = doc.apply_commands(
                format!("{field}-{mode}"),
                vec![Command::DefineProgram {
                    program: serde_json::from_value(value).unwrap(),
                }],
                &mut Reference,
            );
            assert!(result.is_err(), "{field}-{mode}");
            assert_eq!(doc.content(), &before);
            assert_eq!(doc.revision(), 0);
        }
    }
    let mut value = original;
    let group = value["steps"][1]["action"]["operation"]["masks"][0].clone();
    value["steps"][1]["action"]["operation"]["masks"]
        .as_array_mut()
        .unwrap()
        .push(group);
    let mut doc = empty();
    assert!(
        doc.apply_commands(
            "overlap",
            vec![Command::DefineProgram {
                program: serde_json::from_value(value).unwrap()
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(doc.revision(), 0);
}
#[test]
fn selection_secondary_targets_require_vertices_and_late_failures_publish_nothing() {
    let mut doc = empty();
    doc.apply_commands(
        "box",
        vec![Command::Operation {
            operation: Operation::Primitive(Primitive::Box { size: [2.; 3] }),
            output_prefix: Some("cage".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    let ids: Vec<_> = doc.mesh().vertices.keys().map(|v| v.0).collect();
    doc.set_selection("all", EntityKind::Vertex, ids.clone())
        .unwrap();
    doc.set_selection("seed", EntityKind::Vertex, vec![ids[0]])
        .unwrap();
    doc.set_selection(
        "faces",
        EntityKind::Face,
        doc.mesh().faces.keys().map(|f| f.0).collect(),
    )
    .unwrap();
    let good:SelectionOperation=serde_json::from_value(json!({"kind":"character_shape","seeds":"$seed","params":{"kind":"masked_transform","center":[0,0,0],"matrix":[[1,0,0],[0,1,0],[0,0,1]],"offset":[0.1,0,0],"radius":10,"falloff":"constant","symmetry":null}})).unwrap();
    let before = doc.content().clone();
    let revision = doc.revision();
    let mut bad = serde_json::to_value(&good).unwrap();
    bad["pins"] = json!("$faces");
    assert!(
        doc.apply_commands(
            "bad-kind",
            vec![Command::ApplyToSelection {
                name: "$all".into(),
                operation: serde_json::from_value(bad).unwrap(),
                output_prefix: None
            }],
            &mut Reference
        )
        .is_err()
    );
    let valid = Command::ApplyToSelection {
        name: "$all".into(),
        operation: good,
        output_prefix: Some("shape".into()),
    };
    assert!(
        doc.apply_commands(
            "late",
            vec![
                valid.clone(),
                Command::Operation {
                    operation: Operation::CharacterShape {
                        vertices: vec![],
                        seeds: vec![],
                        pins: vec![],
                        masks: vec![],
                        params: Box::new(character_shape::CharacterShapeParams::VolumeRelax {
                            iterations: 0,
                            strength: 0.,
                            symmetry: None
                        })
                    },
                    output_prefix: None
                }
            ],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(doc.content(), &before);
    assert_eq!(doc.revision(), revision);
    doc.apply_commands("valid", vec![valid], &mut Reference)
        .unwrap();
}
#[test]
fn scalar_sculpt_symmetrize_and_volume_relax_controls_compile_and_regenerate() {
    let mut base = serde_json::to_value(fixture()).unwrap();
    base["steps"].as_array_mut().unwrap().remove(0);
    base["steps"][0]["action"]["target"] = json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[-3,-3,-3],"max":[3,3,3]}},"entity_kind":"vertex","min_count":6,"max_count":6});
    base["steps"][0]["action"]["operation"]["seeds"] = json!({"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[1,0,0],"max":[1,0,0]}},"entity_kind":"vertex","min_count":1,"max_count":1});
    let scalar = json!({"parameter":"amount"});
    let cases = [
        json!({"kind":"volume_relax","iterations":2,"strength":scalar,"symmetry":null}),
        json!({"kind":"symmetrize","plane":{"origin":[0,0,0],"normal":[1,0,0]},"direction":"average","tolerance":scalar}),
        json!({"kind":"sculpt","strokes":[{"seed_index":0,"radius":10,"strength":scalar,"falloff":"constant","brush":{"kind":"grab","offset":[0.1,0,0]}}],"symmetry":null}),
        json!({"kind":"sculpt","strokes":[{"seed_index":0,"radius":10,"strength":scalar,"falloff":"constant","brush":{"kind":"inflate"}}],"symmetry":null}),
        json!({"kind":"sculpt","strokes":[{"seed_index":0,"radius":10,"strength":scalar,"falloff":"constant","brush":{"kind":"crease","center":[0,0,0.2],"normal":[0,0,1]}}],"symmetry":null}),
        json!({"kind":"sculpt","strokes":[{"seed_index":0,"radius":10,"strength":scalar,"falloff":"constant","brush":{"kind":"smooth"}}],"symmetry":null}),
    ];
    for (i, params) in cases.into_iter().enumerate() {
        let mut value = base.clone();
        let operation = &mut value["steps"][0]["action"]["operation"];
        operation["params"] = params;
        operation["pins"] = Value::Null;
        operation["masks"] = json!([]);
        let mesh=obj::import_obj("v 1 0 0\nv 0 1 0\nv -1 0 0\nv 0 -1 0\nv 0 0 2\nv 0 0 -1\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\nf 2 1 6\nf 3 2 6\nf 4 3 6\nf 1 4 6\n",&obj::ImportOptions::default(),1).unwrap().mesh;
        let mut doc = Document::new(mesh).unwrap();
        doc.apply_commands(
            format!("scalar-{i}"),
            vec![Command::DefineProgram {
                program: serde_json::from_value(value).unwrap(),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("case {i}: {e:?}"));
        doc.apply_commands(
            format!("update-{i}"),
            vec![Command::SetParameters {
                values: BTreeMap::from([("amount".into(), 0.25)]),
            }],
            &mut Reference,
        )
        .unwrap_or_else(|e| panic!("case {i}: {e:?}"));
        let reopened = Document::from_json(&doc.to_json().unwrap()).unwrap();
        assert_eq!(doc.content(), reopened.content());
    }
}
