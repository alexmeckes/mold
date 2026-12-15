use mesh_document::{
    program::{Action, Program},
    *,
};
use mesh_model::{Operation, OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::BTreeMap;
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "attributed-boolean-public-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/attributed-boolean-solid/program.json"
    ))
    .unwrap()
}
fn parse(p: Value) -> Program {
    serde_json::from_value(p).unwrap()
}
fn build(p: Program) -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "build",
        vec![Command::DefineProgram { program: p }],
        &mut Reference,
    )
    .unwrap();
    d
}
fn groups(c: &Content, name: &str) -> Vec<mesh_model::FaceId> {
    c.outputs[&format!("pocket.{name}")]
        .entities
        .iter()
        .map(|r| match r {
            EntityRef::Face(id) => *id,
            _ => panic!("face role"),
        })
        .collect()
}
// The source charts are calibrated separately, before operand placement. No
// Boolean output is used to derive the expected face-local affine coefficients.
fn chart_meshes(p: &Value) -> [PolyMesh; 2] {
    let steps = p["steps"].as_array().unwrap();
    let source = build(parse(
        json!({"version":1,"parameters":{},"steps":&steps[..3]}),
    ));
    let operand = build(parse(
        json!({"version":1,"parameters":{},"steps":steps[3]["action"]["steps"]}),
    ));
    [source.mesh().clone(), operand.mesh().clone()]
}
fn verify(d: &Document, x: f64, calibrated: &[PolyMesh; 2], paint: [bool; 2]) {
    let m = d.mesh();
    assert_eq!(
        mesh_model::spatial::check_intersections(m).unwrap().len(),
        0
    );
    let index = mesh_model::spatial::SpatialIndex::new(m).unwrap();
    assert_eq!(
        index
            .ray_cast([x, 0., 3.], [0., 0., -1.])
            .unwrap()
            .unwrap()
            .point,
        [x, 0., 0.]
    );
    assert_eq!(
        index
            .ray_cast([-2.5, 0., 3.], [0., 0., -1.])
            .unwrap()
            .unwrap()
            .point,
        [-2.5, 0., 1.]
    );
    let source = groups(d.content(), "source_surfaces");
    let cuts = groups(d.content(), "cut_surfaces");
    assert!(source.iter().all(|f| !cuts.contains(f)));
    assert_eq!(source.len() + cuts.len(), m.faces.len());
    let tri = mesh_model::triangulate(m).unwrap().mesh;
    let mut six_volume = 0.;
    for t in tri.triangles {
        let a = tri.positions[t[0] as usize].map(f64::from);
        let b = tri.positions[t[1] as usize].map(f64::from);
        let c = tri.positions[t[2] as usize].map(f64::from);
        six_volume += a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    assert_eq!(six_volume / 6., 44.);
    for (body, ids) in [source, cuts].iter().enumerate() {
        for id in ids {
            let face = &m.faces[id];
            assert_eq!(face.material, if body == 0 { 0 } else { 22 });
            assert_eq!(
                m.game_attributes.colors[id],
                vec![
                    if body == 0 {
                        [0.25, 0.5, 0.75, 1.]
                    } else {
                        [0.75, 0.25, 0.5, 1.]
                    };
                    face.vertices.len()
                ]
            );
            assert_eq!(m.game_attributes.uv1.contains_key(id), paint[body]);
            if !paint[body] {
                continue;
            }
            let points = face
                .vertices
                .iter()
                .map(|v| {
                    let mut p = m.vertices[v].map(f64::from);
                    if body == 1 {
                        p[0] -= x;
                        p[2] -= 1.;
                    }
                    p
                })
                .collect::<Vec<_>>();
            let source = &calibrated[body];
            let candidates = source
                .faces
                .iter()
                .filter_map(|(fid, f)| {
                    let p = f
                        .vertices
                        .iter()
                        .map(|v| source.vertices[v].map(f64::from))
                        .collect::<Vec<_>>();
                    let axis = (0..3).find(|&a| p.iter().all(|q| q[a] == p[0][a]))?;
                    points
                        .iter()
                        .all(|q| q[axis] == p[0][axis])
                        .then_some((*fid, p, axis))
                })
                .collect::<Vec<_>>();
            assert_eq!(candidates.len(), 1);
            let (parent, p, axis) = &candidates[0];
            let axes = (0..3).filter(|a| a != axis).collect::<Vec<_>>();
            let (i, j) = (axes[0], axes[1]);
            let uvs = &source.game_attributes.uv1[parent];
            let a = p[0];
            let b = p[1];
            let c = p[2];
            let xi = b[i] - a[i];
            let xj = b[j] - a[j];
            let yi = c[i] - a[i];
            let yj = c[j] - a[j];
            let det = xi * yj - xj * yi;
            assert_ne!(det, 0.);
            for (point, actual) in points.iter().zip(&m.game_attributes.uv1[id]) {
                for channel in 0..2 {
                    let s = f64::from(uvs[1][channel] - uvs[0][channel]);
                    let t = f64::from(uvs[2][channel] - uvs[0][channel]);
                    let u = (s * yj - t * xj) / det;
                    let v = (t * xi - s * yi) / det;
                    let expected = (f64::from(uvs[0][channel])
                        + u * (point[i] - a[i])
                        + v * (point[j] - a[j])) as f32;
                    assert_eq!(actual[channel].to_bits(), expected.to_bits());
                }
            }
        }
    }
}
#[test]
fn attributed_boolean_body_pocket_chart_fields_material_and_scalar_recovery() {
    for paint in [[false, false], [true, false], [false, true], [true, true]] {
        let mut p = fixture();
        if !paint[0] {
            p["steps"].as_array_mut().unwrap().remove(1);
        }
        let body = p["steps"]
            .as_array()
            .unwrap()
            .iter()
            .position(|s| s["name"] == "cutter")
            .unwrap();
        if !paint[1] {
            p["steps"][body]["action"]["steps"]
                .as_array_mut()
                .unwrap()
                .remove(1);
        }
        // The complete fixture supplies both independently calibrated charts.
        let calibrated = chart_meshes(&fixture());
        let mut d = build(parse(p));
        verify(&d, 0., &calibrated, paint);
        assert_eq!(
            groups(d.content(), "operand.tool_shell"),
            groups(d.content(), "cut_surfaces")
        );
        let before = d.content().clone();
        let edits = vec![Command::SetParameters {
            values: BTreeMap::from([("tool_x".into(), 1.)]),
        }];
        let pending = d
            .prepare_commands("move", edits.clone(), &mut Reference)
            .unwrap();
        assert_eq!(d.content(), &before);
        d.commit(pending).unwrap();
        verify(&d, 1., &calibrated, paint);
        assert!(
            d.apply_commands("move", edits, &mut Reference)
                .unwrap()
                .replayed
        );
        let after = d.content().clone();
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &after);
        let text = d.to_json().unwrap();
        assert_eq!(Document::from_json(&text).unwrap().to_json().unwrap(), text);
    }
}
#[test]
fn attributed_boolean_direct_and_legacy_refusal_are_independent() {
    let p = fixture();
    let operands = chart_meshes(&p);
    let mut operand = operands[1].clone();
    let plan = mesh_model::plan(
        &operand,
        &Operation::Transform {
            vertices: operand.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0., 0., 1.],
        },
    )
    .unwrap();
    operand = mesh_model::evaluate_reference(&plan).unwrap();
    for f in operand.faces.values_mut() {
        f.material = 22;
    }
    let mut d = Document::new(operands[0].clone()).unwrap();
    let before = d.content().clone();
    let legacy = Operation::BooleanSolid {
        kind: mesh_model::BooleanKind::Difference,
        operand: Box::new(operand.clone()),
        operand_roles: BTreeMap::new(),
    };
    assert!(
        d.apply_commands(
            "legacy",
            vec![Command::Operation {
                operation: legacy,
                output_prefix: Some("pocket".into())
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    d.apply_commands(
        "new",
        vec![Command::Operation {
            operation: Operation::AttributedBooleanSolid {
                kind: mesh_model::BooleanKind::Difference,
                operand: Box::new(operand),
                operand_roles: BTreeMap::new(),
            },
            output_prefix: Some("pocket".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    verify(&d, 0., &operands, [true, true]);
    let mut legacy = fixture();
    legacy["steps"].as_array_mut().unwrap().last_mut().unwrap()["action"]["kind"] =
        json!("boolean_body");
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let before = d.content().clone();
    assert!(
        d.apply_commands(
            "old-program",
            vec![Command::DefineProgram {
                program: parse(legacy)
            }],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
}
#[test]
fn attributed_boolean_body_dependency_validation_preserves_legacy_domain() {
    let mut p = parse(fixture());
    if let Action::AttributedBooleanBody { body, .. } = &mut p.steps.last_mut().unwrap().action {
        *body = "missing".into();
    }
    assert!(p.validate().is_err());
    let mut p = parse(fixture());
    let nested = p.steps.last().unwrap().clone();
    if let Action::Body { steps, .. } = &mut p.steps[3].action {
        steps.push(nested);
    }
    assert!(p.validate().is_err());
}

#[test]
fn attributed_boolean_non_affine_origin_fields_reject_without_publication() {
    let calibrated = chart_meshes(&fixture());
    let mut operand = calibrated[1].clone();
    let placement = mesh_model::plan(
        &operand,
        &Operation::Transform {
            vertices: operand.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0., 0., 1.],
        },
    )
    .unwrap();
    operand = mesh_model::evaluate_reference(&placement).unwrap();
    for channel in ["UV1", "RGBA"] {
        let mut source = calibrated[0].clone();
        // Every box face survives at least partially in this pocket.
        let id = *source.faces.keys().next().unwrap();
        if channel == "UV1" {
            source.game_attributes.uv1.get_mut(&id).unwrap()[2][0] += 0.0625;
        } else {
            source.game_attributes.colors.get_mut(&id).unwrap()[2][0] += 0.0625;
        }
        let mut d = Document::new(source).unwrap();
        let before = d.content().clone();
        let error = d
            .apply_commands(
                "non-affine",
                vec![Command::Operation {
                    operation: Operation::AttributedBooleanSolid {
                        kind: mesh_model::BooleanKind::Difference,
                        operand: Box::new(operand.clone()),
                        operand_roles: BTreeMap::new(),
                    },
                    output_prefix: None,
                }],
                &mut Reference,
            )
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(channel) && error.contains("exactly affine"),
            "{error}"
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), 0);
    }
}
