use mesh_document::{program::Program, *};
use mesh_model::{OperationPlan, PolyMesh};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "mirror-weld-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        mesh_model::evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../docs/examples/mirror-weld/program.json"
    ))
    .unwrap()
}
fn program(v: Value) -> Program {
    serde_json::from_value(v).unwrap()
}
fn check(c: &Content, offset: f64, reach: f64) {
    let mesh = &c.mesh;
    assert_eq!(
        (mesh.vertices.len(), mesh.edges.len(), mesh.faces.len()),
        (16, 26, 12)
    );
    let mut incidence = BTreeMap::new();
    for face in mesh.faces.values() {
        for (a, b) in face.boundary_corner_pairs().unwrap() {
            let mut pair = [face.vertices[a], face.vertices[b]];
            pair.sort();
            *incidence.entry(pair).or_insert(0) += 1;
        }
    }
    assert!(incidence.values().all(|n| *n == 2));
    assert_eq!(
        mesh.vertices.len() as i64 - mesh.edges.len() as i64 + mesh.faces.len() as i64,
        2
    );
    assert_eq!(c.outputs["housing.vertices.seam"].entities.len(), 4);
    assert_eq!(c.outputs["housing.edges.seam"].entities.len(), 4);
    assert_eq!(c.outputs["housing.vertices.created"].entities.len(), 6);
    assert_eq!(c.outputs["housing.original"].entities.len(), 6);
    assert_eq!(c.outputs["housing.mirrored"].entities.len(), 6);
    for r in &c.outputs["housing.vertices.seam"].entities {
        let EntityRef::Vertex(v) = r else {
            panic!("not vertex")
        };
        assert_eq!(f64::from(mesh.vertices[v][0]), offset);
    }
    let positions = mesh
        .vertices
        .values()
        .map(|p| p.map(f64::from))
        .collect::<Vec<_>>();
    assert_eq!(
        positions.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min),
        2. * offset - reach
    );
    assert_eq!(
        positions
            .iter()
            .map(|p| p[0])
            .fold(f64::NEG_INFINITY, f64::max),
        reach
    );
    for point in &positions {
        let reflected = [2. * offset - point[0], point[1], point[2]];
        assert!(positions.contains(&reflected));
    }
    let triangles = mesh_model::triangulate(mesh).unwrap();
    let mut volume = 0.;
    for triangle in &triangles.mesh.triangles {
        let [a, b, c] = triangle.map(|i| triangles.mesh.positions[i as usize].map(f64::from));
        volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.;
    }
    assert!(
        (volume - (2. * (reach - offset) - 0.015625)).abs() < 1e-12,
        "{volume}"
    );
    mesh_model::validate(mesh).unwrap();
}
#[test]
fn mirror_weld_half_housing_exact_plane_edits_preview_replay_and_native() {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let command = Command::DefineProgram {
        program: program(fixture()),
    };
    d.apply_commands("housing", vec![command.clone()], &mut Reference)
        .unwrap();
    check(d.content(), 0., 1.);
    assert!(
        d.apply_commands("housing", vec![command], &mut Reference)
            .unwrap()
            .replayed
    );
    let before = d.content().clone();
    let changes = vec![Command::SetParameters {
        values: BTreeMap::from([("plane_offset".into(), 0.125), ("reach".into(), 1.25)]),
    }];
    let pending = d
        .prepare_commands("plane", changes.clone(), &mut Reference)
        .unwrap();
    assert_eq!(d.content(), &before);
    check(pending.preview(), 0.125, 1.25);
    d.commit(pending).unwrap();
    check(d.content(), 0.125, 1.25);
    assert!(
        d.apply_commands("plane", changes, &mut Reference)
            .unwrap()
            .replayed
    );
    d.undo().unwrap();
    check(d.content(), 0., 1.);
    d.redo().unwrap();
    check(d.content(), 0.125, 1.25);
    let restored = Document::from_json(&d.to_json().unwrap()).unwrap();
    assert_eq!(restored.content(), d.content());
    check(restored.content(), 0.125, 1.25);
}
#[test]
fn mirror_weld_semantic_seam_selection_preserves_every_source_entity_and_own_fields() {
    let value = fixture();
    let mut source = value.clone();
    source["steps"].as_array_mut().unwrap().truncate(1);
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![
            Command::DefineProgram {
                program: program(source),
            },
            Command::BakeProgram {},
        ],
        &mut Reference,
    )
    .unwrap();
    let original = d.mesh().clone();
    let main: program::Target =
        serde_json::from_value(value["steps"][1]["action"]["target"].clone()).unwrap();
    let seam: program::Target =
        serde_json::from_value(value["steps"][1]["action"]["operation"]["seam"].clone()).unwrap();
    let seam_selection = targets::resolve(d.content(), &seam).unwrap();
    let seam_ids = seam_selection.entities.clone();
    d.apply_commands(
        "weld",
        vec![
            Command::SetSelection {
                name: "seam".into(),
                selection: seam_selection,
            },
            Command::ApplyToTarget {
                target: main,
                operation: SelectionOperation::MirrorWeld {
                    seam: "seam".into(),
                    params: Box::new(
                        serde_json::from_value(json!({"axis":"x","offset":0,"side":"positive"}))
                            .unwrap(),
                    ),
                },
                output_prefix: Some("housing".into()),
            },
        ],
        &mut Reference,
    )
    .unwrap();
    check(d.content(), 0., 1.);
    for (id, p) in &original.vertices {
        assert_eq!(d.mesh().vertices[id].map(f32::to_bits), p.map(f32::to_bits));
    }
    for (id, f) in &original.faces {
        assert_eq!(d.mesh().faces[id], *f);
    }
    for (id, e) in &original.edges {
        assert_eq!(d.mesh().edges[id], *e);
    }
    assert_eq!(
        d.content().outputs["housing.edges.seam"]
            .entities
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>(),
        seam_ids.into_iter().collect()
    );
    for (&id, face) in &original.faces {
        let order = std::iter::once(0)
            .chain((1..face.vertices.len()).rev())
            .collect::<Vec<_>>();
        let expected = order
            .iter()
            .map(|&i| {
                let p = original.vertices[&face.vertices[i]].map(f64::from);
                [-p[0], p[1], p[2]]
            })
            .collect::<Vec<_>>();
        let matches = d.content().outputs["housing.mirrored"]
            .entities
            .iter()
            .filter_map(|r| match r {
                EntityRef::Face(f) => Some(*f),
                _ => None,
            })
            .filter(|f| {
                d.mesh().faces[f]
                    .vertices
                    .iter()
                    .map(|v| d.mesh().vertices[v].map(f64::from))
                    .collect::<Vec<_>>()
                    == expected
            })
            .collect::<Vec<_>>();
        assert_eq!(matches.len(), 1, "reflected face {id:?}");
        let mirrored = &d.mesh().faces[&matches[0]];
        assert_eq!(
            mirrored.corner_uvs,
            order
                .iter()
                .map(|&i| face.corner_uvs[i])
                .collect::<Vec<_>>()
        );
        assert_eq!(mirrored.material, face.material);
        assert_eq!(mirrored.shading, face.shading);
    }
}
#[test]
fn mirror_weld_rejects_one_f64_ulp_plane_mismatch_wrong_side_and_bad_target_counts_atomically() {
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
    let revision = d.revision();
    let outside = f64::from_bits(0.125_f64.to_bits() + 1);
    assert_eq!(outside as f32, 0.125_f32);
    let error = d
        .apply_commands(
            "unrounded-plane",
            vec![Command::SetParameters {
                values: BTreeMap::from([("plane_offset".into(), outside)]),
            }],
            &mut Reference,
        )
        .unwrap_err();
    let DocumentError::Program {
        step,
        source: Some(cause),
        ..
    } = error
    else {
        panic!("expected a rejected program edit");
    };
    assert_eq!(step.as_deref(), Some("housing"));
    let DocumentError::Operation {
        operation, source, ..
    } = *cause
    else {
        panic!("expected the geometry failure for the housing step");
    };
    let mesh_model::Operation::MirrorWeld { params, .. } = *operation else {
        panic!("expected the rejected mirror geometry");
    };
    assert_eq!(params.offset.to_bits(), outside.to_bits());
    assert!(
        source
            .to_string()
            .contains("seam must lie exactly on the plane")
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    for (i, (field, value)) in [("side", json!("negative")), ("offset", json!(0.125))]
        .into_iter()
        .enumerate()
    {
        let mut bad = fixture();
        bad["steps"][1]["action"]["operation"]["params"][field] = value;
        assert!(
            d.apply_commands(
                format!("bad{i}"),
                vec![Command::ReplaceProgram {
                    program: program(bad)
                }],
                &mut Reference
            )
            .is_err()
        );
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
    }
    let mut bad = fixture();
    bad["steps"][1]["action"]["operation"]["seam"]["entity_kind"] = json!("face");
    assert!(program(bad).validate().is_err());
}
