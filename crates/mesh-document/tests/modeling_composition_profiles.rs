use mesh_model::{
    quad_profile_network::{Cap, CurvedParams, EndBlend, Params, RefinedParams, WallKnot},
    *,
};

fn fixture(graph: &[[[f32; 2]; 2]], oriented: bool) -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
    let mut text = String::new();
    for y in -6..=6 {
        for x in -6..=6 {
            if oriented {
                text.push_str(&format!("v 0 {x} {y}\n"));
            } else {
                text.push_str(&format!("v {x} {y} 0\n"));
            }
        }
    }
    for y in 0..12 {
        for x in 0..12 {
            let a = y * 13 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 14, a + 13));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                if oriented {
                    [p[1] / 16. + 0.5, p[2] / 16. + 0.5]
                } else {
                    [p[0] / 16. + 0.5, p[1] / 16. + 0.5]
                }
            })
            .collect();
        mesh.game_attributes
            .uv1
            .insert(*id, face.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            *id,
            face.corner_uvs
                .iter()
                .map(|uv| [uv[0], uv[1], 0.25, 1.])
                .collect(),
        );
    }
    let vertex = |q: [f32; 2]| {
        *mesh
            .vertices
            .iter()
            .find(|(_, p)| {
                **p == if oriented {
                    [0., q[0], q[1]]
                } else {
                    [q[0], q[1], 0.]
                }
            })
            .unwrap()
            .0
    };
    let edges = graph
        .iter()
        .map(|e| {
            let vs = e.map(vertex);
            *mesh
                .edges
                .iter()
                .find(|(_, e)| vs.iter().all(|v| e.vertices.contains(v)))
                .unwrap()
                .0
        })
        .collect();
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                if oriented {
                    p[1].abs() <= 5. && p[2].abs() <= 5.
                } else {
                    p[0].abs() <= 5. && p[1].abs() <= 5.
                }
            })
        })
        .map(|(id, _)| *id)
        .collect();
    (mesh, faces, edges)
}
fn params(sign: f64) -> CurvedParams {
    CurvedParams {
        refined: RefinedParams {
            profile: Params {
                width: 0.3125,
                floor_width: 0.25,
                depth: sign * 0.25,
                support: vec![],
                max_displacement: 0.25,
                stations: vec![],
                cap: Cap::Taper { length: 0.25 },
            },
            floor_collar: 0.09375,
            shoulder_collar: 0.0625,
            cap_pole: None,
        },
        wall_profile: vec![WallKnot {
            offset: 0.03125,
            depth: sign * 0.1875,
        }],
        end_blend: EndBlend {
            row_spacing: vec![],
            body_slope: 0.,
            tip_slope: 0.,
            pole: 0.375,
        },
    }
}

use mesh_document::{program::Program, *};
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
fn document() -> Document {
    let (source, faces, edges) = fixture(
        &[
            [[0., 0.], [1., 0.]],
            [[0., 0.], [-1., 0.]],
            [[0., 0.], [0., 1.]],
        ],
        false,
    );
    let mut d = Document::new(source).unwrap();
    d.apply_commands(
        "names",
        vec![
            Command::SetSelection {
                name: "patch".into(),
                selection: Selection::faces(faces),
            },
            Command::SetSelection {
                name: "graph".into(),
                selection: Selection {
                    entities: edges.into_iter().map(EntityRef::Edge).collect(),
                },
            },
        ],
        &mut Reference,
    )
    .unwrap();
    d
}
fn program() -> Program {
    let mut controls = serde_json::to_value(params(1.)).unwrap();
    controls["end_blend"]["pole"] = json!({"parameter":"pole"});
    serde_json::from_value(json!({"version":1,"parameters":{"pole":{"value":0.375000000000123,"min":0.25,"max":0.75}},"steps":[{"name":"detail","action":{"kind":"edit","target":{"source":{"kind":"query","query":{"kind":"face_bounds","min":[-5,-5,0],"max":[5,5,0],"mode":"contained"}},"entity_kind":"face","min_count":100,"max_count":100},"operation":{"kind":"quad_profile_network_blended","graph":{"source":{"kind":"union","targets":[{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[-1,0,0],"max":[1,0,0],"mode":"contained"}},"entity_kind":"edge","min_count":2,"max_count":2},{"source":{"kind":"query","query":{"kind":"edge_bounds","min":[0,0,0],"max":[0,1,0],"mode":"contained"}},"entity_kind":"edge","min_count":1,"max_count":1}]},"entity_kind":"edge","min_count":3,"max_count":3},"params":controls}}}]})).unwrap()
}
#[test]
fn semantic_tree_preview_replay_native_f64_regeneration_and_atomic_rejection() {
    let mut d = document();
    let before = d.content().clone();
    let command = Command::DefineProgram { program: program() };
    let prepared = d
        .prepare_commands("detail", vec![command.clone()], &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    d.commit(prepared).unwrap();
    assert!(
        d.apply_commands("detail", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    for role in [
        "faces",
        "walls",
        "junctions",
        "floor_collar",
        "vertices.end_grid_controls",
    ] {
        assert!(
            !d.resolve_selection(&format!("$detail.{role}"))
                .unwrap()
                .is_empty(),
            "{role}"
        );
    }
    let saved = d.to_json().unwrap();
    assert!(saved.contains("modeling_composition_v1"));
    let mut reopened = Document::from_json(&saved).unwrap();
    assert_eq!(reopened.content(), d.content());
    assert_eq!(
        reopened
            .content()
            .program
            .as_ref()
            .unwrap()
            .definition
            .parameters["pole"]
            .value
            .to_bits(),
        0.375000000000123_f64.to_bits(),
    );
    let old = d.mesh().clone();
    for doc in [&mut d, &mut reopened] {
        doc.apply_commands(
            "move-pole",
            vec![Command::SetParameters {
                values: [("pole".into(), 0.5)].into(),
            }],
            &mut Reference,
        )
        .unwrap();
    }
    assert_eq!(d.content(), reopened.content());
    assert_ne!(d.mesh(), &old);
    let good = d.content().clone();
    let revision = d.revision();
    assert!(
        d.apply_commands(
            "bad",
            vec![Command::SetParameters {
                values: [("pole".into(), 0.9)].into()
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &good);
    assert_eq!(d.revision(), revision);
    d.undo().unwrap();
    d.redo().unwrap();
    assert_eq!(d.content(), &good);
}
#[test]
fn named_tree_selection_and_typed_discovery_reject_bad_graph_kind_atomically() {
    let descriptor = schema::describe_operation("quad_profile_network_blended").unwrap();
    assert_eq!(
        descriptor["contract"]["native_capability"],
        "modeling_composition_v1"
    );
    assert!(descriptor["schemas"]["selection_operation"].is_object());
    let mut d = document();
    let controls = serde_json::from_value(serde_json::to_value(params(-1.)).unwrap()).unwrap();
    let before = d.content().clone();
    let bad = Command::ApplyToSelection {
        name: "patch".into(),
        operation: SelectionOperation::QuadProfileNetworkBlended {
            graph: "patch".into(),
            params: controls,
        },
        output_prefix: Some("bad".into()),
    };
    assert!(
        d.apply_commands("bad-kind", vec![bad], &mut Reference)
            .is_err()
    );
    assert_eq!(d.content(), &before);
    let controls = serde_json::from_value(serde_json::to_value(params(-1.)).unwrap()).unwrap();
    d.apply_commands(
        "named",
        vec![Command::ApplyToSelection {
            name: "patch".into(),
            operation: SelectionOperation::QuadProfileNetworkBlended {
                graph: "graph".into(),
                params: controls,
            },
            output_prefix: Some("tree".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.resolve_selection("$tree.junctions").unwrap().is_empty());
    let mut value = serde_json::to_value(program()).unwrap();
    value["steps"][0]["action"]["operation"]["graph"]["max_count"] = json!(33);
    assert!(
        serde_json::from_value::<Program>(value)
            .unwrap()
            .validate()
            .is_err()
    );
}
