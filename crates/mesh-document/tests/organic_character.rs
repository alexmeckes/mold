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
    let line: Value = include_str!("../../../docs/examples/organic-character.jsonl")
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .find(|v| v["command"] == "apply")
        .unwrap();
    serde_json::from_value(line["commands"][0]["program"].clone()).unwrap()
}
#[test]
fn connected_strip_program_replay_regeneration_native_and_atomic_failure() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let commands = vec![Command::DefineProgram { program: fixture() }];
    let prepared = d
        .prepare_commands("strip", commands.clone(), &mut Reference)
        .unwrap();
    assert!(d.mesh().vertices.is_empty());
    assert_eq!(prepared.preview().mesh.faces.len(), 4);
    d.commit(prepared).unwrap();
    assert_eq!(
        d.content().outputs["strip.edges.frontier"].entities.len(),
        2
    );
    assert_eq!(
        d.content().outputs["strip.vertices.projected"]
            .entities
            .len(),
        3
    );
    assert!(
        d.apply_commands("strip", commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let original = d.content().clone();
    let mut reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    let update = vec![Command::SetParameters {
        values: BTreeMap::from([("extent".into(), 2.5)]),
    }];
    d.apply_commands("regenerate", update.clone(), &mut Reference)
        .unwrap();
    reopened
        .apply_commands("regenerate", update, &mut Reference)
        .unwrap();
    assert_eq!(d.content(), reopened.content());
    assert_eq!(
        d.mesh().vertices.values().filter(|p| p[1] == -2.5).count(),
        3
    );
    let before = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: BTreeMap::from([("extent".into(), 0.5)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), revision);
    assert_eq!(d.content(), &before);
    d.undo().unwrap();
    assert_eq!(d.content(), &original);
    d.redo().unwrap();
    assert_eq!(d.content(), &before);
}
#[test]
fn remesh_selection_preserves_pins_and_rejects_wrong_entity_or_reference() {
    let source = obj::import_obj(
        "v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3\nf 1 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let mut source = source;
    for face in source.faces.values_mut() {
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| [source.vertices[v][0], source.vertices[v][1]])
            .collect();
    }
    for edge in source.edges.values_mut() {
        edge.seam = false;
    }
    let reference = character_topology::ReferenceSurface {
        faces: source.faces.keys().copied().collect(),
        mesh: source.clone(),
        max_distance: 0.1,
    };
    let mut d = Document::new(source.clone()).unwrap();
    let faces = Selection::faces(source.faces.keys().copied());
    let pin = *source.vertices.keys().next().unwrap();
    let op = SelectionOperation::RemeshTriangles {
        pins: Some("pins".into()),
        params: character_remesh::RemeshParams {
            target_length: 0.8,
            iterations: 1,
            max_edits: 1,
            relaxation: 0.,
            quality: None,
        },
        reference: Box::new(reference),
    };
    let commands = vec![
        Command::SetSelection {
            name: "patch".into(),
            selection: faces,
        },
        Command::SetSelection {
            name: "pins".into(),
            selection: Selection {
                entities: vec![EntityRef::Vertex(pin)],
            },
        },
        Command::ApplyToSelection {
            name: "patch".into(),
            operation: op.clone(),
            output_prefix: Some("remesh".into()),
        },
    ];
    d.apply_commands("remesh", commands, &mut Reference)
        .unwrap();
    assert_eq!(d.mesh().vertices[&pin], source.vertices[&pin]);
    assert_eq!(d.mesh().faces.len(), 4);
    assert_eq!(
        d.content().outputs["remesh.vertices.inserted"]
            .entities
            .len(),
        1
    );
    let before = d.content().clone();
    assert!(
        d.apply_commands(
            "wrong",
            vec![Command::ApplyToSelection {
                name: "pins".into(),
                operation: op,
                output_prefix: None
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(
        Document::from_json(&d.to_json().unwrap())
            .unwrap()
            .content(),
        d.content()
    );
}
#[test]
fn organic_operation_catalogue_and_program_targets_are_strict() {
    for name in [
        "retopo_strip",
        "retopo_bridge",
        "retopo_patch",
        "remesh_triangles",
    ] {
        let description = schema::describe_operation(name).unwrap();
        assert_eq!(
            description["schemas"]["selection_operation"]["properties"]["kind"]["const"],
            name
        );
        let _: Operation =
            serde_json::from_value(description["contract"]["example"].clone()).unwrap();
    }
    let mut program = serde_json::to_value(fixture()).unwrap();
    program["steps"][1]["action"]["target"]["entity_kind"] = json!("face");
    let bad: Program = serde_json::from_value(program).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    assert!(
        d.apply_commands(
            "bad-target",
            vec![Command::DefineProgram { program: bad }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.revision(), 0);
}
#[test]
fn remesh_program_resolves_pins_again_after_regeneration() {
    let reference: Value =
        schema::contracts()["retopo_strip"]["example"]["parameters"]["reference"].clone();
    let program:Program=serde_json::from_value(json!({"version":1,"parameters":{"length":{"value":0.8,"min":0.5,"max":1}},"steps":[
        {"name":"grid","action":{"kind":"game_surface","surface":{"kind":"grid","size":[2,2],"divisions":[2,2]},"origin":[0,0,0],"material":0}},
        {"name":"triangles","action":{"kind":"edit","target":{"source":{"kind":"output","step":"grid","role":"faces"},"entity_kind":"face","min_count":4,"max_count":4},"operation":{"kind":"triangulate_faces"}}},
        {"name":"refine","action":{"kind":"edit","target":{"source":{"kind":"output","step":"triangles","role":"faces"},"entity_kind":"face","min_count":8,"max_count":8},"operation":{"kind":"remesh_triangles","reference":reference,"params":{"target_length":{"parameter":"length"},"iterations":1,"max_edits":1,"relaxation":0},"pins":{"source":{"kind":"query","query":{"kind":"vertex_bounds","min":[0,0,0],"max":[0,0,0]}},"entity_kind":"vertex","min_count":1,"max_count":1}}}}
    ]})).unwrap();
    let mut value = serde_json::to_value(program).unwrap();
    value["steps"][2]["action"]["operation"]["params"]["quality"] = json!({"edge_flips": true});
    let program: Program = serde_json::from_value(value).unwrap();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "remesh-program",
        vec![Command::DefineProgram { program }],
        &mut Reference,
    )
    .unwrap();
    let first = d.mesh().vertices.keys().copied().collect::<Vec<_>>();
    assert_eq!(d.mesh().faces.len(), 10);
    d.apply_commands(
        "resize",
        vec![Command::SetParameters {
            values: BTreeMap::from([("length".into(), 0.7)]),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(d.mesh().faces.len(), 10);
    assert!(d.mesh().vertices.keys().all(|v| !first.contains(v)));
    assert!(d.mesh().vertices.values().any(|p| *p == [0.; 3]));
    let reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(reopened.content(), d.content());
}
