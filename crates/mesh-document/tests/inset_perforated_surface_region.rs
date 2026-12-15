use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "perforated-inset-public-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/inset-perforated-surface-region/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn commands(v: Value) -> Vec<Command> {
    serde_json::from_value(v).unwrap()
}
fn role(c: &Content, name: &str) -> BTreeSet<mesh_model::FaceId> {
    c.outputs[&format!("rim.{name}")]
        .entities
        .iter()
        .map(|e| match e {
            EntityRef::Face(id) => *id,
            _ => panic!("face role"),
        })
        .collect()
}
fn check(c: &Content) {
    let m = &c.mesh;
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (72, 161, 87)
    );
    assert_eq!(
        mesh_model::triangulate(m).unwrap().mesh.triangles.len(),
        148
    );
    for (name, n) in [
        ("faces", 50),
        ("cap", 26),
        ("band", 24),
        ("band_1", 24),
        ("outer_bands", 16),
        ("hole_bands.sensor", 4),
        ("hole_bands.coolant", 4),
        ("untouched", 37),
    ] {
        assert_eq!(role(c, name).len(), n, "{name}");
    }
    let outer = role(c, "outer_bands");
    let sensor = role(c, "hole_bands.sensor");
    let coolant = role(c, "hole_bands.coolant");
    assert!(
        outer.is_disjoint(&sensor) && outer.is_disjoint(&coolant) && sensor.is_disjoint(&coolant)
    );
    assert_eq!(
        role(c, "band"),
        outer.union(&sensor).copied().chain(coolant).collect()
    );
    for i in 0..=1 {
        for (suffix, n) in [
            ("", 24),
            (".outer", 16),
            (".holes.sensor", 4),
            (".holes.coolant", 4),
        ] {
            for kind in ["edges", "vertices"] {
                assert_eq!(
                    c.outputs[&format!("rim.{kind}.loop_{i}{suffix}")]
                        .entities
                        .len(),
                    n
                );
            }
        }
    }
    let index = mesh_model::spatial::SpatialIndex::new(m).unwrap();
    for x in [-1., 1.] {
        assert!(
            index
                .ray_cast([x, 0., 4.], [0., 0., -1.])
                .unwrap()
                .is_none()
        );
    }
    for id in role(c, "faces") {
        let f = &m.faces[&id];
        assert_eq!(f.material, 13);
        assert_eq!(f.shading, mesh_model::FaceShading::Flat);
        assert_eq!(
            m.game_attributes.colors[&id],
            vec![[0.25, 0.5, 0.75, 1.]; f.vertices.len()]
        );
        assert_eq!(f.corner_uvs, m.game_attributes.uv1[&id]);
    }
}
#[test]
fn inset_perforated_surface_region_scalar_width_source_recovery_and_both_native_domains() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let definition = program(fixture());
    let command = Command::DefineProgram {
        program: definition.clone(),
    };
    d.apply_commands("rim", vec![command.clone()], &mut Reference)
        .unwrap();
    check(d.content());
    let before = d.content().clone();
    let edit = vec![Command::SetParameters {
        values: BTreeMap::from([("width".into(), 0.125), ("warp".into(), 0.5)]),
    }];
    let pending = d
        .prepare_commands("wider", edit.clone(), &mut Reference)
        .unwrap();
    check(pending.preview());
    assert_eq!(d.content(), &before);
    d.commit(pending).unwrap();
    assert!(
        d.apply_commands("wider", edit, &mut Reference)
            .unwrap()
            .replayed
    );
    check(d.content());
    let text = d.to_json().unwrap();
    assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
    d.undo().unwrap();
    check(d.content());
    d.redo().unwrap();
    check(d.content());
    use mesh_document::local_parts::{AssetDocument, Command as A};
    let mut asset = AssetDocument::new().unwrap();
    asset
        .apply(
            0,
            "part",
            vec![A::DefinePart {
                name: "armor".into(),
                program: definition,
                sockets: BTreeMap::new(),
            }],
            &mut Reference,
        )
        .unwrap();
    asset
        .apply(
            1,
            "wider",
            vec![A::EditPart {
                part: "armor".into(),
                commands: vec![Command::SetParameters {
                    values: BTreeMap::from([("width".into(), 0.125)]),
                }],
            }],
            &mut Reference,
        )
        .unwrap();
    let text = asset.to_json().unwrap();
    assert_eq!(
        AssetDocument::from_json(&text).unwrap().to_json().unwrap(),
        text
    );
}
#[test]
fn inset_perforated_surface_region_direct_selected_exact_counts_and_protected_records() {
    for direct in [false, true] {
        let mut p = fixture();
        let action = p["steps"].as_array_mut().unwrap().pop().unwrap()["action"].clone();
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "source",
            vec![
                Command::DefineProgram {
                    program: program(p),
                },
                Command::BakeProgram {},
            ],
            &mut Reference,
        )
        .unwrap();
        let target = action["target"].clone();
        let t: mesh_document::program::Target = serde_json::from_value(target.clone()).unwrap();
        let faces = mesh_document::targets::resolve(d.content(), &t)
            .unwrap()
            .entities
            .iter()
            .map(|e| match e {
                EntityRef::Face(id) => *id,
                _ => panic!(),
            })
            .collect::<BTreeSet<_>>();
        let before = d.content().clone();
        for hole in action["operation"]["holes"].as_array().unwrap() {
            let name = hole["name"].as_str().unwrap();
            d.apply_commands(
                &format!("name-{name}"),
                commands(json!([{"command":"select_target","name":name,"target":hole["target"]}])),
                &mut Reference,
            )
            .unwrap();
        }
        let params = json!({"direction":[0,0,1],"rings":[{"width":0.0625,"depth":0}]});
        let holes = ["sensor", "coolant"].map(|name| {
            if direct {
                let edges = d.content().selections[name]
                    .entities
                    .iter()
                    .map(|e| match e {
                        EntityRef::Edge(id) => *id,
                        _ => panic!(),
                    })
                    .collect::<Vec<_>>();
                json!({"name":name,"edges":edges})
            } else {
                json!({"name":name,"selection":name,"expected_count":4})
            }
        });
        let mut bad = json!({"command":"apply_to_target","target":target,"operation":{"kind":"inset_perforated_surface_region","holes":[{"name":"sensor","selection":"sensor","expected_count":3},{"name":"coolant","selection":"coolant","expected_count":4}],"params":params}});
        let saved = d.content().clone();
        assert!(
            d.apply_commands("bad-count", commands(json!([bad.clone()])), &mut Reference)
                .is_err()
        );
        assert_eq!(d.content(), &saved);
        let command = if direct {
            json!({"command":"operation","operation":{"kind":"inset_perforated_surface_region","parameters":{"faces":faces,"holes":holes,"params":params}},"output_prefix":"rim"})
        } else {
            bad["operation"]["holes"] = json!(holes);
            bad["output_prefix"] = json!("rim");
            bad
        };
        d.apply_commands("inset", commands(json!([command])), &mut Reference)
            .unwrap();
        check(d.content());
        for (id, p) in &before.mesh.vertices {
            assert_eq!(p.map(f32::to_bits), d.mesh().vertices[id].map(f32::to_bits));
        }
        for (id, f) in &before.mesh.faces {
            if !faces.contains(id) {
                assert_eq!(
                    serde_json::to_vec(f).unwrap(),
                    serde_json::to_vec(&d.mesh().faces[id]).unwrap()
                );
                assert_eq!(
                    before.mesh.game_attributes.uv1[id],
                    d.mesh().game_attributes.uv1[id]
                );
                assert_eq!(
                    before.mesh.game_attributes.colors[id],
                    d.mesh().game_attributes.colors[id]
                );
            }
        }
        for (id, e) in &before.mesh.edges {
            if let Some(after) = d.mesh().edges.get(id) {
                assert_eq!(
                    serde_json::to_vec(e).unwrap(),
                    serde_json::to_vec(after).unwrap()
                );
            }
        }
    }
}
#[test]
fn inset_perforated_surface_region_bad_dependencies_budget_and_legacy_disk_reject_atomically() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "rim",
        vec![Command::DefineProgram {
            program: program(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let rev = d.revision();
    for (i, kind) in [
        "missing",
        "duplicate",
        "range",
        "wrong-kind",
        "outer",
        "forward",
        "bad-width",
        "unresolved-depth",
        "ring-budget",
        "legacy-disk",
    ]
    .iter()
    .enumerate()
    {
        let mut p = fixture();
        let op = &mut p["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]["operation"];
        match *kind {
            "missing" => op["holes"] = json!([]),
            "duplicate" => op["holes"][1]["target"] = op["holes"][0]["target"].clone(),
            "range" => op["holes"][0]["target"]["min_count"] = json!(3),
            "wrong-kind" => op["holes"][0]["target"]["entity_kind"] = json!("face"),
            "outer" => {
                op["holes"][0]["target"] = json!({"source":{"kind":"boundary_edges","target":{"source":{"kind":"output","step":"armor","role":"group_top"},"entity_kind":"face","min_count":26,"max_count":26}},"entity_kind":"edge","min_count":24,"max_count":24})
            }
            "forward" => {
                op["holes"][0]["target"]["source"] =
                    json!({"kind":"output","step":"rim","role":"edges.loop_0.holes.sensor"})
            }
            "bad-width" => op["params"]["rings"][0]["width"] = json!(0.5),
            "unresolved-depth" => op["params"]["rings"][0]["depth"] = json!(-0.03125),
            "ring-budget" => {
                op["params"]["rings"] =
                    json!([{"width":0.03125,"depth":0},{"width":0.0625,"depth":0}])
            }
            "legacy-disk" => {
                op["kind"] = json!("inset_surface_region");
                op.as_object_mut().unwrap().remove("holes");
                op["params"].as_object_mut().unwrap().remove("direction");
            }
            _ => unreachable!(),
        };
        assert!(
            d.apply_commands(
                &format!("bad-{i}"),
                vec![Command::ReplaceProgram {
                    program: program(p)
                }],
                &mut Reference
            )
            .is_err(),
            "{kind}"
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), rev);
    }
}
