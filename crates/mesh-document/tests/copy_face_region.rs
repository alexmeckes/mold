use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "copy-face-region-public-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/copy-face-region/program.json"
    ))
    .unwrap()
}
fn parse(p: Value) -> Program {
    serde_json::from_value(p).unwrap()
}
fn commands(v: Value) -> Vec<Command> {
    serde_json::from_value(v).unwrap()
}
fn source_program() -> Value {
    let mut p = fixture();
    let n = p["steps"].as_array().unwrap().len();
    p["steps"].as_array_mut().unwrap().truncate(n - 2);
    p
}
fn role(c: &Content, name: &str) -> Vec<EntityRef> {
    c.outputs[name].entities.clone()
}
fn face_ids(c: &Content, name: &str) -> Vec<mesh_model::FaceId> {
    role(c, name)
        .into_iter()
        .map(|r| match r {
            EntityRef::Face(f) => f,
            _ => panic!(),
        })
        .collect()
}
fn originals(before: &PolyMesh, after: &PolyMesh) {
    for (id, p) in &before.vertices {
        assert_eq!(p.map(f32::to_bits), after.vertices[id].map(f32::to_bits));
    }
    for (id, f) in &before.faces {
        assert_eq!(
            serde_json::to_vec(f).unwrap(),
            serde_json::to_vec(&after.faces[id]).unwrap()
        );
    }
    for (id, e) in &before.edges {
        assert_eq!(
            serde_json::to_vec(e).unwrap(),
            serde_json::to_vec(&after.edges[id]).unwrap()
        );
    }
    for (id, v) in &before.game_attributes.uv1 {
        assert_eq!(
            serde_json::to_vec(v).unwrap(),
            serde_json::to_vec(&after.game_attributes.uv1[id]).unwrap()
        );
    }
    for (id, v) in &before.game_attributes.colors {
        assert_eq!(
            serde_json::to_vec(v).unwrap(),
            serde_json::to_vec(&after.game_attributes.colors[id]).unwrap()
        );
    }
}
fn copied(
    before: &PolyMesh,
    after: &PolyMesh,
    source: &[mesh_model::FaceId],
    copies: &[mesh_model::FaceId],
    offset: [f32; 3],
) {
    let vertices = source
        .iter()
        .flat_map(|f| before.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let mut expected = BTreeMap::new();
    for v in vertices {
        let p = before.vertices[&v];
        let target = std::array::from_fn::<_, 3, _>(|k| {
            if offset[k] == 0. {
                p[k]
            } else {
                (f64::from(p[k]) + f64::from(offset[k])) as f32
            }
        });
        assert!(expected.insert(target.map(f32::to_bits), v).is_none());
    }
    let mut matched = BTreeSet::new();
    for id in copies {
        let mut f = after.faces[id].clone();
        f.vertices = f
            .vertices
            .iter()
            .map(|v| expected[&after.vertices[v].map(f32::to_bits)])
            .collect();
        let parent = source
            .iter()
            .find(|p| before.faces[*p].vertices == f.vertices)
            .unwrap();
        assert!(matched.insert(*parent));
        assert_eq!(
            serde_json::to_vec(&before.faces[parent]).unwrap(),
            serde_json::to_vec(&f).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&before.game_attributes.uv1[parent]).unwrap(),
            serde_json::to_vec(&after.game_attributes.uv1[id]).unwrap()
        );
        assert_eq!(
            serde_json::to_vec(&before.game_attributes.colors[parent]).unwrap(),
            serde_json::to_vec(&after.game_attributes.colors[id]).unwrap()
        );
    }
    assert_eq!(matched.len(), source.len());
    let copied_vertices = copies
        .iter()
        .flat_map(|f| after.faces[f].vertices.iter().copied())
        .collect::<BTreeSet<_>>();
    let mut edge_count = 0;
    for edge in after
        .edges
        .values()
        .filter(|e| e.vertices.iter().all(|v| copied_vertices.contains(v)))
    {
        let mut rebased = edge.clone();
        rebased.vertices = rebased
            .vertices
            .map(|v| expected[&after.vertices[&v].map(f32::to_bits)]);
        let old = before
            .edges
            .values()
            .find(|e| e.vertices == rebased.vertices)
            .unwrap();
        assert_eq!(
            serde_json::to_vec(old).unwrap(),
            serde_json::to_vec(&rebased).unwrap()
        );
        edge_count += 1;
    }
    assert_eq!(edge_count, 51);
}
fn final_skin(c: &Content) {
    let m = &c.mesh;
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (96, 263, 163)
    );
    assert_eq!(
        mesh_model::triangulate(m).unwrap().mesh.triangles.len(),
        200
    );
    for (role, n) in [
        ("skin.front", 26),
        ("skin.back", 26),
        ("skin.rim", 48),
        ("skin.faces", 100),
        ("armor.faces", 63),
    ] {
        assert_eq!(face_ids(c, role).len(), n, "{role}");
    }
    assert!(
        mesh_model::spatial::check_intersections(m)
            .unwrap()
            .is_empty()
    );
    let index = mesh_model::spatial::SpatialIndex::new(m).unwrap();
    for x in [-1., 1.] {
        assert!(
            index
                .ray_cast([x, 0., 5.], [0., 0., -1.])
                .unwrap()
                .is_none()
        );
    }
}
#[test]
fn copy_face_region_direct_selected_clones_exact_fields_and_protected_ids_then_shells() {
    for direct in [false, true] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "source",
            vec![
                Command::DefineProgram {
                    program: parse(source_program()),
                },
                Command::BakeProgram {},
            ],
            &mut Reference,
        )
        .unwrap();
        let before = d.mesh().clone();
        let selected = face_ids(d.content(), "armor.group_top");
        let names = role(d.content(), "armor.group_top");
        let q = if direct {
            json!({"command":"operation","operation":{"kind":"copy_face_region","parameters":{"faces":selected,"offset":[0,0,0.5]}},"output_prefix":"cover"})
        } else {
            json!({"command":"apply_to_target","target":{"source":{"kind":"output","step":"armor","role":"group_top"},"entity_kind":"face","min_count":26,"max_count":26},"operation":{"kind":"copy_face_region","offset":[0,0,0.5]},"output_prefix":"cover"})
        };
        d.apply_commands("copy", commands(json!([q])), &mut Reference)
            .unwrap();
        originals(&before, d.mesh());
        assert_eq!(role(d.content(), "armor.group_top"), names);
        assert_eq!(face_ids(d.content(), "cover.source"), selected);
        let copies = face_ids(d.content(), "cover.copies");
        copied(&before, d.mesh(), &selected, &copies, [0., 0., 0.5]);
        for (name, n) in [
            ("cover.copies", 26),
            ("cover.faces", 26),
            ("cover.untouched", 37),
            ("cover.edges.copies", 51),
            ("cover.edges.rim", 24),
            ("cover.vertices.copies", 24),
            ("cover.vertices.rim", 24),
        ] {
            assert_eq!(role(d.content(), name).len(), n, "{name}");
        }
        assert_eq!(
            (
                d.mesh().vertices.len(),
                d.mesh().edges.len(),
                d.mesh().faces.len()
            ),
            (72, 164, 89)
        );
        d.apply_commands("shell",commands(json!([{"command":"apply_to_target","target":{"source":{"kind":"output","step":"cover","role":"copies"},"entity_kind":"face","min_count":26,"max_count":26},"operation":{"kind":"variable_shell","thickness":0.125,"placement":"inward","weights":[]},"output_prefix":"skin"}])),&mut Reference).unwrap();
        originals(&before, d.mesh());
        final_skin(d.content());
    }
}
#[test]
fn copy_face_region_scalar_offset_prepare_replay_recovery_and_native() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "skin",
        vec![Command::DefineProgram {
            program: parse(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    final_skin(d.content());
    let before = d.content().clone();
    let edit = vec![Command::SetParameters {
        values: BTreeMap::from([("lift".into(), 0.75)]),
    }];
    let pending = d
        .prepare_commands("lift", edit.clone(), &mut Reference)
        .unwrap();
    final_skin(pending.preview());
    assert_eq!(d.content(), &before);
    d.commit(pending).unwrap();
    assert!(
        d.apply_commands("lift", edit, &mut Reference)
            .unwrap()
            .replayed
    );
    final_skin(d.content());
    let after = d.content().clone();
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    let text = d.to_json().unwrap();
    assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
}
#[test]
fn copy_face_region_target_limits_underflow_contact_and_old_array_refuse_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "skin",
        vec![Command::DefineProgram {
            program: parse(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    for mode in ["kind", "min", "max", "zero", "underflow", "legacy"] {
        let mut p = fixture();
        let n = p["steps"].as_array().unwrap().len();
        let a = &mut p["steps"][n - 2]["action"];
        match mode {
            "kind" => a["target"]["entity_kind"] = json!("edge"),
            "min" => a["target"]["min_count"] = json!(0),
            "max" => a["target"]["max_count"] = json!(1025),
            "zero" => a["operation"]["offset"] = json!([0, 0, 0]),
            "underflow" => a["operation"]["offset"] = json!([0, 0, 1e-50]),
            "legacy" => {
                a["operation"]["kind"] = json!("linear_array");
                a["operation"]["count"] = json!(2);
            }
            _ => unreachable!(),
        }
        assert!(
            d.apply_commands(
                mode,
                vec![Command::ReplaceProgram { program: parse(p) }],
                &mut Reference
            )
            .is_err(),
            "{mode}"
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
}

#[test]
fn copy_face_region_scalar_translation_rejects_a_hidden_binary64_residual() {
    for h in [0., 2f64.powi(-90)] {
        let p = json!({"version":1,"parameters":{},"steps":[
            {"name":"sheet","action":{"kind":"indexed_surface","params":{"positions":[[-1,-1,h],[1,-1,h],[1,1,h],[-1,1,h]],"faces":[[0,1,2,3]],"coordinate_bound":2,"max_rounding_error":0,"material":13}}},
            {"name":"copy","action":{"kind":"edit","target":{"source":{"kind":"output","step":"sheet","role":"faces"},"entity_kind":"face","min_count":1,"max_count":1},"operation":{"kind":"copy_face_region","offset":[0,0,1]}}}
        ]});
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let before = d.content().clone();
        let result = d.apply_commands(
            "copy",
            vec![Command::DefineProgram { program: parse(p) }],
            &mut Reference,
        );
        if h == 0. {
            result.unwrap();
            assert_eq!(face_ids(d.content(), "copy.copies").len(), 1);
        } else {
            assert!(result.is_err());
            assert_eq!(d.content(), &before);
            assert_eq!(d.revision(), 0);
        }
    }
}
