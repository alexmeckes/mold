use mesh_document::{program::Program, *};
use mesh_model::{FaceId, OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "shell-holed-public-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/shell-holed-sheet/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn role(c: &Content, name: &str) -> Vec<FaceId> {
    c.outputs[name]
        .entities
        .iter()
        .map(|e| match e {
            EntityRef::Face(id) => *id,
            _ => panic!("face"),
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
fn area(s: f64) -> f64 {
    37. - 36. * s - 4. * s * s
}
fn expected(t: f64, rim: &str) -> f64 {
    if rim == "straight" {
        return 37. * t;
    }
    let w = 0.0625;
    let n = if rim == "round" { 3 } else { 1 };
    let mut a = vec![(0., w)];
    for i in 1..=n {
        let theta = std::f64::consts::FRAC_PI_2 * i as f64 / n as f64;
        let q = if rim == "round" {
            (w * (1. - theta.cos()), w * (1. - theta.sin()))
        } else {
            (w, 0.)
        };
        a.push(q);
    }
    let b = a.clone();
    a.extend(b.into_iter().rev().map(|(z, s)| (t - z, s)));
    a.windows(2)
        .map(|p| {
            let [(za, a), (zb, b)] = [p[0], p[1]];
            (zb - za) * (area(a) + 4. * area((a + b) / 2.) + area(b)) / 6.
        })
        .sum()
}
fn check(c: &Content, t: f64, rim: &str) {
    let strips = match rim {
        "straight" => 1,
        "chamfer" => 3,
        _ => 7,
    };
    let m = &c.mesh;
    let front = role(c, "case.front");
    let back = role(c, "case.back");
    assert_eq!((front.len(), back.len()), (1, 1));
    let f = &m.faces[&front[0]];
    let b = &m.faces[&back[0]];
    assert_eq!(f.hole_names, vec!["switch", "lead"]);
    assert_eq!(f.hole_starts, vec![4, 8]);
    assert_eq!(f.hole_names, b.hole_names);
    assert_eq!(f.hole_starts, b.hole_starts);
    assert_eq!(role(c, "case.faces").len(), 2 + 12 * strips);
    assert_eq!(role(c, "case.rim").len(), 12 * strips);
    assert_eq!(role(c, "case.hole_rims").len(), 8 * strips);
    assert_eq!(role(c, "case.other_rims").len(), 4 * strips);
    for name in ["lead", "switch"] {
        assert_eq!(role(c, &format!("case.hole_rims.{name}")).len(), 4 * strips);
    }
    let named = role(c, "case.hole_rims")
        .into_iter()
        .collect::<BTreeSet<_>>();
    let other = role(c, "case.other_rims")
        .into_iter()
        .collect::<BTreeSet<_>>();
    assert!(named.is_disjoint(&other));
    assert_eq!(
        named.union(&other).copied().collect::<BTreeSet<_>>(),
        role(c, "case.rim").into_iter().collect::<BTreeSet<_>>()
    );
    assert_eq!(
        m.faces
            .values()
            .filter(|f| !f.hole_starts.is_empty())
            .count(),
        2
    );
    assert_eq!(
        mesh_model::triangulate(m).unwrap().mesh.triangles.len(),
        28 + 24 * strips
    );
    assert!((volume(m) - expected(t, rim)).abs() < 2e-6);
}
#[test]
fn shell_holed_sheet_program_rims_thickness_replay_and_both_native_domains() {
    for rim in ["straight", "chamfer", "round"] {
        let mut p = fixture();
        p["steps"][1]["action"]["operation"]["params"]["rim"] = if rim == "straight" {
            json!({"kind":"straight"})
        } else if rim == "chamfer" {
            json!({"kind":"chamfer","width":{"parameter":"rim_width"}})
        } else {
            json!({"kind":"round","width":{"parameter":"rim_width"},"segments":3})
        };
        let definition = program(p);
        let mut d = Document::new(PolyMesh::default()).unwrap();
        let command = Command::DefineProgram {
            program: definition.clone(),
        };
        d.apply_commands("case", vec![command.clone()], &mut Reference)
            .unwrap();
        check(d.content(), 0.25, rim);
        let before = d.content().clone();
        let edit = vec![Command::SetParameters {
            values: BTreeMap::from([("thickness".into(), 0.375)]),
        }];
        let preview = d
            .prepare_commands("thicker", edit.clone(), &mut Reference)
            .unwrap();
        check(preview.preview(), 0.375, rim);
        assert_eq!(d.content(), &before);
        d.commit(preview).unwrap();
        assert!(
            d.apply_commands("thicker", edit, &mut Reference)
                .unwrap()
                .replayed
        );
        check(d.content(), 0.375, rim);
        let saved = d.to_json().unwrap();
        let restored = Document::from_json(&saved).unwrap();
        assert_eq!(restored.to_json().unwrap(), saved);
        assert_eq!(restored.content(), d.content());
        use mesh_document::local_parts::{AssetDocument, Command as A};
        let mut asset = AssetDocument::new().unwrap();
        asset
            .apply(
                0,
                "part",
                vec![A::DefinePart {
                    name: "plate".into(),
                    program: definition,
                    sockets: BTreeMap::new(),
                }],
                &mut Reference,
            )
            .unwrap();
        let saved = asset.to_json().unwrap();
        assert_eq!(
            AssetDocument::from_json(&saved).unwrap().to_json().unwrap(),
            saved
        );
    }
}
#[test]
fn shell_holed_sheet_selected_front_and_per_ring_back_channels_stay_exact() {
    let mut p = fixture();
    p["steps"].as_array_mut().unwrap().pop();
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
    let mut m = d.mesh().clone();
    let id = *m.faces.keys().next().unwrap();
    let f = m.faces.get_mut(&id).unwrap();
    f.material = 11;
    f.shading = mesh_model::FaceShading::Smooth;
    f.corner_uvs = (0..12).map(|i| [i as f32 / 16., i as f32 / 32.]).collect();
    f.corner_uvs[0][0] = -0.;
    m.game_attributes.uv1.insert(
        id,
        (0..12).map(|i| [i as f32 / 8., i as f32 / 4.]).collect(),
    );
    m.game_attributes.colors.insert(
        id,
        (0..12).map(|i| [i as f32 / 16., 0.25, 0.75, 1.]).collect(),
    );
    let original = m.clone();
    let mut d = Document::new(m).unwrap();
    let params = serde_json::from_value(
        json!({"thickness":0.25,"material":7,"rim":{"kind":"round","width":0.0625,"segments":3}}),
    )
    .unwrap();
    d.apply_commands(
        "shell",
        vec![
            Command::SetSelection {
                name: "panel".into(),
                selection: Selection::faces([id]),
            },
            Command::ApplyToSelection {
                name: "panel".into(),
                operation: SelectionOperation::ShellHoledSheet { params },
                output_prefix: Some("case".into()),
            },
        ],
        &mut Reference,
    )
    .unwrap();
    check(d.content(), 0.25, "round");
    let front = &d.mesh().faces[&id];
    let back_id = role(d.content(), "case.back")[0];
    let back = &d.mesh().faces[&back_id];
    assert_eq!(d.content().selections["panel"], Selection::faces([id]));
    assert_eq!(front.vertices, original.faces[&id].vertices);
    assert_eq!(
        serde_json::to_vec(&front.corner_uvs).unwrap(),
        serde_json::to_vec(&original.faces[&id].corner_uvs).unwrap()
    );
    assert_eq!(front.material, 11);
    assert_eq!(back.material, 11);
    assert_eq!(front.shading, back.shading);
    let order = original.faces[&id]
        .ring_ranges()
        .unwrap()
        .into_iter()
        .flat_map(|r| r.rev())
        .collect::<Vec<_>>();
    assert_eq!(
        serde_json::to_vec(&back.corner_uvs).unwrap(),
        serde_json::to_vec(
            &order
                .iter()
                .map(|&i| original.faces[&id].corner_uvs[i])
                .collect::<Vec<_>>()
        )
        .unwrap()
    );
    assert_eq!(
        serde_json::to_vec(&d.mesh().game_attributes.uv1[&back_id]).unwrap(),
        serde_json::to_vec(
            &order
                .iter()
                .map(|&i| original.game_attributes.uv1[&id][i])
                .collect::<Vec<_>>()
        )
        .unwrap()
    );
    assert_eq!(
        serde_json::to_vec(&d.mesh().game_attributes.colors[&back_id]).unwrap(),
        serde_json::to_vec(
            &order
                .iter()
                .map(|&i| original.game_attributes.colors[&id][i])
                .collect::<Vec<_>>()
        )
        .unwrap()
    );
    for (slot, &i) in order.iter().enumerate() {
        let f = d.mesh().vertices[&front.vertices[i]];
        let b = d.mesh().vertices[&back.vertices[slot]];
        assert_eq!(f[0].to_bits(), b[0].to_bits());
        assert_eq!(f[1].to_bits(), b[1].to_bits());
        assert_eq!(f64::from(f[2]) - f64::from(b[2]), 0.25);
    }
    for r in role(d.content(), "case.rim") {
        let f = &d.mesh().faces[&r];
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, mesh_model::FaceShading::Flat);
        assert_eq!(d.mesh().game_attributes.uv1[&r], f.corner_uvs);
    }
}
#[test]
fn shell_holed_sheet_keeps_legacy_hole_refusal_and_rejects_bad_domains_atomically() {
    let mut legacy = fixture();
    legacy["steps"][1]["action"]["operation"]["kind"] = json!("shell_finish");
    let mut d = Document::new(PolyMesh::default()).unwrap();
    assert!(
        d.apply_commands(
            "legacy",
            vec![Command::DefineProgram {
                program: program(legacy)
            }],
            &mut Reference
        )
        .unwrap_err()
        .to_string()
        .contains("step_execution_failed")
    );
    assert!(d.mesh().faces.is_empty());
    assert_eq!(d.revision(), 0);
    d.apply_commands(
        "case",
        vec![Command::DefineProgram {
            program: program(fixture()),
        }],
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let rev = d.revision();
    for (name, values) in [
        (
            "bad-width",
            BTreeMap::from([("rim_width".into(), 0.125), ("thickness".into(), 0.125)]),
        ),
        ("zero", BTreeMap::from([("thickness".into(), 0.)])),
    ] {
        assert!(
            d.apply_commands(
                name,
                vec![Command::SetParameters { values }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), rev);
    }
    let mut bad = fixture();
    bad["steps"][1]["action"]["target"]["entity_kind"] = json!("edge");
    assert!(
        d.apply_commands(
            "wrong-kind",
            vec![Command::ReplaceProgram {
                program: program(bad)
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
}
