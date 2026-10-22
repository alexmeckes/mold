use mesh_document::{program::Program, *};
use mesh_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Reference;
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        evaluate_reference(p).map_err(|e| e.to_string())
    }
}
fn body() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn selection(rib: bool) -> SelectionOperation {
    SelectionOperation::PathFeature {
        params: path_feature::Params {
            anchor: [0., 0., 2.],
            tangent: [1., 0., 0.],
            path: vec![[-2., -1.], [1., -1.], [1., 1.]],
            width: 0.5,
            feature: if rib {
                path_feature::Feature::Rib { height: 0.5 }
            } else {
                path_feature::Feature::Groove { depth: 0.5 }
            },
            name: "line".into(),
        },
    }
}
fn target() -> Value {
    json!({"source":{"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}},"entity_kind":"face","min_count":1,"max_count":1})
}
fn program(rib: bool) -> Program {
    serde_json::from_value(json!({"version":1,"parameters":{
        "width":{"value":0.5,"min":0.1,"max":10},
        "amount":{"value":0.5,"min":0.1,"max":5},
        "end":{"value":1,"min":0.5,"max":4}
    },"steps":[{"name":"body","action":{"kind":"box","size":[8,6,4]}},{"name":"line","action":{"kind":"edit","target":target(),"operation":{
        "kind":"path_feature","params":{"anchor":[0,0,2],"tangent":[1,0,0],
        "path":[[-2,-1],[1,-1],[1,{"parameter":"end"}]],"width":{"parameter":"width"},
        "feature":if rib { json!({"kind":"rib","height":{"parameter":"amount"}}) } else {json!({"kind":"groove","depth":{"parameter":"amount"}})},"name":"line"}
    }}}]})).unwrap()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}

#[test]
fn both_path_modes_preview_replay_native_and_history_use_named_roles() {
    for rib in [false, true] {
        let mesh = body();
        let face = select_normal(&mesh, [0., 0., 1.], 0.999).unwrap()[0];
        let mut d = Document::new(mesh.clone()).unwrap();
        d.set_selection("entry", EntityKind::Face, vec![face.0])
            .unwrap();
        let before = d.content().clone();
        let revision = d.revision();
        let commands = vec![Command::ApplyToSelection {
            name: "$entry".into(),
            operation: selection(rib),
            output_prefix: Some("line".into()),
        }];
        let prepared = d
            .prepare_commands("line", commands.clone(), &mut Reference)
            .unwrap();
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        let candidate = prepared.preview().clone();
        let role = if rib { "cap" } else { "floor" };
        assert_eq!(candidate.outputs[&format!("line.{role}")].entities.len(), 1);
        assert_eq!(candidate.outputs["line.walls"].entities.len(), 6);
        assert_eq!(candidate.outputs["line.vertices.rim"].entities.len(), 6);
        d.commit(prepared).unwrap();
        assert_eq!(d.content(), &candidate);
        assert!(
            d.apply_commands("line", commands.clone(), &mut Reference)
                .unwrap()
                .replayed
        );
        assert!((volume(d.mesh()) - (192. + if rib { 1.25 } else { -1.25 })).abs() < 1e-6);
        let mut loaded = Document::from_json(&d.to_json().unwrap()).unwrap();
        assert_eq!(loaded.content(), &candidate);
        assert!(
            loaded
                .apply_commands("line", commands, &mut Reference)
                .unwrap()
                .replayed
        );
        assert_eq!(
            loaded
                .resolve_selection(&format!("$line.{role}"))
                .unwrap()
                .len(),
            1
        );
        d.undo().unwrap();
        assert_eq!(d.mesh(), &mesh);
        d.redo().unwrap();
        assert_eq!(d.content(), &candidate);
    }
}

#[test]
fn path_width_coordinates_and_feature_amount_regenerate_with_analytical_volume() {
    for rib in [false, true] {
        let mut d = Document::new(PolyMesh::default()).unwrap();
        d.apply_commands(
            "define",
            vec![Command::DefineProgram {
                program: program(rib),
            }],
            &mut Reference,
        )
        .unwrap();
        let before = d.content().clone();
        d.apply_commands(
            "resize",
            vec![Command::SetParameters {
                values: BTreeMap::from([
                    ("width".into(), 0.75),
                    ("amount".into(), 0.75),
                    ("end".into(), 1.5),
                ]),
            }],
            &mut Reference,
        )
        .unwrap();
        let changed = d.content().clone();
        assert_ne!(before.mesh, changed.mesh);
        assert!((volume(d.mesh()) - (192. + if rib { 3.09375 } else { -3.09375 })).abs() < 1e-6);
        assert_eq!(
            Document::from_json(&d.to_json().unwrap())
                .unwrap()
                .content(),
            &changed
        );
        let revision = d.revision();
        for (name, value) in [("width", 10.), ("end", 4.)] {
            assert!(
                d.apply_commands(
                    format!("bad-{name}"),
                    vec![Command::SetParameters {
                        values: BTreeMap::from([(name.into(), value)])
                    }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(d.content(), &changed);
            assert_eq!(d.revision(), revision);
        }
        if !rib {
            assert!(
                d.apply_commands(
                    "too-deep",
                    vec![Command::SetParameters {
                        values: BTreeMap::from([("amount".into(), 4.5)])
                    }],
                    &mut Reference
                )
                .is_err()
            );
            assert_eq!(d.content(), &changed);
            assert_eq!(d.revision(), revision);
        }
        d.undo().unwrap();
        assert_eq!(d.content(), &before);
        d.redo().unwrap();
        assert_eq!(d.content(), &changed);
    }
}

#[test]
fn invalid_path_discards_the_entire_transaction_and_valid_continuation_succeeds() {
    let mesh = body();
    let face = select_normal(&mesh, [0., 0., 1.], 0.999).unwrap()[0];
    let mut d = Document::new(mesh).unwrap();
    d.set_selection("entry", EntityKind::Face, vec![face.0])
        .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let good = Command::ApplyToSelection {
        name: "entry".into(),
        operation: selection(false),
        output_prefix: Some("line".into()),
    };
    let mut bad = selection(true);
    let SelectionOperation::PathFeature { params } = &mut bad else {
        unreachable!()
    };
    params.path = vec![[0., 0.], [1., 0.], [0., 0.]];
    assert!(
        d.apply_commands(
            "atomic",
            vec![
                good.clone(),
                Command::ApplyToSelection {
                    name: "entry".into(),
                    operation: bad,
                    output_prefix: None
                }
            ],
            &mut Reference
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    d.apply_commands("continue", vec![good], &mut Reference)
        .unwrap();
    assert_eq!(d.resolve_selection("$line.floor").unwrap().len(), 1);
}
