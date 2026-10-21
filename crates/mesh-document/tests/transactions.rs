//! Explicit reference execution is test-only; production document dispatch is caller-supplied.
use mesh_document::*;
use mesh_model::{Operation, OperationPlan, PolyMesh, Primitive};
#[derive(Default)]
struct Reference {
    calls: usize,
    fail_at: Option<usize>,
    corrupt: bool,
}
impl Executor for Reference {
    fn backend_name(&self) -> &str {
        "test-only-reference"
    }
    fn execute(&mut self, p: &OperationPlan) -> std::result::Result<PolyMesh, String> {
        self.calls += 1;
        if self.fail_at == Some(self.calls) {
            return Err("injected backend failure".into());
        }
        let mut m = mesh_model::evaluate_reference(p).map_err(|e| e.to_string())?;
        if self.corrupt {
            m.vertices.values_mut().next().unwrap()[0] = f32::NAN;
        }
        Ok(m)
    }
}
fn box_doc() -> (Document, Reference) {
    let mut d = Document::new(PolyMesh::default()).unwrap();
    let mut r = Reference::default();
    d.apply(
        "box",
        vec![Operation::Primitive(Primitive::Box { size: [2., 2., 2.] })],
        &mut r,
    )
    .unwrap();
    (d, r)
}
fn top(d: &Document) -> mesh_model::FaceId {
    *d.mesh()
        .faces
        .keys()
        .max_by(|a, b| {
            let z = |f: &&mesh_model::FaceId| {
                let f = &d.mesh().faces[f];
                f.vertices
                    .iter()
                    .map(|v| d.mesh().vertices[v][2])
                    .sum::<f32>()
                    / f.vertices.len() as f32
            };
            z(a).total_cmp(&z(b))
        })
        .unwrap()
}
#[test]
fn preview_named_composite_commit_reject_undo_redo() {
    let (mut d, mut r) = box_doc();
    d.set_selection("top", EntityKind::Face, vec![top(&d).0])
        .unwrap();
    let before = d.content().clone();
    let rev = d.revision();
    let commands = vec![
        Command::ApplyToSelection {
            name: "$top".into(),
            operation: SelectionOperation::Extrude {
                offset: [0., 0., 1.],
            },
            output_prefix: Some("extrusion".into()),
        },
        Command::ApplyToSelection {
            name: "$extrusion.top".into(),
            operation: SelectionOperation::Inset { distance: 0.2 },
            output_prefix: Some("detail".into()),
        },
        Command::SelectOutput {
            name: "cap".into(),
            role: "detail.inset".into(),
        },
    ];
    let p = d
        .prepare_commands("extrude-inset", commands, &mut r)
        .unwrap();
    assert_eq!(d.revision(), rev);
    assert_eq!(d.content(), &before);
    assert_ne!(p.preview().mesh, before.mesh);
    assert_eq!(p.provenance().len(), 2);
    let receipt = d.commit(p).unwrap();
    assert_eq!(receipt.backend, "test-only-reference");
    assert_eq!(receipt.revision, rev + 1);
    assert_eq!(d.resolve_faces("$cap").unwrap().len(), 1);
    assert_eq!(d.resolve_faces("$detail.cap").unwrap().len(), 1);
    assert!(d.resolve_faces("$detail.vertices.cap").is_err());
    let after = d.content().clone();
    let high = d.next_id();
    let failed = d.apply(
        "reject",
        vec![Operation::Inset {
            face: d.resolve_faces("cap").unwrap()[0],
            distance: 100.,
        }],
        &mut r,
    );
    assert!(failed.is_err());
    assert_eq!(d.content(), &after);
    assert_eq!(d.revision(), rev + 1);
    d.undo().unwrap();
    assert_eq!(d.content(), &before);
    assert_eq!(d.next_id(), high);
    assert_eq!(d.revision(), rev + 2);
    d.redo().unwrap();
    assert_eq!(d.content(), &after);
    assert_eq!(d.revision(), rev + 3);
}
#[test]
fn composite_backend_failure_is_atomic_no_fallback() {
    let (mut d, mut r) = box_doc();
    let before = d.content().clone();
    let revision = d.revision();
    let high = d.next_id();
    let f = top(&d);
    r.fail_at = Some(r.calls + 2);
    assert!(
        d.apply(
            "fail",
            vec![
                Operation::Extrude {
                    faces: vec![f],
                    offset: [0., 0., 0.5]
                },
                Operation::Extrude {
                    faces: vec![f],
                    offset: [0., 0., 0.5]
                }
            ],
            &mut r
        )
        .is_err()
    );
    assert_eq!(r.calls, 3);
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    assert!(d.next_id() > high);
    assert_eq!(d.history().len(), 1);
}
#[test]
fn stale_foreign_revision_refs_and_request_replay() {
    let (mut d, mut r) = box_doc();
    let f = top(&d);
    d.set_selection("face", EntityKind::Face, vec![f.0])
        .unwrap();
    let reference = d.resolve_selection("face").unwrap().remove(0);
    let p = d
        .prepare(
            "preview",
            vec![Operation::Extrude {
                faces: vec![f],
                offset: [0., 0., 0.2],
            }],
            &mut r,
        )
        .unwrap();
    let op = Operation::Inset {
        face: f,
        distance: 0.1,
    };
    let receipt = d.apply("once", vec![op.clone()], &mut r).unwrap();
    assert!(matches!(d.commit(p), Err(DocumentError::Stale)));
    assert!(matches!(d.check_ref(&reference), Err(DocumentError::Stale)));
    let calls = r.calls;
    let replay = d.apply("once", vec![op], &mut r).unwrap();
    assert!(replay.replayed);
    assert_eq!(replay.revision, receipt.revision);
    assert_eq!(r.calls, calls);
    assert!(matches!(
        d.apply(
            "once",
            vec![Operation::DeleteFaces { faces: vec![f] }],
            &mut r
        ),
        Err(DocumentError::RequestConflict)
    ));
    let mut other = Document::new(d.mesh().clone()).unwrap();
    let p = other
        .prepare(
            "foreign",
            vec![Operation::DeleteFaces { faces: vec![f] }],
            &mut r,
        )
        .unwrap();
    assert!(matches!(d.commit(p), Err(DocumentError::Stale)));
}
#[test]
fn invalid_backend_output_never_publishes() {
    let (mut d, mut r) = box_doc();
    let before = d.content().clone();
    r.corrupt = true;
    assert!(
        d.apply(
            "nan",
            vec![Operation::Inset {
                face: top(&d),
                distance: 0.1
            }],
            &mut r
        )
        .is_err()
    );
    assert_eq!(d.content(), &before);
}
#[test]
fn save_load_history_integrity_and_allocator_after_branch() {
    let (mut d, mut r) = box_doc();
    let f = top(&d);
    d.apply(
        "extrude",
        vec![Operation::Extrude {
            faces: vec![f],
            offset: [0., 0., 0.5],
        }],
        &mut r,
    )
    .unwrap();
    let high = d.next_id();
    d.undo().unwrap();
    let text = d.to_json().unwrap();
    let mut loaded = Document::from_json(&text).unwrap();
    assert_eq!(loaded.id(), d.id());
    assert_eq!(loaded.content(), d.content());
    assert_eq!(loaded.revision(), d.revision());
    assert!(loaded.can_redo());
    loaded.redo().unwrap();
    loaded.undo().unwrap();
    loaded
        .apply(
            "branch",
            vec![Operation::Inset {
                face: f,
                distance: 0.1,
            }],
            &mut r,
        )
        .unwrap();
    assert!(!loaded.can_redo());
    assert!(loaded.next_id() > high);
    let history = loaded.history();
    let created = &history.last().unwrap().provenance[0].created;
    assert!(created.iter().all(|r| match r {
        EntityRef::Vertex(v) => v.0 >= high,
        EntityRef::Edge(e) => e.0 >= high,
        EntityRef::Face(f) => f.0 >= high,
    }));
    let path = std::env::temp_dir().join(format!("mesh-document-{}.json", loaded.id()));
    loaded.save(&path).unwrap();
    let reopened = Document::load(&path).unwrap();
    assert_eq!(reopened.content(), loaded.content());
    std::fs::remove_file(path).unwrap();
    let mut corrupt: serde_json::Value = serde_json::from_str(&text).unwrap();
    corrupt["payload"]["revision"] = serde_json::json!(999);
    assert!(Document::from_json(&serde_json::to_string(&corrupt).unwrap()).is_err());
    let mut corrupt: serde_json::Value = serde_json::from_str(&text).unwrap();
    corrupt["schema"] = serde_json::json!(99);
    assert!(Document::from_json(&serde_json::to_string(&corrupt).unwrap()).is_err());
}
#[test]
fn protocol_unknown_fields_and_wrong_kind_selections_rejected() {
    assert!(
        serde_json::from_str::<Command>(
            r#"{"command":"select_output","name":"top","role":"cap","silently_ignored":true}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<SelectionOperation>(
            r#"{"kind":"extrude","offset":[0,0,1],"distance":2}"#
        )
        .is_err()
    );
    let (mut d, _) = box_doc();
    let vertex = d.mesh().vertices.keys().next().unwrap().0;
    assert!(
        d.set_selection("wrong-kind", EntityKind::Face, vec![vertex])
            .is_err()
    );
}

#[test]
fn intersection_diagnostic_ids_cannot_be_reused_by_a_retry() {
    let (mut d, mut r) = box_doc();
    let f = top(&d);
    d.apply(
        "inset",
        vec![Operation::Inset {
            face: f,
            distance: 0.25,
        }],
        &mut r,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let previous_next = d.next_id();
    let error = d
        .apply(
            "cross-bottom",
            vec![Operation::Extrude {
                faces: vec![f],
                offset: [0., 0., -4.],
            }],
            &mut r,
        )
        .unwrap_err();
    let reserved = if let DocumentError::Operation {
        source:
            mesh_model::ModelError::Intersection {
                candidate_next_id,
                diagnostics,
            },
        ..
    } = error
    {
        assert!(!diagnostics.is_empty());
        candidate_next_id
    } else {
        panic!("expected structured intersection failure")
    };
    assert!(reserved > previous_next);
    assert!(d.next_id() >= reserved);
    assert_eq!(d.content(), &before);
    assert_eq!(d.revision(), revision);
    let receipt = d
        .apply(
            "recover",
            vec![Operation::Extrude {
                faces: vec![f],
                offset: [0., 0., -0.5],
            }],
            &mut r,
        )
        .unwrap();
    for entity in &receipt.provenance[0].created {
        let id = match entity {
            EntityRef::Face(v) => v.0,
            EntityRef::Vertex(v) => v.0,
            EntityRef::Edge(v) => v.0,
        };
        assert!(id >= reserved, "a provisional failure ID was reused");
    }
}
