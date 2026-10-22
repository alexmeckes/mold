use mesh_document::program_variable_shell::SelectionThicknessWeight;
use mesh_document::*;
use mesh_model::variable_shell::ShellPlacement;
use mesh_model::*;
use serde_json::{Value, json};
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
fn definition() -> Value {
    let request: Value = serde_json::from_str(
        include_str!("../../../docs/examples/variable-shell.jsonl")
            .lines()
            .nth(1)
            .unwrap(),
    )
    .unwrap();
    request["commands"][0]["program"].clone()
}
fn define(d: &mut Document, definition: Value) -> Result<CommitReceipt> {
    d.apply_commands(
        "define",
        vec![Command::DefineProgram {
            program: serde_json::from_value(definition).unwrap(),
        }],
        &mut Reference,
    )
}
fn must_reject(definition: Value) {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    assert!(define(&mut d, definition).is_err());
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
#[test]
fn secondary_weight_targets_reject_kind_count_dependencies_overlap_and_outside_vertices() {
    let source = definition();
    for kind in ["face", "edge"] {
        let mut bad = source.clone();
        bad["steps"][1]["action"]["operation"]["weights"][0]["target"]["entity_kind"] = json!(kind);
        must_reject(bad);
    }
    for count in [0, 1, 3] {
        let mut bad = source.clone();
        let target = &mut bad["steps"][1]["action"]["operation"]["weights"][0]["target"];
        target["min_count"] = json!(count);
        target["max_count"] = json!(count);
        must_reject(bad);
    }
    for future in ["armor", "missing"] {
        let mut bad = source.clone();
        bad["steps"][1]["action"]["operation"]["weights"][0]["target"]["source"] =
            json!({"kind":"output","step":future,"role":"vertices.back"});
        must_reject(bad);
    }
    let mut overlap = source.clone();
    let group = overlap["steps"][1]["action"]["operation"]["weights"][0].clone();
    overlap["steps"][1]["action"]["operation"]["weights"]
        .as_array_mut()
        .unwrap()
        .push(group);
    must_reject(overlap);
    let mut bad = source;
    bad["steps"][1]["action"]["operation"]["weights"][0]["weight"] = json!(0);
    must_reject(bad);
}
#[test]
fn regeneration_resolves_moving_weight_targets_and_keeps_exact_corner_fields() {
    let mut definition = definition();
    definition["parameters"]["width"] = json!({"value":4,"min":2,"max":8});
    definition["steps"][0]["action"]["size"][0] = json!({"parameter":"width"});
    // Semantic positive-X half-space follows the right-hand vertices as width changes.
    definition["steps"][1]["action"]["operation"]["weights"][0]["target"]["source"]["query"]["min"] =
        json!([0.1, -1, 0]);
    definition["steps"][1]["action"]["operation"]["weights"][0]["target"]["source"]["query"]["max"] =
        json!([10, 1, 0]);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    define(&mut d, definition).unwrap();
    let old_output = d.content().outputs["armor.back"].clone();
    let old_front = d.content().outputs["armor.vertices.front"].clone();
    let old_mesh = d.mesh().clone();
    d.apply_commands(
        "regenerate",
        vec![Command::SetParameters {
            values: BTreeMap::from([
                ("width".into(), 6.),
                ("thickness".into(), 0.15),
                ("reinforcement".into(), 2.5),
            ]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(d.content().outputs["armor.back"], old_output);
    assert_ne!(d.content().outputs["armor.vertices.front"], old_front);
    assert_ne!(*d.mesh(), old_mesh);
    for entity in &d.content().outputs["armor.vertices.back"].entities {
        let EntityRef::Vertex(v) = entity else {
            panic!("expected vertex")
        };
        let p = d.mesh().vertices[v];
        assert!((p[0].abs() - 3.).abs() < 1e-6);
        let expected = if p[0] > 0. { -0.375 } else { -0.15 };
        assert!((p[2] - expected).abs() < 1e-6);
    }
    for role in ["armor.front", "armor.back"] {
        for entity in &d.content().outputs[role].entities {
            let EntityRef::Face(id) = entity else {
                panic!("expected face")
            };
            let f = &d.mesh().faces[id];
            for (i, v) in f.vertices.iter().enumerate() {
                let p = d.mesh().vertices[v];
                assert_eq!(
                    f.corner_uvs[i],
                    [
                        if p[0] > 0. { 1. } else { 0. },
                        if p[1] > 0. { 1. } else { 0. }
                    ]
                );
            }
        }
    }
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
}
fn sheet() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [4., 2.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
#[test]
fn named_selection_groups_are_live_nonempty_vertex_only_disjoint_and_inside_sheet() {
    let mut d = Document::new(sheet()).unwrap();
    let face = *d.mesh().faces.keys().next().unwrap();
    let right = d
        .mesh()
        .vertices
        .iter()
        .filter(|(_, p)| p[0] > 0.)
        .map(|(&v, _)| EntityRef::Vertex(v))
        .collect::<Vec<_>>();
    d.apply_commands(
        "select",
        vec![
            Command::SetSelection {
                name: "sheet".into(),
                selection: Selection::faces([face]),
            },
            Command::SetSelection {
                name: "right".into(),
                selection: Selection { entities: right },
            },
        ],
        &mut Reference,
    )
    .unwrap();
    let operation = |weights| Command::ApplyToSelection {
        name: "sheet".into(),
        operation: SelectionOperation::VariableShell {
            thickness: 0.1,
            placement: ShellPlacement::Inward,
            weights,
        },
        output_prefix: Some("shell".into()),
    };
    let group = SelectionThicknessWeight {
        selection: "right".into(),
        weight: 2.,
    };
    let before = d.content().clone();
    let revision = d.revision();
    for (name, weights) in [
        ("overlap", vec![group.clone(), group.clone()]),
        (
            "wrong-kind",
            vec![SelectionThicknessWeight {
                selection: "sheet".into(),
                weight: 2.,
            }],
        ),
        (
            "missing",
            vec![SelectionThicknessWeight {
                selection: "absent".into(),
                weight: 2.,
            }],
        ),
    ] {
        assert!(
            d.apply_commands(name, vec![operation(weights)], &mut Reference)
                .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
    d.apply_commands("shell", vec![operation(vec![group])], &mut Reference)
        .unwrap();
    for entity in &d.content().outputs["shell.vertices.back"].entities {
        let EntityRef::Vertex(v) = entity else {
            panic!("vertex")
        };
        let p = d.mesh().vertices[v];
        assert!((p[2] - if p[0] > 0. { -0.2 } else { -0.1 }).abs() < 1e-6);
    }
}

#[test]
fn named_weight_groups_reject_empty_and_vertices_outside_selected_components() {
    let mut m = sheet();
    let original = m.clone();
    let mut remap = BTreeMap::new();
    for (&old, &p) in &original.vertices {
        let id = VertexId(m.next_id);
        m.next_id += 1;
        m.vertices.insert(id, [p[0] + 20., p[1], p[2]]);
        remap.insert(old, id);
    }
    for f in original.faces.values() {
        let id = FaceId(m.next_id);
        m.next_id += 1;
        let mut f = f.clone();
        f.vertices = f.vertices.iter().map(|v| remap[v]).collect();
        m.faces.insert(id, f);
    }
    for e in original.edges.values() {
        let id = EdgeId(m.next_id);
        m.next_id += 1;
        let mut e = e.clone();
        e.vertices = e.vertices.map(|v| remap[&v]);
        m.edges.insert(id, e);
    }
    let orphan = *remap.values().next().unwrap();
    let mut d = Document::new(m).unwrap();
    let face = *d.mesh().faces.keys().next().unwrap();
    d.apply_commands(
        "select",
        vec![
            Command::SetSelection {
                name: "sheet".into(),
                selection: Selection::faces([face]),
            },
            Command::SetSelection {
                name: "outside".into(),
                selection: Selection {
                    entities: vec![EntityRef::Vertex(orphan)],
                },
            },
            Command::SetSelection {
                name: "empty".into(),
                selection: Selection { entities: vec![] },
            },
        ],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    for name in ["outside", "empty"] {
        assert!(
            d.apply_commands(
                name,
                vec![Command::ApplyToSelection {
                    name: "sheet".into(),
                    operation: SelectionOperation::VariableShell {
                        thickness: 0.1,
                        placement: ShellPlacement::Inward,
                        weights: vec![SelectionThicknessWeight {
                            selection: name.into(),
                            weight: 2.
                        }]
                    },
                    output_prefix: Some("shell".into())
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
