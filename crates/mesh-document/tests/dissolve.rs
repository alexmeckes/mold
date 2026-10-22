use mesh_document::*;
use mesh_model::*;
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
fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn eval(m: &PolyMesh, op: Operation) -> (OperationPlan, PolyMesh) {
    let p = plan(m, &op).unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    (p, mesh)
}
#[test]
fn all_selection_kinds_preview_replay_native_history_and_late_failure_are_atomic() {
    for kind in 0..3 {
        let m = plane();
        let face = *m.faces.keys().next().unwrap();
        let (source, selection, operation) = match kind {
            0 => {
                let edge = *m.edges.keys().next().unwrap();
                let (p, m) = eval(
                    &m,
                    Operation::SplitEdges {
                        edges: vec![edge],
                        fractions: vec![0.25, 0.5],
                    },
                );
                (
                    m,
                    Selection {
                        entities: p.vertex_roles["inserted"]
                            .iter()
                            .copied()
                            .map(EntityRef::Vertex)
                            .collect(),
                    },
                    SelectionOperation::DissolveVertices {},
                )
            }
            _ => {
                let (p, m) = eval(
                    &m,
                    Operation::SubdivideFaces {
                        faces: vec![face],
                        segments: 2,
                    },
                );
                if kind == 1 {
                    (
                        m,
                        Selection {
                            entities: p.edge_roles["interior"]
                                .iter()
                                .copied()
                                .map(EntityRef::Edge)
                                .collect(),
                        },
                        SelectionOperation::DissolveEdgesRegion {},
                    )
                } else {
                    (
                        m,
                        Selection::faces(p.output_roles["faces"].clone()),
                        SelectionOperation::DissolveFaces {},
                    )
                }
            }
        };
        let mut d = Document::new(source).unwrap();
        d.apply_commands(
            "select",
            vec![Command::SetSelection {
                name: "target".into(),
                selection,
            }],
            &mut Reference,
        )
        .unwrap();
        let before = d.content().clone();
        let revision = d.revision();
        let commands = vec![Command::ApplyToSelection {
            name: "$target".into(),
            operation,
            output_prefix: Some("dissolved".into()),
        }];
        let preview = d
            .prepare_commands("dissolve", commands.clone(), &mut Reference)
            .unwrap();
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        let candidate = preview.preview().clone();
        assert_eq!(candidate.mesh.faces.len(), 1);
        assert_eq!(candidate.outputs["dissolved.faces"].entities.len(), 1);
        assert!(
            !candidate.outputs["dissolved.edges.boundary"]
                .entities
                .is_empty()
        );
        d.commit(preview).unwrap();
        assert_eq!(d.content(), &candidate);
        assert!(
            d.apply_commands("dissolve", commands, &mut Reference)
                .unwrap()
                .replayed
        );
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            &candidate
        );
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &candidate);
        let before = d.content().clone();
        let revision = d.revision();
        let face = *d.mesh().faces.keys().next().unwrap();
        assert!(
            d.apply(
                "late-failure",
                vec![
                    Operation::SetMaterial {
                        faces: vec![face],
                        material: 7
                    },
                    Operation::DissolveVertices {
                        vertices: vec![VertexId(u64::MAX)]
                    }
                ],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}
#[test]
fn semantic_program_all_dissolve_variants_regenerate_and_check_counts() {
    let line = include_str!("../../../docs/examples/dissolve.jsonl")
        .lines()
        .nth(3)
        .unwrap();
    let request: serde_json::Value = serde_json::from_str(line).unwrap();
    let definition = request["commands"][0]["program"].clone();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "program",
        vec![Command::DefineProgram {
            program: serde_json::from_value(definition.clone()).unwrap(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.mesh().faces.len(), 6);
    assert_eq!(d.content().outputs["merged.faces"].entities.len(), 1);
    let ids = d.content().outputs["merged.faces"].clone();
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("width".into(), 3.)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_ne!(d.content().outputs["merged.faces"], ids);
    assert_eq!(
        d.mesh()
            .vertices
            .values()
            .map(|p| p[0])
            .fold(f32::NEG_INFINITY, f32::max),
        1.5
    );
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
    let before = d.content().clone();
    let revision = d.revision();
    let mut bad = definition;
    bad["steps"][2]["action"]["target"]["min_count"] = serde_json::json!(5);
    bad["steps"][2]["action"]["target"]["max_count"] = serde_json::json!(5);
    assert!(
        d.apply_commands(
            "count-failure",
            vec![Command::ReplaceProgram {
                program: serde_json::from_value(bad).unwrap()
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
}
