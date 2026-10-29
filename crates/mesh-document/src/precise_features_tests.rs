use super::*;
use crate::precise_features::{Action, Feature, FeatureOperation, Weights};
struct Reference;
impl PreciseExecutor for Reference {
    fn backend_name(&self) -> &str {
        "feature-test-reference"
    }
    fn execute_precise(
        &mut self,
        plan: &PreciseOperationPlanV1,
    ) -> std::result::Result<PreciseMeshV1, String> {
        precise::execute_reference(plan).map_err(|e| e.to_string())
    }
}
fn fixture() -> PreciseDocumentV1 {
    let cube = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *cube.faces.keys().next().unwrap();
    let mesh = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &cube,
            &Operation::DeleteFaces {
                faces: cube.faces.keys().filter(|&&f| f != face).copied().collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let mut legacy = Document::new(mesh).unwrap();
    legacy
        .set_selection("sheet", EntityKind::Face, vec![face.0])
        .unwrap();
    let vertices = legacy.mesh().faces[&face]
        .vertices
        .iter()
        .map(|v| v.0)
        .collect();
    legacy
        .set_selection("domain", EntityKind::Vertex, vertices)
        .unwrap();
    PreciseDocumentV1::from_legacy(legacy.content()).unwrap()
}
fn named_target(name: &str, kind: EntityKind, count: usize) -> program::Target {
    program::Target {
        source: program::Source::Named { name: name.into() },
        entity_kind: kind,
        min_count: count,
        max_count: count,
    }
}
fn define() -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::Define {
            features: vec![
                Feature {
                    name: "shell".into(),
                    target: named_target("sheet", EntityKind::Face, 1),
                    operation: FeatureOperation::QuadShell {
                        thickness: 0.1,
                        placement: mesh_model::variable_shell::ShellPlacement::Outward,
                        weights: Some(Weights {
                            target: named_target("domain", EntityKind::Vertex, 4),
                            values: vec![1., 1., 1., 1.],
                        }),
                    },
                },
                Feature {
                    name: "placed".into(),
                    target: program::Target {
                        source: program::Source::Output {
                            step: "shell".into(),
                            role: "faces".into(),
                        },
                        entity_kind: EntityKind::Face,
                        min_count: 6,
                        max_count: 6,
                    },
                    operation: FeatureOperation::Place {
                        params: precise::placement::Params {
                            matrix: [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
                            offset: [16.123456789012345, -0., 3.],
                        },
                    },
                },
            ],
        },
    }]
}
fn edit(t: f64) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::EditShell {
            name: "shell".into(),
            thickness: Some(t),
            weights: None,
        },
    }]
}
fn rechecksum(v: &mut serde_json::Value) {
    let state: State = serde_json::from_value(v["payload"].clone()).unwrap();
    v["checksum"] = digest(&state).unwrap().into();
}
fn sorted_positions(c: &PreciseContentV1) -> Vec<[f64; 3]> {
    let mut p = c.mesh.vertices.values().copied().collect::<Vec<_>>();
    p.sort_by(|a, b| {
        a[0].total_cmp(&b[0])
            .then(a[1].total_cmp(&b[1]))
            .then(a[2].total_cmp(&b[2]))
    });
    p
}
#[test]
fn precise_feature_stack_source_replay_parameters_and_recovery() {
    let mut d = fixture();
    d.apply(
        "precise-source".into(),
        vec![Command::ApplyToTarget {
            target: named_target("sheet", EntityKind::Face, 1),
            operation: SelectionOperation::PrecisePlace {
                params: precise::placement::Params {
                    matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                    offset: [0.123456789012345, -0., 0.],
                },
            },
            output_prefix: Some("source_placed".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(
        d.content()
            .mesh
            .vertices
            .values()
            .any(|p| p[0] != f64::from(p[0] as f32))
    );
    let original = d.content().clone();
    let preview = d
        .prepare("define".into(), define(), &mut Reference)
        .unwrap();
    assert!(exact(d.content(), &original));
    assert_eq!(preview.preview().outputs["placed.faces"].entities.len(), 6);
    d.commit(preview).unwrap();
    let first = d.content().clone();
    let source = first.feature_stack.as_ref().unwrap().source.clone();
    assert!(exact(&source.mesh, &original.mesh));
    assert!(
        d.apply("define".into(), define(), &mut Reference)
            .unwrap()
            .replayed
    );
    let edited = d
        .apply("thicker".into(), edit(0.12), &mut Reference)
        .unwrap();
    let reset = &edited.provenance[0];
    assert_eq!(reset.program_step.as_deref(), Some("$base"));
    assert!(reset.output_roles.is_empty());
    assert!(reset.face_ancestry.is_empty());
    let old_generated = entities(&first.mesh)
        .difference(&entities(&source.mesh))
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(
        reset.removed.iter().copied().collect::<BTreeSet<_>>(),
        old_generated
    );
    let restored_source = entities(&source.mesh)
        .difference(&entities(&first.mesh))
        .copied()
        .collect::<BTreeSet<_>>();
    assert_eq!(
        reset.created.iter().copied().collect::<BTreeSet<_>>(),
        restored_source
    );
    assert_eq!(edited.provenance[1].program_step.as_deref(), Some("shell"));
    assert_eq!(edited.provenance[2].program_step.as_deref(), Some("placed"));
    assert!(
        d.apply("thicker".into(), edit(0.12), &mut Reference)
            .unwrap()
            .replayed
    );
    assert!(exact(
        &d.content().feature_stack.as_ref().unwrap().source,
        &source
    ));
    assert_ne!(sorted_positions(d.content()), sorted_positions(&first));
    let second_ids = d.content().outputs["shell.faces"].entities.clone();
    d.apply("original".into(), edit(0.1), &mut Reference)
        .unwrap();
    assert_eq!(sorted_positions(d.content()), sorted_positions(&first));
    assert!(
        d.content().outputs["shell.faces"]
            .entities
            .iter()
            .all(|v| !second_ids.contains(v))
    );
    let native = d.to_json().unwrap();
    assert!(native.contains("precise_feature_stack_v1"));
    let mut restored = PreciseDocumentV1::from_json(&native).unwrap();
    assert!(exact(restored.content(), d.content()));
    restored.undo().unwrap();
    assert_ne!(
        sorted_positions(restored.content()),
        sorted_positions(&first)
    );
    restored.redo().unwrap();
    assert_eq!(
        sorted_positions(restored.content()),
        sorted_positions(&first)
    );
    restored.undo().unwrap();
    let highwater = restored.next_id();
    restored
        .apply("branch".into(), edit(0.11), &mut Reference)
        .unwrap();
    assert!(
        restored
            .content()
            .mesh
            .faces
            .keys()
            .all(|f| f.0 >= highwater)
    );
    assert!(!restored.can_redo());
    assert!(PreciseDocumentV1::from_json(&restored.to_json().unwrap()).is_ok());
}
#[test]
fn precise_feature_stack_atomic_previews_foreign_stale_and_allocations() {
    let mut d = fixture();
    let discarded = d
        .prepare("discard".into(), define(), &mut Reference)
        .unwrap();
    let reserved = discarded.preview().mesh.next_id;
    drop(discarded);
    let p = d
        .prepare("define".into(), define(), &mut Reference)
        .unwrap();
    assert!(p.preview().mesh.faces.keys().all(|f| f.0 >= reserved));
    d.commit(p).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let allocator = d.next_id();
    let mut bad = define();
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut bad[0]
    else {
        unreachable!()
    };
    features[1].target.min_count = 7;
    features[1].target.max_count = 7;
    let mut fresh = fixture();
    let fresh_before = fresh.content().clone();
    assert!(
        fresh
            .prepare("bad-downstream".into(), bad, &mut Reference)
            .is_err()
    );
    assert!(exact(fresh.content(), &fresh_before));
    assert!(fresh.next_id() > fresh_before.mesh.next_id);
    let fresh_allocator = fresh.next_id();
    let mut geometric = define();
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut geometric[0]
    else {
        unreachable!()
    };
    let FeatureOperation::Place { params } = &mut features[1].operation else {
        unreachable!()
    };
    params.matrix[0][0] = 0.5;
    assert!(
        fresh
            .prepare("invalid-rotation".into(), geometric, &mut Reference)
            .is_err()
    );
    assert!(exact(fresh.content(), &fresh_before));
    assert!(fresh.next_id() > fresh_allocator);
    assert!(
        d.prepare("bad-thickness".into(), edit(-1.), &mut Reference)
            .is_err()
    );
    assert!(exact(d.content(), &before));
    assert_eq!(d.revision(), revision);
    assert_eq!(d.next_id(), allocator);
    let p = d
        .prepare("foreign".into(), edit(0.12), &mut Reference)
        .unwrap();
    let mut reopened = PreciseDocumentV1::from_json(&d.to_json().unwrap()).unwrap();
    assert!(matches!(reopened.commit(p), Err(DocumentError::Stale)));
    let stale = d
        .prepare("stale".into(), edit(0.12), &mut Reference)
        .unwrap();
    d.apply("changed".into(), edit(0.13), &mut Reference)
        .unwrap();
    assert!(matches!(d.commit(stale), Err(DocumentError::Stale)));
}
#[test]
fn precise_feature_stack_weights_frozen_and_direct_edits_reject() {
    let mut d = fixture();
    d.apply("define".into(), define(), &mut Reference).unwrap();
    let domain = d
        .content()
        .feature_stack
        .as_ref()
        .unwrap()
        .frozen_weight_domains
        .clone();
    let command = vec![Command::PreciseFeatureStack {
        action: Action::EditShell {
            name: "shell".into(),
            thickness: None,
            weights: Some(vec![1.1; 4]),
        },
    }];
    d.apply("weights".into(), command, &mut Reference).unwrap();
    assert_eq!(
        d.content()
            .feature_stack
            .as_ref()
            .unwrap()
            .frozen_weight_domains,
        domain
    );
    let before = d.content().clone();
    for commands in [
        vec![Command::SetSelection {
            name: "new".into(),
            selection: Selection::default(),
        }],
        vec![Command::Operation {
            operation: Operation::Subdivide { faces: vec![] },
            output_prefix: None,
        }],
        vec![Command::PreciseFeatureStack {
            action: Action::EditShell {
                name: "shell".into(),
                thickness: None,
                weights: Some(vec![1.; 3]),
            },
        }],
    ] {
        assert!(d.apply("invalid".into(), commands, &mut Reference).is_err());
        assert!(exact(d.content(), &before));
    }
}
#[test]
fn precise_feature_stack_rechecksummed_source_definition_and_recipe_corruption_rejects() {
    let mut d = fixture();
    d.apply("define".into(), define(), &mut Reference).unwrap();
    d.apply("edit".into(), edit(0.12), &mut Reference).unwrap();
    let original: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    for change in 0..5 {
        let mut value = original.clone();
        match change {
            0 => {
                value["payload"]["content"]["feature_stack"]["source"]["mesh"]["next_id"] = 1.into()
            }
            1 => {
                value["payload"]["content"]["feature_stack"]["features"][0]["operation"]["thickness"] =
                    0.3.into()
            }
            2 => {
                value["payload"]["content"]["feature_stack"]["frozen_weight_domains"]["shell"] =
                    serde_json::json!([])
            }
            3 => value["payload"]["required_capabilities"] = serde_json::json!([]),
            _ => {
                value["payload"]["requests"]["define"]["after"]["feature_stack"]["source"]["selections"] =
                    serde_json::json!({})
            }
        }
        rechecksum(&mut value);
        assert!(
            PreciseDocumentV1::from_json(&value.to_string()).is_err(),
            "corruption {change}"
        );
    }
}
#[test]
fn precise_feature_stack_names_counts_dependencies_and_old_encoding() {
    let mut d = fixture();
    let old = d.to_json().unwrap();
    assert!(!old.contains("feature_stack"));
    assert_eq!(
        PreciseDocumentV1::from_json(&old)
            .unwrap()
            .to_json()
            .unwrap(),
        old
    );
    for change in 0..7 {
        let mut commands = define();
        let Command::PreciseFeatureStack {
            action: Action::Define { features },
        } = &mut commands[0]
        else {
            unreachable!()
        };
        match change {
            0 => features[0].name = "sheet".into(),
            1 => features[0].target = named_target("placed.faces", EntityKind::Face, 6),
            2 => features[0].target.max_count = 0,
            3 => {
                features.swap(0, 1);
            }
            5 => features[0].name = "$base".into(),
            6 => features[0].name = "$shell".into(),
            _ => {
                features[0].target.source = program::Source::Query {
                    query: mesh_model::queries::Query::FaceBounds {
                        min: [-2.; 3],
                        max: [2.; 3],
                        mode: mesh_model::queries::BoundsMode::Contained,
                    },
                }
            }
        }
        assert!(d.apply("invalid".into(), commands, &mut Reference).is_err());
        assert!(d.content().feature_stack.is_none());
    }
}

#[test]
fn precise_feature_stack_nonuniform_source_query_weights_keep_canonical_order() {
    let mut d = fixture();
    let source = d.content().mesh.clone();
    let canonical = source.vertices.keys().copied().collect::<Vec<_>>();
    let positions = canonical
        .iter()
        .map(|v| source.vertices[v])
        .collect::<Vec<_>>();
    let normal_axis = (0..3)
        .find(|&axis| positions.iter().all(|p| p[axis] == positions[0][axis]))
        .unwrap();
    let varying_axis = (normal_axis + 1) % 3;
    let weights = positions
        .iter()
        .map(|p| 1. + 0.125 * p[varying_axis])
        .collect::<Vec<_>>();
    let mut commands = define();
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    features.truncate(1);
    let FeatureOperation::QuadShell {
        weights: authored, ..
    } = &mut features[0].operation
    else {
        unreachable!()
    };
    *authored = Some(Weights {
        target: program::Target {
            source: program::Source::Query {
                query: mesh_model::queries::Query::VertexBounds {
                    min: [-2.; 3],
                    max: [2.; 3],
                },
            },
            entity_kind: EntityKind::Vertex,
            min_count: 4,
            max_count: 4,
        },
        values: weights.clone(),
    });
    d.apply("nonuniform".into(), commands, &mut Reference)
        .unwrap();
    assert_eq!(
        d.content()
            .feature_stack
            .as_ref()
            .unwrap()
            .frozen_weight_domains["shell"],
        canonical
    );
    for (position, weight) in positions.iter().zip(weights) {
        let mut distances = d
            .content()
            .mesh
            .vertices
            .values()
            .filter(|p| {
                (0..3).all(|axis| axis == normal_axis || (p[axis] - position[axis]).abs() < 1e-12)
            })
            .map(|p| (p[normal_axis] - position[normal_axis]).abs())
            .collect::<Vec<_>>();
        distances.sort_by(f64::total_cmp);
        assert_eq!(distances.len(), 2);
        assert!(distances[0] < 1e-12);
        assert!(
            (distances[1] - 0.1 * weight).abs() < 1e-8,
            "{distances:?}, {weight}"
        );
    }
    let native = d.to_json().unwrap();
    assert!(PreciseDocumentV1::from_json(&native).is_ok());
}
#[test]
fn precise_feature_stack_expanded_transaction_budget_is_atomic() {
    let mut d = fixture();
    d.apply("define".into(), define(), &mut Reference).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let commands = (0..129).flat_map(|_| edit(0.12)).collect();
    let error = d
        .prepare("too-many-expanded".into(), commands, &mut Reference)
        .err()
        .unwrap();
    assert!(
        error
            .to_string()
            .contains("expanded transaction operation budget")
    );
    assert!(exact(d.content(), &before));
    assert_eq!(d.revision(), revision);
}

#[test]
fn precise_feature_stack_unrelated_geometry_and_attributes_remain_exact() {
    let cube = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &PolyMesh::default(),
            &Operation::Primitive(mesh_model::Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let sheet = *cube.faces.keys().next().unwrap();
    let opposite = *cube
        .faces
        .iter()
        .find(|(_, f)| {
            f.vertices
                .iter()
                .all(|v| !cube.faces[&sheet].vertices.contains(v))
        })
        .unwrap()
        .0;
    let mut source = mesh_model::evaluate_reference(
        &mesh_model::plan(
            &cube,
            &Operation::DeleteFaces {
                faces: cube
                    .faces
                    .keys()
                    .filter(|&&id| id != sheet && id != opposite)
                    .copied()
                    .collect(),
            },
        )
        .unwrap(),
    )
    .unwrap();
    let unrelated = source
        .faces
        .keys()
        .filter(|&&f| f != sheet)
        .copied()
        .collect::<Vec<_>>();
    for (index, face) in source.faces.values_mut().enumerate() {
        face.material = 7 + index as u32;
    }
    for (&id, face) in &source.faces {
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.1, 0.2, 0.3, 1.]; face.vertices.len()]);
        source
            .game_attributes
            .uv1
            .insert(id, vec![[0.25, 0.75]; face.vertices.len()]);
    }
    let mut legacy = Document::new(source).unwrap();
    legacy
        .set_selection("sheet", EntityKind::Face, vec![sheet.0])
        .unwrap();
    let vertices = legacy.mesh().faces[&sheet]
        .vertices
        .iter()
        .map(|v| v.0)
        .collect();
    legacy
        .set_selection("domain", EntityKind::Vertex, vertices)
        .unwrap();
    let mut d = PreciseDocumentV1::from_legacy(legacy.content()).unwrap();
    let before = d.content().mesh.clone();
    d.apply("define".into(), define(), &mut Reference).unwrap();
    d.apply("edit".into(), edit(0.12), &mut Reference).unwrap();
    for id in unrelated {
        assert!(exact(&d.content().mesh.faces[&id], &before.faces[&id]));
        assert!(exact(
            &d.content().mesh.game_attributes.colors[&id],
            &before.game_attributes.colors[&id]
        ));
        assert!(exact(
            &d.content().mesh.game_attributes.uv1[&id],
            &before.game_attributes.uv1[&id]
        ));
        for v in &before.faces[&id].vertices {
            assert!(exact(&d.content().mesh.vertices[v], &before.vertices[v]));
        }
    }
    for face in &d.content().outputs["shell.front"].entities {
        let EntityRef::Face(id) = face else {
            unreachable!()
        };
        assert_eq!(
            d.content().mesh.faces[id].material,
            before.faces[&sheet].material
        );
        assert_eq!(
            d.content().mesh.game_attributes.colors[id],
            before.game_attributes.colors[&sheet]
        );
        assert_eq!(
            d.content().mesh.game_attributes.uv1[id],
            before.game_attributes.uv1[&sheet]
        );
    }
    assert!(PreciseDocumentV1::from_json(&d.to_json().unwrap()).is_ok());
}
