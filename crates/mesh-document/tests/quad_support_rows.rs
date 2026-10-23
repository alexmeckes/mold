use mesh_document::*;
use mesh_model::*;
use serde_json::json;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn source() -> PolyMesh {
    obj::import_obj(
        include_str!("../../../docs/examples/quad-support-strip.obj"),
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh
}
fn program() -> program::Program {
    serde_json::from_str(include_str!(
        "../../../docs/examples/quad-support-rows-program.json"
    ))
    .unwrap()
}
#[test]
fn generated_row_and_physical_profile_replay_regenerate_native_and_history() {
    let mut d = Document::new(source()).unwrap();
    let command = Command::DefineProgram { program: program() };
    let receipt = d
        .apply_commands("rows", vec![command.clone()], &mut Reference)
        .unwrap();
    assert!(!receipt.replayed);
    assert_eq!(d.mesh().faces.len(), 8);
    assert_eq!(d.resolve_selection("$support.edges.row").unwrap().len(), 5);
    assert_eq!(
        d.resolve_selection("$spacing.vertices.pinned")
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        d.resolve_selection("$spacing.vertices.moved")
            .unwrap()
            .len(),
        3
    );
    assert!(
        d.apply_commands("rows", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let before = d.content().clone();
    let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(loaded.content(), &before);
    loaded
        .apply_commands(
            "profile",
            vec![Command::SetParameters {
                values: [
                    ("distance".into(), 0.025),
                    ("taper".into(), 0.8),
                    ("anchor_tolerance".into(), 0.00002),
                ]
                .into(),
            }],
            &mut Reference,
        )
        .unwrap();
    assert_eq!(loaded.mesh().faces.len(), 8);
    assert_ne!(loaded.mesh().vertices, before.mesh.vertices);
    assert_eq!(loaded.mesh().edges.len(), before.mesh.edges.len());
    let fields = |mesh: &PolyMesh| {
        mesh.faces
            .values()
            .map(|f| (f.corner_uvs.clone(), f.material, f.shading))
            .collect::<Vec<_>>()
    };
    assert_eq!(fields(loaded.mesh()), fields(&before.mesh));
    assert_eq!(
        loaded
            .resolve_selection("$spacing.vertices.moved")
            .unwrap()
            .len(),
        3
    );
    let base = source();
    for (v, point) in base.vertices {
        assert_eq!(loaded.mesh().vertices[&v], point);
    }

    loaded.undo().unwrap();
    assert_eq!(loaded.content(), &before);
    loaded.redo().unwrap();
    assert_eq!(
        loaded
            .resolve_selection("$spacing.edges.row")
            .unwrap()
            .len(),
        5
    );
}
#[test]
fn invalid_strip_and_profile_rollback_prior_commands_atomically() {
    let mut d = Document::new(source()).unwrap();
    let before = d.content().clone();
    let commands = |end| {
        vec![
            Command::SetSelection {
                name: "strip".into(),
                selection: Selection::faces(d.mesh().faces.keys().copied()),
            },
            Command::ApplyToSelection {
                name: "$strip".into(),
                operation: SelectionOperation::SolvedQuadStripInsert {
                    params: solved_quad_strip_insert::Params {
                        start_anchor: [1., 0., 0.],
                        end_anchor: end,
                        anchor_tolerance: 0.00001,
                        max_distance: 0.1,
                    },
                },
                output_prefix: Some("support".into()),
            },
        ]
    };
    let bad = commands([4., 1., 0.]);
    assert!(d.apply_commands("bad", bad, &mut Reference).is_err());
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), 0);
    let good = vec![
        Command::SetSelection {
            name: "strip".into(),
            selection: Selection::faces(d.mesh().faces.keys().copied()),
        },
        Command::ApplyToSelection {
            name: "$strip".into(),
            operation: SelectionOperation::SolvedQuadStripInsert {
                params: solved_quad_strip_insert::Params {
                    start_anchor: [1., 0., 0.],
                    end_anchor: [3., 1., 0.],
                    anchor_tolerance: 0.00001,
                    max_distance: 0.1,
                },
            },
            output_prefix: Some("support".into()),
        },
    ];
    d.apply_commands("good", good, &mut Reference).unwrap();
    let request: serde_json::Value = serde_json::from_str(
        include_str!("../../../docs/examples/quad-support-rows.jsonl")
            .lines()
            .nth(6)
            .unwrap(),
    )
    .unwrap();
    let mut p: profile_quad_row::Params =
        serde_json::from_value(request["commands"][0]["operation"]["params"].clone()).unwrap();
    for s in &mut p.profile {
        s.distance = 1000.;
    }
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad-profile",
            vec![
                Command::SetSelection {
                    name: "scratch".into(),
                    selection: Selection::faces(d.mesh().faces.keys().copied())
                },
                Command::ApplyToSelection {
                    name: "$support.edges.row".into(),
                    operation: SelectionOperation::ProfileQuadRow {
                        params: Box::new(p)
                    },
                    output_prefix: Some("bad".into())
                }
            ],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert!(d.resolve_selection("$scratch").is_err());
    let _:SelectionOperation=serde_json::from_value(json!({"kind":"solved_quad_strip_insert","params":{"start_anchor":[1,0,0],"end_anchor":[3,1,0],"anchor_tolerance":0.00001,"max_distance":0.1}})).unwrap();
}
