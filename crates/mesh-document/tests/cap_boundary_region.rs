use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "cap-boundary-region-test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/cap-boundary-region/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn check(c: &Content, height: f64, half_width: f64) {
    let m = &c.mesh;
    assert_eq!(
        (m.vertices.len(), m.edges.len(), m.faces.len()),
        (48, 86, 38)
    );
    let mut incidence = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut p = [f.vertices[i], f.vertices[j]];
            p.sort();
            *incidence.entry(p).or_insert(0) += 1;
        }
    }
    assert!(incidence.values().all(|n| *n == 2));
    let EntityRef::Face(cap) = c.outputs["lid.cap"].entities[0] else {
        panic!("cap face")
    };
    let cap = &m.faces[&cap];
    assert_eq!(cap.hole_starts, vec![16, 20]);
    assert_eq!(cap.hole_names, vec!["left_port", "right_port"]);
    assert_eq!(cap.material, 9);
    assert_eq!(cap.shading, mesh_model::FaceShading::Flat);
    assert!(
        cap.vertices
            .iter()
            .all(|v| f64::from(m.vertices[v][2]) == height)
    );
    assert!(
        cap.corner_uvs
            .iter()
            .flatten()
            .all(|v| (0. ..=1.).contains(v))
    );
    for (role, n) in [
        ("outer", 16),
        ("holes.left_port", 4),
        ("holes.right_port", 4),
        ("rims", 24),
    ] {
        for domain in ["edges", "vertices"] {
            assert_eq!(c.outputs[&format!("lid.{domain}.{role}")].entities.len(), n);
        }
    }
    let tri = mesh_model::triangulate(m).unwrap();
    assert_eq!(tri.mesh.triangles.len(), 100);
    let mut volume = 0.;
    for t in &tri.mesh.triangles {
        let [a, b, c] = t.map(|i| tri.mesh.positions[i as usize].map(f64::from));
        volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.;
    }
    assert!(
        (volume - ((4. * half_width - 2.) * height)).abs() < 1e-12,
        "{volume}"
    );
    mesh_model::validate(m).unwrap();
}
#[test]
fn cap_boundary_region_multiport_scalar_edit_preview_replay_and_native() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: program(fixture()),
    };
    d.apply_commands("housing", vec![command.clone()], &mut Reference)
        .unwrap();
    check(d.content(), 1., 2.);
    assert!(
        d.apply_commands("housing", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let before = d.content().clone();
    let updates = vec![Command::SetParameters {
        values: BTreeMap::from([("height".into(), 1.25), ("half_width".into(), 2.25)]),
    }];
    let pending = d
        .prepare_commands("resize", updates.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    check(pending.preview(), 1.25, 2.25);
    d.commit(pending).unwrap();
    check(d.content(), 1.25, 2.25);
    assert!(
        d.apply_commands("resize", updates, &mut Reference)
            .unwrap()
            .replayed
    );
    d.undo().unwrap();
    check(d.content(), 1., 2.);
    d.redo().unwrap();
    check(d.content(), 1.25, 2.25);
    let saved = d.to_json().unwrap();
    let restored = Document::from_json(&saved).unwrap();
    assert_eq!(restored.to_json().unwrap(), saved);
    assert_eq!(restored.content(), d.content());
}
#[test]
fn cap_boundary_region_named_selection_preserves_source_ids_and_every_field() {
    let v = fixture();
    let mut base = v.clone();
    base["steps"].as_array_mut().unwrap().truncate(1);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![
            Command::DefineProgram {
                program: program(base),
            },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let outer: program::Target =
        serde_json::from_value(v["steps"][1]["action"]["target"].clone()).unwrap();
    let outer = targets::resolve(d.content(), &outer).unwrap();
    let mut selected = vec![];
    for h in v["steps"][1]["action"]["operation"]["holes"]
        .as_array()
        .unwrap()
    {
        let t: program::Target = serde_json::from_value(h["target"].clone()).unwrap();
        selected.push((
            h["name"].as_str().unwrap().to_owned(),
            targets::resolve(d.content(), &t).unwrap(),
        ));
    }
    let mut source = d.mesh().clone();
    for (&id, f) in &mut source.faces {
        f.shading = mesh_model::FaceShading::Smooth;
        f.material = 12;
        source.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .enumerate()
                .map(|(i, _)| [i as f32 / 8., 0.375])
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .enumerate()
                .map(|(i, _)| [i as f32 / 8., 0.25, 0.5, 1.])
                .collect(),
        );
    }
    for e in source.edges.values_mut() {
        e.seam = true;
        e.crease = 0.375;
    }
    let original = source.clone();
    let mut d = Document::new(source).unwrap();
    let mut commands = vec![Command::SetSelection {
        name: "outer".into(),
        selection: outer,
    }];
    let mut holes = vec![];
    for (name, selection) in selected {
        commands.push(Command::SetSelection {
            name: name.clone(),
            selection,
        });
        holes.push(program_cap_boundary_region::SelectionHole {
            name: name.clone(),
            selection: name,
        });
    }
    commands.push(Command::ApplyToSelection {
        name: "outer".into(),
        operation: SelectionOperation::CapBoundaryRegion {
            holes,
            params: Box::new(mesh_model::cap_boundary_region::Params { material: 9 }),
        },
        output_prefix: Some("lid".into()),
    });
    d.apply_commands("cap", commands, &mut Reference).unwrap();
    check(d.content(), 1., 2.);
    for (id, p) in &original.vertices {
        assert_eq!(d.mesh().vertices[id].map(f32::to_bits), p.map(f32::to_bits));
    }
    assert_eq!(d.mesh().edges, original.edges);
    for (id, f) in &original.faces {
        assert_eq!(&d.mesh().faces[id], f);
    }
    assert_eq!(d.mesh().game_attributes, original.game_attributes);
}
#[test]
fn cap_boundary_region_exact_coplanarity_named_hole_and_count_rejections_are_atomic() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "housing",
        vec![Command::DefineProgram {
            program: program(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let rev = d.revision();
    for n in 0..5 {
        let mut bad = fixture();
        match n {
            0 => bad["steps"][1]["action"]["operation"]["holes"][1]["name"] = json!("left_port"),
            1 => {
                bad["steps"][1]["action"]["operation"]["holes"][0]["target"]["entity_kind"] =
                    json!("face")
            }
            2 => bad["steps"][1]["action"]["target"]["max_count"] = json!(65),
            3 => {
                let t = bad["steps"][1]["action"]["target"].clone();
                bad["steps"][1]["action"]["operation"]["holes"][0]["target"] = t;
            }
            _ => {
                bad["steps"][0]["action"]["params"]["positions"][24][2] =
                    json!(f64::from(f32::from_bits(1_f32.to_bits() + 1)))
            }
        }
        assert!(
            d.apply_commands(
                format!("bad{n}"),
                vec![Command::ReplaceProgram {
                    program: program(bad)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), rev);
    }
}
