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
                    target: Some(named_target("sheet", EntityKind::Face, 1)),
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
                    target: Some(program::Target {
                        source: program::Source::Output {
                            step: "shell".into(),
                            role: "faces".into(),
                        },
                        entity_kind: EntityKind::Face,
                        min_count: 6,
                        max_count: 6,
                    }),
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
    features[1].target.as_mut().unwrap().min_count = 7;
    features[1].target.as_mut().unwrap().max_count = 7;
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
            1 => features[0].target = Some(named_target("placed.faces", EntityKind::Face, 6)),
            2 => features[0].target.as_mut().unwrap().max_count = 0,
            3 => {
                features.swap(0, 1);
            }
            5 => features[0].name = "$base".into(),
            6 => features[0].name = "$shell".into(),
            _ => {
                features[0].target.as_mut().unwrap().source = program::Source::Query {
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

fn authored_profile() -> precise::profile_solid::ProfileSource {
    precise::profile_solid::ProfileSource {
        outer: vec![
            [0.123456789012345, 0.234567890123456],
            [6.123456789012345, 0.234567890123456],
            [6.123456789012345, 6.234567890123456],
            [0.123456789012345, 6.234567890123456],
        ],
        holes: vec![precise::profile_solid::ProfileHole {
            name: "opening".into(),
            points: vec![
                [2.123456789012345, 2.234567890123456],
                [2.123456789012345, 4.234567890123456],
                [4.123456789012345, 4.234567890123456],
                [4.123456789012345, 2.234567890123456],
            ],
        }],
        material: 3,
        shading: Default::default(),
        colors: Some(vec![[0.2, 0.4, 0.8, 1.]; 8]),
        uv1: true,
    }
}
fn profile_define(params: precise::profile_solid::Params) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::Define {
            features: vec![Feature {
                name: "solid".into(),
                target: None,
                operation: FeatureOperation::ProfileSolid {
                    profile: authored_profile(),
                    params,
                },
            }],
        },
    }]
}
fn profile_edit(params: precise::profile_solid::Params) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::EditProfileSolid {
            name: "solid".into(),
            params,
        },
    }]
}
fn profile_params(height: f64, top_offset: f64) -> precise::profile_solid::Params {
    precise::profile_solid::Params::Draft { height, top_offset }
}
fn empty_precise() -> PreciseDocumentV1 {
    PreciseDocumentV1::from_legacy(Document::new(PolyMesh::default()).unwrap().content()).unwrap()
}
#[test]
fn precise_authored_profile_constructor_parameter_recovery_and_atomicity() {
    let mut d = empty_precise();
    let baseline = profile_params(3., 0.1);
    let changed = profile_params(4., 0.25);
    let preview = d
        .prepare(
            "draft".into(),
            profile_define(baseline.clone()),
            &mut Reference,
        )
        .unwrap();
    assert!(d.content().mesh.vertices.is_empty());
    assert!(!preview.preview().mesh.vertices.is_empty());
    d.commit(preview).unwrap();
    let original = d.content().clone();
    let source = original.feature_stack.as_ref().unwrap();
    assert!(source.source.mesh.vertices.is_empty());
    assert!(source.features[0].target.is_none());
    assert!(
        d.apply(
            "draft".into(),
            profile_define(baseline.clone()),
            &mut Reference
        )
        .unwrap()
        .replayed
    );
    let pending = d
        .prepare(
            "stale".into(),
            profile_edit(changed.clone()),
            &mut Reference,
        )
        .unwrap();
    d.apply("changed".into(), profile_edit(changed), &mut Reference)
        .unwrap();
    assert!(matches!(d.commit(pending), Err(DocumentError::Stale)));
    assert_ne!(sorted_positions(d.content()), sorted_positions(&original));
    let before_invalid = d.content().clone();
    let revision = d.revision();
    for params in [
        profile_params(-1., 0.1),
        profile_params(4., 100.),
        precise::profile_solid::Params::Stepped { stations: vec![] },
    ] {
        assert!(
            d.apply("bad".into(), profile_edit(params), &mut Reference)
                .is_err()
        );
        assert!(exact(d.content(), &before_invalid));
        assert_eq!(d.revision(), revision);
    }
    d.apply("returned".into(), profile_edit(baseline), &mut Reference)
        .unwrap();
    assert_eq!(sorted_positions(d.content()), sorted_positions(&original));
    assert!(exact(
        &d.content().feature_stack.as_ref().unwrap().features[0].operation,
        &original.feature_stack.as_ref().unwrap().features[0].operation
    ));
    let encoded = d.to_json().unwrap();
    let mut loaded = PreciseDocumentV1::from_json(&encoded).unwrap();
    assert!(exact(loaded.content(), d.content()));
    loaded.undo().unwrap();
    assert_ne!(
        sorted_positions(loaded.content()),
        sorted_positions(&original)
    );
    loaded.redo().unwrap();
    assert_eq!(
        sorted_positions(loaded.content()),
        sorted_positions(&original)
    );
    loaded.undo().unwrap();
    loaded
        .apply(
            "new-branch".into(),
            profile_edit(profile_params(3.5, 0.2)),
            &mut Reference,
        )
        .unwrap();
    assert!(!loaded.can_redo());
    assert!(PreciseDocumentV1::from_json(&loaded.to_json().unwrap()).is_ok());
}
#[test]
fn precise_authored_profile_direct_modes_and_constructor_targets() {
    use mesh_model::ProfileStation;
    use precise::profile_solid::Params;
    for params in [
        profile_params(3., 0.1),
        Params::Stepped {
            stations: vec![
                ProfileStation {
                    height: 0.,
                    offset: 0.,
                },
                ProfileStation {
                    height: 3.,
                    offset: 0.1,
                },
            ],
        },
        Params::Hollow {
            wall: 0.4,
            floor: 0.2,
            stations: vec![
                ProfileStation {
                    height: 0.,
                    offset: 0.,
                },
                ProfileStation {
                    height: 3.,
                    offset: 0.1,
                },
            ],
        },
    ] {
        let mut d = empty_precise();
        let commands = vec![Command::PreciseProfileSolid {
            profile: authored_profile(),
            params,
            output_prefix: Some("body".into()),
        }];
        d.apply("construct".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert!(d.content().outputs.keys().all(|n| n.starts_with("body.")));
        assert!(
            d.content()
                .mesh
                .vertices
                .values()
                .any(|p| p[0] != f64::from(p[0] as f32))
        );
        assert!(
            d.apply("construct".into(), commands, &mut Reference)
                .unwrap()
                .replayed
        );
        let native = d.to_json().unwrap();
        assert!(native.contains("precise_profile_solids_v1"));
        assert!(PreciseDocumentV1::from_json(&native).is_ok());
        d.undo().unwrap();
        let native = d.to_json().unwrap();
        assert!(native.contains("precise_profile_solids_v1"));
        assert!(PreciseDocumentV1::from_json(&native).is_ok());
        d.apply(
            "other-branch".into(),
            vec![Command::SetSelection {
                name: "empty".into(),
                selection: Selection::default(),
            }],
            &mut Reference,
        )
        .unwrap();
        assert!(!d.can_redo());
        assert!(d.to_json().unwrap().contains("precise_profile_solids_v1"));
        assert!(PreciseDocumentV1::from_json(&d.to_json().unwrap()).is_ok());
    }
    let mut d = empty_precise();
    let mut commands = profile_define(profile_params(3., 0.1));
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    features[0].target = Some(named_target("fake", EntityKind::Face, 1));
    assert!(d.apply("fake".into(), commands, &mut Reference).is_err());
    let mut commands = define();
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    features[0].target = None;
    assert!(
        fixture()
            .apply("missing".into(), commands, &mut Reference)
            .is_err()
    );
    let bad = serde_json::json!({"command":"precise_profile_solid","profile":{"outer":[[0,0],[1,0],[0,1]],"unexpected":true},"params":{"kind":"draft","height":1,"top_offset":0}});
    assert!(serde_json::from_value::<Command>(bad).is_err());
}
#[test]
fn precise_authored_profile_native_forgery_and_historical_compatibility() {
    let mut d = empty_precise();
    let historical = d.to_json().unwrap();
    assert_eq!(
        PreciseDocumentV1::from_json(&historical)
            .unwrap()
            .to_json()
            .unwrap(),
        historical
    );
    d.apply(
        "define".into(),
        profile_define(profile_params(3., 0.1)),
        &mut Reference,
    )
    .unwrap();
    d.apply(
        "edit".into(),
        profile_edit(profile_params(4., 0.25)),
        &mut Reference,
    )
    .unwrap();
    let original: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    for mutation in 0..8 {
        let mut forged = original.clone();
        match mutation {
            0 => {
                forged["payload"]["required_capabilities"] =
                    serde_json::json!(["precise_feature_stack_v1"])
            }
            1 => forged["payload"]["required_capabilities"] = serde_json::json!(["unknown"]),
            2 => {
                forged["payload"]["content"]["feature_stack"]["features"][0]["operation"]["profile"]
                    ["outer"][0][0] = 0.5.into()
            }
            3 => {
                forged["payload"]["content"]["feature_stack"]["features"][0]["operation"]["params"]
                    ["height"] = 3.5.into()
            }
            4 => {
                forged["payload"]["requests"]["define"]["commands"][0]["action"]["features"][0]["operation"]
                    ["profile"]["outer"][0][0] = 0.5.into()
            }
            5 => {
                forged["payload"]["content"]["feature_stack"]["source"]["mesh"]["next_id"] =
                    99.into()
            }
            6 => forged["payload"]["requests"]["edit"]["plans"][0]["source"]["next_id"] = 1.into(),
            _ => {
                let anchors = forged["payload"]["requests"]["edit"]["plans"][0]["authored_anchors"]
                    .as_object_mut()
                    .unwrap();
                let anchor = anchors.values_mut().next().unwrap();
                anchor[0] = (anchor[0].as_f64().unwrap() + 0.1).into();
            }
        }
        rechecksum(&mut forged);
        assert!(
            PreciseDocumentV1::from_json(&forged.to_string()).is_err(),
            "mutation {mutation}"
        );
    }
    // Existing targeted stack wire objects retain the old required target object and checksum encoding.
    let mut old_stack = fixture();
    old_stack
        .apply("old-targeted".into(), define(), &mut Reference)
        .unwrap();
    let encoded = old_stack.to_json().unwrap();
    assert_eq!(
        PreciseDocumentV1::from_json(&encoded)
            .unwrap()
            .to_json()
            .unwrap(),
        encoded
    );
}

#[test]
fn precise_authored_profile_chains_count_checked_placement_and_failed_regeneration() {
    use mesh_model::ProfileStation;
    use precise::profile_solid::Params;
    let stations = vec![
        ProfileStation {
            height: 0.,
            offset: 0.,
        },
        ProfileStation {
            height: 3.,
            offset: 0.1,
        },
    ];
    let baseline = Params::Stepped {
        stations: stations.clone(),
    };
    let plan =
        precise::profile_solid::build(&PreciseMeshV1::default(), &authored_profile(), &baseline)
            .unwrap();
    let count = plan.output_roles["faces"].len();
    let mut commands = profile_define(baseline);
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    features.push(Feature {
        name: "placed".into(),
        target: Some(program::Target {
            source: program::Source::Output {
                step: "solid".into(),
                role: "faces".into(),
            },
            entity_kind: EntityKind::Face,
            min_count: count,
            max_count: count,
        }),
        operation: FeatureOperation::Place {
            params: precise::placement::Params {
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset: [0.123456789012345, -8.123456789012345, 1.],
            },
        },
    });
    let mut d = empty_precise();
    d.apply("chain".into(), commands, &mut Reference).unwrap();
    assert_eq!(d.content().outputs["placed.faces"].entities.len(), count);
    assert!(d.content().mesh.faces.values().all(|f| f.material == 3));
    let before = d.content().clone();
    let highwater = d.next_id();
    let mut bad_stations = stations.clone();
    bad_stations.insert(
        1,
        ProfileStation {
            height: 1.5,
            offset: 0.05,
        },
    );
    let error = d
        .apply(
            "new-topology".into(),
            profile_edit(Params::Stepped {
                stations: bad_stations,
            }),
            &mut Reference,
        )
        .unwrap_err();
    assert!(error.to_string().contains("cardinality"), "{error}");
    assert!(exact(d.content(), &before));
    assert!(d.next_id() > highwater);
    let mut changed_stations = stations;
    changed_stations[1] = ProfileStation {
        height: 4.,
        offset: 0.25,
    };
    d.apply(
        "same-topology".into(),
        profile_edit(Params::Stepped {
            stations: changed_stations,
        }),
        &mut Reference,
    )
    .unwrap();
    assert_ne!(sorted_positions(d.content()), sorted_positions(&before));
    assert!(PreciseDocumentV1::from_json(&d.to_json().unwrap()).is_ok());
}
#[test]
fn precise_authored_profile_reopens_retained_pre_constructor_source_checkpoint() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/precise-feature-stack/canopy/reference/source.precise.json");
    let historical = std::fs::read_to_string(path).unwrap();
    let document = PreciseDocumentV1::from_json(&historical).unwrap();
    let original: serde_json::Value = serde_json::from_str(&historical).unwrap();
    let roundtrip: serde_json::Value = serde_json::from_str(&document.to_json().unwrap()).unwrap();
    assert_eq!(roundtrip, original);
}

#[test]
fn precise_hollow_profile_full_station_wall_floor_edit_is_atomic_and_reversible() {
    use mesh_model::ProfileStation;
    use precise::profile_solid::Params;
    let baseline = Params::Hollow {
        wall: 0.4,
        floor: 0.2,
        stations: vec![
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 3.,
                offset: 0.1,
            },
        ],
    };
    let changed = Params::Hollow {
        wall: 0.5,
        floor: 0.3,
        stations: vec![
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 4.,
                offset: 0.25,
            },
        ],
    };
    let mut d = empty_precise();
    d.apply(
        "hollow".into(),
        profile_define(baseline.clone()),
        &mut Reference,
    )
    .unwrap();
    let original = d.content().clone();
    d.apply(
        "combined-edit".into(),
        profile_edit(changed.clone()),
        &mut Reference,
    )
    .unwrap();
    assert_ne!(sorted_positions(d.content()), sorted_positions(&original));
    let FeatureOperation::ProfileSolid { profile, params } =
        &d.content().feature_stack.as_ref().unwrap().features[0].operation
    else {
        unreachable!()
    };
    assert_eq!(profile, &authored_profile());
    assert_eq!(params, &changed);
    let edited = d.content().clone();
    let invalid = Params::Hollow {
        wall: 100.,
        floor: 0.3,
        stations: vec![
            ProfileStation {
                height: 0.,
                offset: 0.,
            },
            ProfileStation {
                height: 5.,
                offset: 0.3,
            },
        ],
    };
    assert!(
        d.apply(
            "invalid-combined".into(),
            profile_edit(invalid),
            &mut Reference
        )
        .is_err()
    );
    assert!(exact(d.content(), &edited));
    d.apply("returned".into(), profile_edit(baseline), &mut Reference)
        .unwrap();
    assert_eq!(sorted_positions(d.content()), sorted_positions(&original));
    assert!(PreciseDocumentV1::from_json(&d.to_json().unwrap()).is_ok());
}
