//! Explicit reference public-program, selection ancestry and native regressions.
use mesh_document::{program::Program, *};
use mesh_model::{
    FaceId, OperationPlan, PolyMesh,
    plane_trim::{KeepSide, Params, Plane},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "mixed-plane-public-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/plane-trim-mixed/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn gland(c: &Content) -> Vec<FaceId> {
    ["top", "bottom", "outer_walls", "hole_walls"]
        .into_iter()
        .flat_map(|role| &c.outputs[&format!("grommet_body.{role}")].entities)
        .map(|e| match e {
            EntityRef::Face(id) => *id,
            _ => panic!("faces"),
        })
        .collect()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = mesh_model::triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|q| {
            let [a, b, c] = q.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
// Bijection by unique fixture coordinates allows full program ID regeneration.
// Stored winding/cyclic starts, corner channels and edge endpoint ORDER remain checked.
fn signature(m: &PolyMesh, faces: &[FaceId]) -> Vec<u8> {
    assert_eq!(faces.len(), 10);
    let ids = faces
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), 16);
    let mut points = ids
        .iter()
        .map(|id| m.vertices[id].map(f32::to_bits))
        .collect::<Vec<_>>();
    points.sort();
    assert_eq!(points.iter().collect::<BTreeSet<_>>().len(), 16);
    let mut records=faces.iter().map(|id|{let f=&m.faces[id];json!({"vertices":f.vertices.iter().map(|v|m.vertices[v].map(f32::to_bits)).collect::<Vec<_>>(),"uv0":f.corner_uvs.iter().map(|p|p.map(f32::to_bits)).collect::<Vec<_>>(),"uv1":m.game_attributes.uv1.get(id).map(|p|p.iter().map(|p|p.map(f32::to_bits)).collect::<Vec<_>>()),"rgba":m.game_attributes.colors.get(id).map(|p|p.iter().map(|p|p.map(f32::to_bits)).collect::<Vec<_>>()),"holes":f.hole_starts,"hole_names":f.hole_names,"material":f.material,"shading":f.shading,"diagonal":f.quad_diagonal})}).collect::<Vec<_>>();
    records.sort_by_cached_key(|x| serde_json::to_string(x).unwrap());
    let mut edges=m.edges.values().filter(|e|e.vertices.iter().all(|v|ids.contains(v))).map(|e|json!({"vertices":e.vertices.map(|v|m.vertices[&v].map(f32::to_bits)),"seam":e.seam,"crease":e.crease.to_bits()})).collect::<Vec<_>>();
    assert_eq!(edges.len(), 24);
    edges.sort_by_cached_key(|x| serde_json::to_string(x).unwrap());
    serde_json::to_vec(&json!({"vertices":points,"faces":records,"edges":edges})).unwrap()
}
#[test]
fn plane_trim_mixed_program_controls_replay_and_both_native_domains() {
    let mut source = fixture();
    source["steps"].as_array_mut().unwrap().pop();
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![Command::DefineProgram {
            program: program(source),
        }],
        &mut Reference,
    )
    .unwrap();
    let frozen: PolyMesh = serde_json::from_str(include_str!(
        "../../mesh-model/tests/fixtures/plane-trim-mixed-components.mesh.json"
    ))
    .unwrap();
    assert_eq!(
        serde_json::to_vec(d.mesh()).unwrap(),
        serde_json::to_vec(&frozen).unwrap()
    );
    let protected = signature(d.mesh(), &gland(d.content()));
    d.apply_commands(
        "trim",
        vec![Command::ReplaceProgram {
            program: program(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    assert_eq!(signature(d.mesh(), &gland(d.content())), protected);
    assert!((volume(d.mesh()) - 229163. / 16384.).abs() < 2e-6);
    let edit = vec![Command::SetParameters {
        values: BTreeMap::from([("height".into(), 3.), ("plane_height".into(), 1.5)]),
    }];
    let pending = d
        .prepare_commands("edit", edit.clone(), &mut Reference)
        .unwrap();
    assert_eq!(
        signature(&pending.preview().mesh, &gland(pending.preview())),
        protected
    );
    assert!((volume(&pending.preview().mesh) - 279059. / 16384.).abs() < 2e-6);
    assert!((volume(d.mesh()) - 229163. / 16384.).abs() < 2e-6);
    d.commit(pending).unwrap();
    assert!(
        d.apply_commands("edit", edit, &mut Reference)
            .unwrap()
            .replayed
    );
    let saved = d.to_json().unwrap();
    let restored = Document::from_json(&saved).unwrap();
    assert_eq!(restored.to_json().unwrap(), saved);
    assert_eq!(restored.content(), d.content());
    assert_eq!(
        signature(restored.mesh(), &gland(restored.content())),
        protected
    );
    let before = d.content().clone();
    assert!(
        d.apply_commands(
            "zero",
            vec![Command::SetParameters {
                values: BTreeMap::from([("rounding_error".into(), 0.)])
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    use mesh_document::local_parts::{AssetDocument, Command as AssetCommand};
    let mut asset = AssetDocument::new().unwrap();
    asset
        .apply(
            0,
            "define",
            vec![AssetCommand::DefinePart {
                name: "assembly".into(),
                program: program(fixture()),
                sockets: BTreeMap::new(),
            }],
            &mut Reference,
        )
        .unwrap();
    let a = asset.part("assembly").unwrap();
    assert_eq!(signature(a.mesh(), &gland(a.content())), protected);
    let encoded = asset.to_json().unwrap();
    let reopened = AssetDocument::from_json(&encoded).unwrap();
    assert_eq!(reopened.to_json().unwrap(), encoded);
    assert_eq!(reopened.part("assembly").unwrap().content(), a.content());
}
#[test]
fn plane_trim_mixed_selection_names_keep_protected_ids_fields_and_endpoint_order() {
    let mut m: PolyMesh = serde_json::from_str(include_str!(
        "../../mesh-model/tests/fixtures/plane-trim-mixed-components.mesh.json"
    ))
    .unwrap();
    let main = m
        .faces
        .iter()
        .filter_map(|(&id, f)| (f.material == 5).then_some(id))
        .collect::<Vec<_>>();
    let protected = m
        .faces
        .keys()
        .filter(|id| !main.contains(id))
        .copied()
        .collect::<Vec<_>>();
    let vertices = protected
        .iter()
        .flat_map(|id| m.faces[id].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let edges = m
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| vertices.contains(v))
                .then_some(id)
        })
        .collect::<Vec<_>>();
    for id in &protected {
        let f = m.faces.get_mut(id).unwrap();
        f.corner_uvs[0][0] = -0.;
        m.game_attributes.uv1.insert(
            *id,
            f.vertices
                .iter()
                .map(|v| [m.vertices[v][0], m.vertices[v][1]])
                .collect(),
        );
        m.game_attributes.colors.insert(
            *id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / f.vertices.len() as f32, 0.25, 0.75, 1.])
                .collect(),
        );
    }
    for id in &edges {
        let e = m.edges.get_mut(id).unwrap();
        e.vertices.reverse();
        e.seam = true;
        e.crease = -0.;
    }
    let original = m.clone();
    let mut d = Document::new(m).unwrap();
    let names = [
        ("protected_faces", Selection::faces(protected.clone())),
        (
            "protected_vertices",
            Selection {
                entities: vertices.iter().copied().map(EntityRef::Vertex).collect(),
            },
        ),
        (
            "protected_edges",
            Selection {
                entities: edges.iter().copied().map(EntityRef::Edge).collect(),
            },
        ),
    ];
    let mut commands = names
        .iter()
        .map(|(name, s)| Command::SetSelection {
            name: (*name).into(),
            selection: s.clone(),
        })
        .collect::<Vec<_>>();
    commands.push(Command::SetSelection {
        name: "main".into(),
        selection: Selection::faces(main),
    });
    commands.push(Command::ApplyToSelection {
        name: "main".into(),
        operation: SelectionOperation::PlaneTrim {
            params: Box::new(Params {
                plane: Plane {
                    origin: [0., 0., 1.125],
                    normal: [-0.25, 0.125, 1.],
                },
                keep: KeepSide::Negative,
                cap: true,
                material: 79,
                max_rounding_error: 1e-6,
            }),
        },
        output_prefix: Some("cut".into()),
    });
    d.apply_commands("trim", commands, &mut Reference).unwrap();
    for (name, s) in names {
        assert_eq!(d.content().selections[name], s);
    }
    for id in &protected {
        assert_eq!(
            serde_json::to_vec(&original.faces[id]).unwrap(),
            serde_json::to_vec(&d.mesh().faces[id]).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&original.game_attributes.uv1[id]).unwrap(),
            serde_json::to_vec(&d.mesh().game_attributes.uv1[id]).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&original.game_attributes.colors[id]).unwrap(),
            serde_json::to_vec(&d.mesh().game_attributes.colors[id]).unwrap()
        );
    }
    for id in vertices {
        assert_eq!(
            original.vertices[&id].map(f32::to_bits),
            d.mesh().vertices[&id].map(f32::to_bits)
        );
    }
    for id in edges {
        assert_eq!(
            serde_json::to_vec(&original.edges[&id]).unwrap(),
            serde_json::to_vec(&d.mesh().edges[&id]).unwrap()
        );
    }
    assert_eq!(
        d.content().outputs["cut.untouched"].entities,
        Selection::faces(protected).entities
    );
}
