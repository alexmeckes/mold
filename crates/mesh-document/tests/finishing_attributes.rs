use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::json;
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn authored() -> PolyMesh {
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| [id.0 as f32 + m.vertices[v][0], m.vertices[v][2]])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    [
                        id.0 as f32 * 0.01,
                        0.3,
                        0.5 + m.vertices[v][2] * 0.1,
                        0.9 + m.vertices[v][2] * 0.05,
                    ]
                })
                .collect(),
        );
    }
    m
}
#[test]
fn generated_charts_replay_selection_parameter_undo_redo_and_native_roundtrip() {
    for kind in ["prismatic_bevel", "bevel_profile"] {
        let m = authored();
        let edge = *m
            .edges
            .iter()
            .find(|(_, e)| {
                e.vertices
                    .iter()
                    .all(|v| m.vertices[v][0] == -1. && m.vertices[v][1] == -1.)
            })
            .unwrap()
            .0;
        let mut d = Document::new(m.clone()).unwrap();
        d.set_selection("edge", EntityKind::Edge, vec![edge.0])
            .unwrap();
        let operation: SelectionOperation = serde_json::from_value(
            json!({"kind":kind,"width":0.2,"segments":4,"attribute_policy":"generated_charts"}),
        )
        .unwrap();
        d.apply_commands(
            "selection",
            vec![Command::ApplyToSelection {
                name: "edge".into(),
                operation,
                output_prefix: Some("selected".into()),
            }],
            &mut Reference,
        )
        .unwrap();
        assert_eq!(
            d.content().outputs["selected.bevel_faces"].entities.len(),
            4
        );
        let selected = d.content().clone();
        d.undo().unwrap();
        assert_eq!(d.mesh(), &m);
        d.redo().unwrap();
        assert_eq!(d.content(), &selected);
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            &selected
        );

        let mut d = Document::new(m).unwrap();
        let program: Program = serde_json::from_value(json!({"version":1,"parameters":{"width":{"value":0.2,"min":0,"max":0.4}},"steps":[{"name":"finish","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-1,-1,-1],"max":[-1,-1,1],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1},"operation":{"kind":kind,"width":{"parameter":"width"},"segments":4,"attribute_policy":"generated_charts"}}}]})).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram { program }],
            &mut Reference,
        )
        .unwrap();
        let before = d.content().clone();
        d.apply_commands(
            "resize",
            vec![Command::SetParameters {
                values: BTreeMap::from([("width".into(), 0.3)]),
            }],
            &mut Reference,
        )
        .unwrap();
        let after = d.content().clone();
        assert_ne!(before.mesh, after.mesh);
        let revision = d.revision();
        assert!(
            d.apply_commands(
                "invalid",
                vec![Command::SetParameters {
                    values: BTreeMap::from([("width".into(), 0.)])
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &after);
        assert_eq!(d.revision(), revision);
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &after);
        let loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(loaded.content(), &after);
        assert!(
            loaded
                .capabilities()
                .contains(&"finishing_attributes_v1".into())
        );
    }
}

#[test]
fn documented_json_examples_deserialize_as_direct_selection_and_program_operations() {
    let examples = include_str!("../../../docs/finishing-attributes.md")
        .split("```json\n")
        .skip(1)
        .map(|s| s.split("```").next().unwrap())
        .map(|s| serde_json::from_str::<serde_json::Value>(s).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(examples.len(), 2);
    serde_json::from_value::<Operation>(examples[0].clone()).unwrap();
    serde_json::from_value::<SelectionOperation>(examples[1].clone()).unwrap();
    serde_json::from_value::<mesh_document::program::Edit>(examples[1].clone()).unwrap();
}
