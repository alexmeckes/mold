//! Independent adversarial checks for live seed retirement and component splitting.
use mesh_document::*;
use mesh_model::*;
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
fn setup(primitive: Primitive) -> Document {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    d.apply_commands(
        "source",
        vec![Command::Operation {
            operation: Operation::Primitive(primitive),
            output_prefix: Some("source".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    d
}
fn define(d: &mut Document, source: serde_json::Value, seed_max: usize) {
    let selection=serde_json::from_value(json!({"seed":{"source":source,"entity_kind":"face","min_count":1,"max_count":seed_max},"min_count":1,"max_count":100})).unwrap();
    d.apply_commands(
        "component",
        vec![Command::DefineComponent {
            name: "live".into(),
            selection,
        }],
        &mut Reference,
    )
    .unwrap();
}
fn upward() -> serde_json::Value {
    json!({"kind":"query","query":{"kind":"normal","direction":[0,0,1],"min_dot":0.999}})
}
#[test]
fn retired_sole_output_seed_rejects_split_and_delete_but_explicit_removal_allows_them() {
    let mut d = setup(Primitive::Plane { size: [4., 4.] });
    define(
        &mut d,
        json!({"kind":"output","step":"source","role":"faces"}),
        1,
    );
    let face = *d.mesh().faces.keys().next().unwrap();
    let vertices = d.mesh().faces[&face].vertices.clone();
    let before = d.content().clone();
    let revision = d.revision();
    let history = d.history();
    for (name, operation) in [
        (
            "split",
            Operation::FaceSplit {
                face,
                a: vertices[0],
                b: vertices[2],
            },
        ),
        ("delete", Operation::DeleteFaces { faces: vec![face] }),
    ] {
        assert!(d.apply(name, vec![operation], &mut Reference).is_err());
        assert_eq!(d.content(), &before);
        assert_eq!(d.revision(), revision);
        assert_eq!(d.history(), history);
    }
    d.apply_commands(
        "remove-and-delete",
        vec![
            Command::RemoveComponent {
                name: "live".into(),
            },
            Command::Operation {
                operation: Operation::DeleteFaces { faces: vec![face] },
                output_prefix: None,
            },
        ],
        &mut Reference,
    )
    .unwrap();
    assert!(d.mesh().faces.is_empty());
    assert!(d.resolve_faces("live").is_err());
}
#[test]
fn semantic_seed_query_follows_replacement_faces_and_checks_its_own_cardinality() {
    for seed_max in [1, 2] {
        let mut d = setup(Primitive::Plane { size: [4., 4.] });
        define(&mut d, upward(), seed_max);
        let face = *d.mesh().faces.keys().next().unwrap();
        let vertices = d.mesh().faces[&face].vertices.clone();
        let before = d.content().clone();
        let revision = d.revision();
        let result = d.apply(
            "split",
            vec![Operation::FaceSplit {
                face,
                a: vertices[0],
                b: vertices[2],
            }],
            &mut Reference,
        );
        if seed_max == 1 {
            assert!(result.is_err());
            assert_eq!(d.content(), &before);
            assert_eq!(d.revision(), revision);
        } else {
            result.unwrap();
            assert_eq!(d.resolve_faces("live").unwrap().len(), 2);
            assert!(!d.mesh().faces.contains_key(&face));
            let reopened = Document::from_json(&d.to_json().unwrap()).unwrap();
            assert_eq!(
                reopened.resolve_faces("live").unwrap(),
                d.resolve_faces("live").unwrap()
            );
            d.undo().unwrap();
            assert_eq!(d.content(), &before);
            d.redo().unwrap();
            assert_eq!(d.resolve_faces("live").unwrap().len(), 2);
        }
    }
}
#[test]
fn splitting_apart_surviving_output_seeds_rejects_while_single_query_seed_follows_its_component() {
    for all_seeds in [true, false] {
        let mut d = setup(Primitive::Box { size: [4.; 3] });
        let top = select_normal(d.mesh(), [0., 0., 1.], 0.999).unwrap()[0];
        let bottom = select_normal(d.mesh(), [0., 0., -1.], 0.999).unwrap()[0];
        if all_seeds {
            define(
                &mut d,
                json!({"kind":"output","step":"source","role":"faces"}),
                6,
            );
        } else {
            define(&mut d, upward(), 1);
        }
        let sides = d
            .mesh()
            .faces
            .keys()
            .copied()
            .filter(|f| *f != top && *f != bottom)
            .collect();
        let before = d.content().clone();
        let revision = d.revision();
        let result = d.apply(
            "disconnect",
            vec![Operation::DeleteFaces { faces: sides }],
            &mut Reference,
        );
        if all_seeds {
            assert!(result.is_err());
            assert_eq!(d.content(), &before);
            assert_eq!(d.revision(), revision);
        } else {
            result.unwrap();
            assert_eq!(d.mesh().faces.len(), 2);
            let live = d.resolve_faces("live").unwrap();
            assert_eq!(live, vec![top]);
            assert_eq!(
                Document::from_json(&d.to_json().unwrap())
                    .unwrap()
                    .resolve_faces("live")
                    .unwrap(),
                vec![top]
            );
        }
    }
}
