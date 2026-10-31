use super::*;
use crate::precise_features::{Action, Feature, FeatureOperation, ParameterEdit, Weights};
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
        detail_roles: false,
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

fn detail_profile() -> precise::solid_detail::Profile {
    precise::solid_detail::Profile {
        points: vec![
            [1.123456789012345, 1.234567890123456, 3.],
            [2.123456789012345, 1.234567890123456, 3.],
            [2.123456789012345, 2.234567890123456, 3.],
            [1.123456789012345, 2.234567890123456, 3.],
        ],
    }
}
fn detail_define(params: precise::solid_detail::Params) -> Vec<Command> {
    let mut profile = authored_profile();
    profile.holes.clear();
    profile.colors = Some(vec![[0.2, 0.4, 0.8, 1.]; 4]);
    let exit = matches!(params, precise::solid_detail::Params::Through { .. })
        .then(|| named_target("solid.bottom", EntityKind::Face, 2));
    vec![Command::PreciseFeatureStack {
        action: Action::Define {
            features: vec![
                Feature {
                    name: "solid".into(),
                    target: None,
                    operation: FeatureOperation::ProfileSolid {
                        profile,
                        params: profile_params(3., 0.),
                    },
                },
                Feature {
                    name: "detail".into(),
                    target: Some(named_target("solid.top", EntityKind::Face, 2)),
                    operation: FeatureOperation::SolidDetail {
                        profile: detail_profile(),
                        params,
                        exit,
                    },
                },
            ],
        },
    }]
}
fn detail_edit(params: precise::solid_detail::Params) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::EditSolidDetail {
            name: "detail".into(),
            params,
            profile: None,
        },
    }]
}
#[test]
fn precise_solid_detail_stack_parameter_edits_replay_and_native_recovery() {
    use precise::solid_detail::Params;
    for (baseline, changed) in [
        (
            Params::Pocket {
                depth: 0.5,
                chamfer: 0.05,
            },
            Params::Pocket {
                depth: 0.75,
                chamfer: 0.1,
            },
        ),
        (
            Params::Through { chamfer: 0.05 },
            Params::Through { chamfer: 0.1 },
        ),
        (
            Params::Pad {
                height: 0.5,
                chamfer: 0.05,
            },
            Params::Pad {
                height: 0.75,
                chamfer: 0.1,
            },
        ),
    ] {
        let mut d = empty_precise();
        let before = d.content().clone();
        let commands = detail_define(baseline.clone());
        let preview = d
            .prepare("define".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert!(exact(d.content(), &before));
        drop(preview);
        d.apply("define".into(), commands.clone(), &mut Reference)
            .unwrap();
        let original = d.content().clone();
        assert!(
            d.apply("define".into(), commands, &mut Reference)
                .unwrap()
                .replayed
        );
        for role in [
            "faces",
            "surface",
            "exit_surface",
            "walls",
            "floor",
            "top",
            "chamfer",
        ] {
            assert!(
                d.content().outputs.contains_key(&format!("detail.{role}")),
                "{role}"
            );
        }
        let receipt = d
            .apply(
                "changed".into(),
                detail_edit(changed.clone()),
                &mut Reference,
            )
            .unwrap();
        assert_eq!(
            receipt.provenance[2].program_step.as_deref(),
            Some("detail")
        );
        assert_ne!(sorted_positions(d.content()), sorted_positions(&original));
        assert_eq!(
            d.content().feature_stack.as_ref().unwrap().source,
            original.feature_stack.as_ref().unwrap().source
        );
        let FeatureOperation::SolidDetail {
            profile, params, ..
        } = &d.content().feature_stack.as_ref().unwrap().features[1].operation
        else {
            unreachable!()
        };
        assert_eq!(profile, &detail_profile());
        assert_eq!(params, &changed);
        let native = d.to_json().unwrap();
        assert!(native.contains("precise_solid_detailing_v1"));
        let mut reopened = PreciseDocumentV1::from_json(&native).unwrap();
        assert!(exact(reopened.content(), d.content()));
        reopened.undo().unwrap();
        assert_eq!(
            sorted_positions(reopened.content()),
            sorted_positions(&original)
        );
        reopened.redo().unwrap();
        assert!(exact(reopened.content(), d.content()));
        reopened.undo().unwrap();
        reopened
            .apply("branch".into(), detail_edit(changed), &mut Reference)
            .unwrap();
        assert!(!reopened.can_redo());
        assert!(PreciseDocumentV1::from_json(&reopened.to_json().unwrap()).is_ok());
        reopened
            .apply("baseline".into(), detail_edit(baseline), &mut Reference)
            .unwrap();
        assert_eq!(
            sorted_positions(reopened.content()),
            sorted_positions(&original)
        );
    }
}
#[test]
fn precise_solid_detail_stack_rejections_preserve_source_parameters_and_revision() {
    use precise::solid_detail::Params;
    let mut d = empty_precise();
    d.apply(
        "define".into(),
        detail_define(Params::Pocket {
            depth: 0.5,
            chamfer: 0.05,
        }),
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    for params in [
        Params::Pocket {
            depth: -0.5,
            chamfer: 0.05,
        },
        Params::Pocket {
            depth: 0.5,
            chamfer: 0.6,
        },
        Params::Pocket {
            depth: 4.,
            chamfer: 0.05,
        },
        Params::Pad {
            height: 0.5,
            chamfer: 0.05,
        },
        Params::Through { chamfer: 0.05 },
    ] {
        assert!(
            d.apply("invalid".into(), detail_edit(params), &mut Reference)
                .is_err()
        );
        assert!(exact(d.content(), &before));
        assert_eq!(d.revision(), revision);
    }
    for change in 0..6 {
        let mut fresh = empty_precise();
        let mut commands = detail_define(Params::Through { chamfer: 0.05 });
        let Command::PreciseFeatureStack {
            action: Action::Define { features },
        } = &mut commands[0]
        else {
            unreachable!()
        };
        if change == 0 {
            features[1].target.as_mut().unwrap().min_count = 3;
            features[1].target.as_mut().unwrap().max_count = 3;
        } else {
            let FeatureOperation::SolidDetail { exit, .. } = &mut features[1].operation else {
                unreachable!()
            };
            match change {
                1 => *exit = None,
                2 => *exit = Some(named_target("detail.floor", EntityKind::Face, 2)),
                3 => *exit = Some(named_target("solid.bottom", EntityKind::Face, 3)),
                4 => *exit = Some(named_target("solid.bottom", EntityKind::Vertex, 2)),
                _ => exit.as_mut().unwrap().max_count = 65,
            }
        }
        let source = fresh.content().clone();
        assert!(
            fresh
                .apply("invalid".into(), commands, &mut Reference)
                .is_err(),
            "change {change}"
        );
        assert!(exact(fresh.content(), &source));
    }
}
#[test]
fn precise_solid_detail_native_rejects_rechecksummed_forgery() {
    use precise::solid_detail::Params;
    let mut d = empty_precise();
    d.apply(
        "define".into(),
        detail_define(Params::Through { chamfer: 0.05 }),
        &mut Reference,
    )
    .unwrap();
    d.apply(
        "changed".into(),
        detail_edit(Params::Through { chamfer: 0.1 }),
        &mut Reference,
    )
    .unwrap();
    let native: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    for change in 0..7 {
        let mut value = native.clone();
        match change {
            0 => {
                value["payload"]["required_capabilities"] =
                    serde_json::json!(["precise_feature_stack_v1", "precise_profile_solids_v1"])
            }
            1 => value["payload"]["required_capabilities"] = serde_json::json!(["unknown"]),
            2 => {
                value["payload"]["content"]["feature_stack"]["features"][1]["operation"]["params"]
                    ["chamfer"] = 0.2.into()
            }
            3 => {
                value["payload"]["content"]["feature_stack"]["features"][1]["operation"]["profile"]
                    ["points"][0][0] = 1.5.into()
            }
            4 => {
                value["payload"]["content"]["feature_stack"]["features"][1]["operation"]["exit"]["source"]
                    ["name"] = "solid.top".into()
            }
            5 => {
                value["payload"]["requests"]["define"]["plans"][1]["positions"][0]["anchor"][0] =
                    99.into()
            }
            _ => {
                value["payload"]["requests"]["changed"]["commands"][0]["action"]["params"]["chamfer"] =
                    0.2.into()
            }
        }
        rechecksum(&mut value);
        assert!(
            PreciseDocumentV1::from_json(&value.to_string()).is_err(),
            "forgery {change}"
        );
    }
}

#[test]
fn precise_solid_detail_native_replay_requires_orientation_checks() {
    use precise::solid_detail::{Params, RimBoundary, RimChamferParams};
    for rim in [false, true] {
        let mut commands = detail_define(Params::Pocket {
            depth: 0.5,
            chamfer: 0.05,
        });
        if rim {
            let Command::PreciseFeatureStack {
                action: Action::Define { features },
            } = &mut commands[0]
            else {
                unreachable!()
            };
            features[1].operation = FeatureOperation::RimChamfer {
                params: RimChamferParams {
                    width: 0.1,
                    boundary: RimBoundary::Outer,
                },
            };
        }
        let mut d = empty_precise();
        d.apply("detail".into(), commands, &mut Reference).unwrap();
        let mut forged: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
        // Keep the history and request registry identical, so recovery must detect
        // the missing certificate by regenerating the retained operation plan.
        let checks = forged["payload"]["history"][0]["plans"][1]["geometry_checks"]
            .as_array_mut()
            .unwrap();
        assert!(
            checks
                .iter()
                .any(|check| check["kind"] == "solid_orientation")
        );
        checks.retain(|check| check["kind"] != "solid_orientation");
        forged["payload"]["requests"]["detail"] = forged["payload"]["history"][0].clone();
        rechecksum(&mut forged);
        let error = PreciseDocumentV1::from_json(&forged.to_string())
            .err()
            .expect("stripping an orientation certificate must reject");
        assert!(
            error.to_string().contains("command/recipe replay mismatch"),
            "{error}"
        );
    }
}

#[test]
fn precise_solid_detail_direct_through_exit_and_retained_branch_requirements() {
    use precise::solid_detail::Params;
    let mut d = empty_precise();
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = detail_define(Params::Through { chamfer: 0.05 }).remove(0)
    else {
        unreachable!()
    };
    let FeatureOperation::ProfileSolid { profile, params } = features[0].operation.clone() else {
        unreachable!()
    };
    d.apply(
        "constructor".into(),
        vec![Command::PreciseProfileSolid {
            profile,
            params,
            output_prefix: Some("solid".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    let old = d.to_json().unwrap();
    assert!(!old.contains("precise_solid_detailing_v1"));
    assert_eq!(
        PreciseDocumentV1::from_json(&old)
            .unwrap()
            .to_json()
            .unwrap(),
        old
    );
    let source = d.content().clone();
    let operation = SelectionOperation::PreciseSolidDetail {
        profile: detail_profile(),
        params: Params::Through { chamfer: 0.05 },
        exit: Some(named_target("solid.bottom", EntityKind::Face, 2)),
    };
    let command = Command::ApplyToTarget {
        target: named_target("solid.top", EntityKind::Face, 2),
        operation: operation.clone(),
        output_prefix: Some("detail".into()),
    };
    let mut missing = command.clone();
    let Command::ApplyToTarget {
        operation: SelectionOperation::PreciseSolidDetail { exit, .. },
        ..
    } = &mut missing
    else {
        unreachable!()
    };
    *exit = None;
    assert!(
        d.apply("missing".into(), vec![missing], &mut Reference)
            .is_err()
    );
    assert!(exact(d.content(), &source));
    let commands = vec![command];
    d.apply("through".into(), commands.clone(), &mut Reference)
        .unwrap();
    assert!(
        d.apply("through".into(), commands, &mut Reference)
            .unwrap()
            .replayed
    );
    let native = d.to_json().unwrap();
    assert!(native.contains("precise_solid_detailing_v1"));
    assert!(PreciseDocumentV1::from_json(&native).is_ok());
    d.undo().unwrap();
    d.apply(
        "branch".into(),
        vec![Command::SetSelection {
            name: "branch".into(),
            selection: Selection::default(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.can_redo());
    // Even after undo and branching, replayable requests retain their capability requirements.
    let native = d.to_json().unwrap();
    assert!(native.contains("precise_solid_detailing_v1"));
    assert!(PreciseDocumentV1::from_json(&native).is_ok());
}

#[test]
fn precise_solid_detail_explicit_footprint_edit_preserves_immutable_source_and_f64_intent() {
    use precise::solid_detail::Params;
    let mut d = empty_precise();
    let params = Params::Pocket {
        depth: 0.5,
        chamfer: 0.05,
    };
    d.apply(
        "define".into(),
        detail_define(params.clone()),
        &mut Reference,
    )
    .unwrap();
    let baseline = d.content().clone();
    let mut profile = detail_profile();
    for (index, point) in profile.points.iter_mut().enumerate() {
        point[0] += if index == 1 || index == 2 {
            0.375
        } else {
            0.125
        };
        point[1] += 0.123456789012345;
    }
    let edit = |profile| {
        vec![Command::PreciseFeatureStack {
            action: Action::EditSolidDetail {
                name: "detail".into(),
                params: params.clone(),
                profile: Some(profile),
            },
        }]
    };
    d.apply("footprint".into(), edit(profile.clone()), &mut Reference)
        .unwrap();
    let edited = d.content().clone();
    assert_ne!(sorted_positions(&edited), sorted_positions(&baseline));
    assert_eq!(
        edited.feature_stack.as_ref().unwrap().source,
        baseline.feature_stack.as_ref().unwrap().source
    );
    let FeatureOperation::SolidDetail {
        profile: retained, ..
    } = &edited.feature_stack.as_ref().unwrap().features[1].operation
    else {
        unreachable!()
    };
    assert!(exact(retained, &profile));
    assert!(
        profile
            .points
            .iter()
            .flatten()
            .any(|&v| v != f64::from(v as f32))
    );
    let mut wrong_count = profile.clone();
    wrong_count.points.pop();
    assert!(
        d.apply("wrong-count".into(), edit(wrong_count), &mut Reference)
            .is_err()
    );
    assert!(exact(d.content(), &edited));
    let mut outside = profile;
    outside.points[0][0] = -1.;
    assert!(
        d.apply("outside".into(), edit(outside), &mut Reference)
            .is_err()
    );
    assert!(exact(d.content(), &edited));
    let mut reopened = PreciseDocumentV1::from_json(&d.to_json().unwrap()).unwrap();
    assert!(exact(reopened.content(), &edited));
    reopened
        .apply("baseline".into(), edit(detail_profile()), &mut Reference)
        .unwrap();
    assert_eq!(
        sorted_positions(reopened.content()),
        sorted_positions(&baseline)
    );
}

#[test]
fn precise_rim_chamfer_stack_width_recovery_and_boundary_guard() {
    use precise::solid_detail::{Params, RimBoundary, RimChamferParams};
    let mut commands = detail_define(Params::Pocket {
        depth: 0.5,
        chamfer: 0.05,
    });
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    features[1].operation = FeatureOperation::RimChamfer {
        params: RimChamferParams {
            width: 0.1,
            boundary: RimBoundary::Outer,
        },
    };
    let mut d = empty_precise();
    d.apply("define".into(), commands, &mut Reference).unwrap();
    let baseline = d.content().clone();
    let edit = |width, boundary| {
        vec![Command::PreciseFeatureStack {
            action: Action::EditRimChamfer {
                name: "detail".into(),
                params: RimChamferParams { width, boundary },
            },
        }]
    };
    d.apply(
        "wider".into(),
        edit(0.2, RimBoundary::Outer),
        &mut Reference,
    )
    .unwrap();
    let changed = d.content().clone();
    assert_ne!(sorted_positions(&baseline), sorted_positions(&changed));
    assert_eq!(
        baseline.feature_stack.as_ref().unwrap().source,
        changed.feature_stack.as_ref().unwrap().source
    );
    assert!(!changed.outputs["detail.chamfer"].entities.is_empty());
    for (width, boundary) in [
        (0., RimBoundary::Outer),
        (4., RimBoundary::Outer),
        (0.2, RimBoundary::Inner),
    ] {
        assert!(
            d.apply("invalid".into(), edit(width, boundary), &mut Reference)
                .is_err()
        );
        assert!(exact(d.content(), &changed));
    }
    let mut reopened = PreciseDocumentV1::from_json(&d.to_json().unwrap()).unwrap();
    assert!(exact(reopened.content(), &changed));
    reopened.undo().unwrap();
    assert_eq!(
        sorted_positions(reopened.content()),
        sorted_positions(&baseline)
    );
    reopened.redo().unwrap();
    reopened
        .apply(
            "baseline".into(),
            edit(0.1, RimBoundary::Outer),
            &mut Reference,
        )
        .unwrap();
    assert_eq!(
        sorted_positions(reopened.content()),
        sorted_positions(&baseline)
    );
}

#[test]
fn precise_profile_detail_roles_opt_in_capability_and_legacy_encoding() {
    let mut d = empty_precise();
    let mut commands = profile_define(profile_params(3., 0.));
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    let FeatureOperation::ProfileSolid { profile, .. } = &mut features[0].operation else {
        unreachable!()
    };
    profile.detail_roles = true;
    d.apply("roles".into(), commands, &mut Reference).unwrap();
    assert!(
        d.content()
            .outputs
            .keys()
            .any(|name| name.contains("segment_"))
    );
    let native = d.to_json().unwrap();
    assert!(native.contains("precise_solid_detailing_v1"));
    assert!(PreciseDocumentV1::from_json(&native).is_ok());
    let mut forged: serde_json::Value = serde_json::from_str(&native).unwrap();
    forged["payload"]["required_capabilities"] =
        serde_json::json!(["precise_feature_stack_v1", "precise_profile_solids_v1"]);
    rechecksum(&mut forged);
    assert!(PreciseDocumentV1::from_json(&forged.to_string()).is_err());
    d.undo().unwrap();
    assert!(d.to_json().unwrap().contains("precise_solid_detailing_v1"));
    assert!(PreciseDocumentV1::from_json(&d.to_json().unwrap()).is_ok());
    let mut old = empty_precise();
    old.apply(
        "old".into(),
        profile_define(profile_params(3., 0.)),
        &mut Reference,
    )
    .unwrap();
    let native = old.to_json().unwrap();
    assert!(!native.contains("detail_roles"));
    assert!(!native.contains("precise_solid_detailing_v1"));
    assert!(
        !old.content()
            .outputs
            .keys()
            .any(|name| name.contains("segment_"))
    );
    assert_eq!(
        PreciseDocumentV1::from_json(&native)
            .unwrap()
            .to_json()
            .unwrap(),
        native
    );
}

#[test]
fn precise_profile_detail_roles_direct_constructor_retains_branch_capability() {
    let mut d = empty_precise();
    let mut profile = authored_profile();
    profile.detail_roles = true;
    d.apply(
        "constructor".into(),
        vec![Command::PreciseProfileSolid {
            profile,
            params: profile_params(3., 0.),
            output_prefix: Some("solid".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    let constructor = d.content().clone();
    d.undo().unwrap();
    d.apply(
        "branch".into(),
        vec![Command::SetSelection {
            name: "empty".into(),
            selection: Selection::default(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(d.content().mesh.faces.is_empty());
    let native = d.to_json().unwrap();
    assert!(native.contains("precise_solid_detailing_v1"));
    let mut reopened = PreciseDocumentV1::from_json(&native).unwrap();
    assert!(exact(d.content(), reopened.content()));
    // The abandoned constructor remains replayable with its original receipt
    // and role names, while replay leaves the current branch untouched.
    let mut replay_profile = authored_profile();
    replay_profile.detail_roles = true;
    assert!(
        reopened
            .apply(
                "constructor".into(),
                vec![Command::PreciseProfileSolid {
                    profile: replay_profile,
                    params: profile_params(3., 0.),
                    output_prefix: Some("solid".into()),
                }],
                &mut Reference,
            )
            .unwrap()
            .replayed
    );
    assert!(exact(d.content(), reopened.content()));
    assert!(
        constructor
            .outputs
            .keys()
            .any(|name| name.contains("segment_"))
    );
    let mut forged: serde_json::Value = serde_json::from_str(&native).unwrap();
    forged["payload"]["required_capabilities"] = serde_json::json!(["precise_profile_solids_v1"]);
    rechecksum(&mut forged);
    assert!(PreciseDocumentV1::from_json(&forged.to_string()).is_err());
}

fn coordinated_detail_define(height: f64, depth: f64, width: f64) -> Vec<Command> {
    use precise::solid_detail::{Params, RimBoundary, RimChamferParams};
    let mut commands = detail_define(Params::Pocket {
        depth,
        chamfer: 0.05,
    });
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    let FeatureOperation::ProfileSolid { params, .. } = &mut features[0].operation else {
        unreachable!()
    };
    *params = profile_params(height, 0.);
    let FeatureOperation::SolidDetail { profile, .. } = &mut features[1].operation else {
        unreachable!()
    };
    for point in &mut profile.points {
        point[2] = height;
    }
    features[1].target = Some(named_target("rim.surface", EntityKind::Face, 2));
    features.insert(
        1,
        Feature {
            name: "rim".into(),
            target: Some(named_target("solid.top", EntityKind::Face, 2)),
            operation: FeatureOperation::RimChamfer {
                params: RimChamferParams {
                    width,
                    boundary: RimBoundary::Outer,
                },
            },
        },
    );
    commands
}
fn coordinated_detail_edits(height: f64, depth: f64, width: f64) -> Vec<ParameterEdit> {
    use precise::solid_detail::{Params, RimBoundary, RimChamferParams};
    let mut profile = detail_profile();
    for point in &mut profile.points {
        point[2] = height;
    }
    vec![
        ParameterEdit::ProfileSolid {
            name: "solid".into(),
            params: profile_params(height, 0.),
        },
        ParameterEdit::RimChamfer {
            name: "rim".into(),
            params: RimChamferParams {
                width,
                boundary: RimBoundary::Outer,
            },
        },
        ParameterEdit::SolidDetail {
            name: "detail".into(),
            params: Params::Pocket {
                depth,
                chamfer: 0.05,
            },
            profile: Some(profile),
        },
    ]
}
fn batch_commands(edits: Vec<ParameterEdit>) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::EditBatch { edits },
    }]
}
#[test]
fn precise_feature_batch_coordinated_controls_regenerate_once_and_recover() {
    struct CountingReference(usize);
    impl PreciseExecutor for CountingReference {
        fn backend_name(&self) -> &str {
            "batch-test-reference"
        }
        fn execute_precise(
            &mut self,
            plan: &PreciseOperationPlanV1,
        ) -> std::result::Result<PreciseMeshV1, String> {
            self.0 += 1;
            precise::execute_reference(plan).map_err(|e| e.to_string())
        }
    }
    let mut d = empty_precise();
    d.apply(
        "define".into(),
        coordinated_detail_define(3., 0.5, 0.1),
        &mut Reference,
    )
    .unwrap();
    let baseline = d.content().clone();
    let old_native = d.to_json().unwrap();
    assert!(!old_native.contains("precise_feature_batch_edits_v1"));
    assert_eq!(
        PreciseDocumentV1::from_json(&old_native)
            .unwrap()
            .to_json()
            .unwrap(),
        old_native
    );
    // A changed constructor leaves the old world-space footprint on the wrong plane.
    assert!(
        d.apply(
            "intermediate".into(),
            profile_edit(profile_params(4.123456789012345, 0.)),
            &mut Reference
        )
        .is_err()
    );
    assert!(exact(d.content(), &baseline));
    let commands = batch_commands(coordinated_detail_edits(4.123456789012345, 0.75, 0.2));
    let mut executor = CountingReference(0);
    let preview = d
        .prepare("preview".into(), commands.clone(), &mut executor)
        .unwrap();
    assert_eq!(executor.0, 3);
    assert_eq!(preview.entry.plans.len(), 3);
    assert!(exact(d.content(), &baseline));
    drop(preview);
    assert_eq!(d.revision(), 1);
    let receipt = d
        .apply("batch".into(), commands.clone(), &mut executor)
        .unwrap();
    assert_eq!(executor.0, 6);
    assert_eq!(
        receipt
            .provenance
            .iter()
            .map(|p| p.program_step.as_deref())
            .collect::<Vec<_>>(),
        vec![Some("$base"), Some("solid"), Some("rim"), Some("detail")]
    );
    assert!(
        d.apply("batch".into(), commands, &mut executor)
            .unwrap()
            .replayed
    );
    assert_eq!(executor.0, 6);
    let changed = d.content().clone();
    assert_eq!(
        changed.feature_stack.as_ref().unwrap().source,
        baseline.feature_stack.as_ref().unwrap().source
    );
    let FeatureOperation::SolidDetail { profile, .. } =
        &changed.feature_stack.as_ref().unwrap().features[2].operation
    else {
        unreachable!()
    };
    assert_eq!(
        profile.points[0][2].to_bits(),
        4.123456789012345_f64.to_bits()
    );
    let mut fresh = empty_precise();
    fresh
        .apply(
            "fresh".into(),
            coordinated_detail_define(4.123456789012345, 0.75, 0.2),
            &mut Reference,
        )
        .unwrap();
    assert_eq!(
        sorted_positions(&changed),
        sorted_positions(fresh.content())
    );
    let native = d.to_json().unwrap();
    assert!(native.contains("precise_feature_batch_edits_v1"));
    let mut reopened = PreciseDocumentV1::from_json(&native).unwrap();
    assert_eq!(reopened.to_json().unwrap(), native);
    reopened.undo().unwrap();
    assert_eq!(
        sorted_positions(reopened.content()),
        sorted_positions(&baseline)
    );
    reopened.redo().unwrap();
    assert_eq!(
        sorted_positions(reopened.content()),
        sorted_positions(&changed)
    );
    reopened
        .apply(
            "return".into(),
            batch_commands(coordinated_detail_edits(3., 0.5, 0.1)),
            &mut Reference,
        )
        .unwrap();
    assert_eq!(
        sorted_positions(reopened.content()),
        sorted_positions(&baseline)
    );
    assert!(PreciseDocumentV1::from_json(&reopened.to_json().unwrap()).is_ok());
}
#[test]
fn precise_feature_batch_bounds_types_and_invalid_last_update_are_atomic() {
    use precise::solid_detail::{RimBoundary, RimChamferParams};
    let mut d = empty_precise();
    d.apply(
        "define".into(),
        coordinated_detail_define(3., 0.5, 0.1),
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let valid = coordinated_detail_edits(4., 0.75, 0.2);
    let mut invalid_last = valid.clone();
    invalid_last.push(ParameterEdit::Place {
        name: "missing".into(),
        params: precise::placement::Params {
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0.; 3],
        },
    });
    let mut wrong_boundary = valid.clone();
    wrong_boundary[1] = ParameterEdit::RimChamfer {
        name: "rim".into(),
        params: RimChamferParams {
            width: 0.2,
            boundary: RimBoundary::Inner,
        },
    };
    let mut wrong_kind = valid.clone();
    wrong_kind[2] = ParameterEdit::SolidDetail {
        name: "detail".into(),
        params: precise::solid_detail::Params::Pad {
            height: 0.75,
            chamfer: 0.05,
        },
        profile: None,
    };
    let mut wrong_corners = valid.clone();
    let ParameterEdit::SolidDetail {
        profile: Some(profile),
        ..
    } = &mut wrong_corners[2]
    else {
        unreachable!()
    };
    profile.points.pop();
    let mut invalid_geometry = valid.clone();
    let ParameterEdit::SolidDetail { params, .. } = &mut invalid_geometry[2] else {
        unreachable!()
    };
    *params = precise::solid_detail::Params::Pocket {
        depth: 8.,
        chamfer: 0.05,
    };
    for edits in [
        vec![],
        vec![valid[0].clone(), valid[0].clone()],
        vec![valid[0].clone(); 33],
        invalid_last,
        wrong_boundary,
        wrong_kind,
        wrong_corners,
        invalid_geometry,
    ] {
        assert!(
            d.apply("invalid".into(), batch_commands(edits), &mut Reference)
                .is_err()
        );
        assert!(exact(d.content(), &before));
        assert_eq!(d.revision(), revision);
    }
    for edit in [
        serde_json::json!({"action":"define","features":[]}),
        serde_json::json!({"action":"edit_batch","edits":[]}),
    ] {
        assert!(
            serde_json::from_value::<Action>(
                serde_json::json!({"action":"edit_batch","edits":[edit]})
            )
            .is_err()
        );
    }
}
#[test]
fn precise_feature_batch_retained_capability_and_rechecksummed_replay_guard() {
    let mut d = empty_precise();
    d.apply(
        "define".into(),
        coordinated_detail_define(3., 0.5, 0.1),
        &mut Reference,
    )
    .unwrap();
    let commands = batch_commands(coordinated_detail_edits(4., 0.75, 0.2));
    d.apply("batch".into(), commands.clone(), &mut Reference)
        .unwrap();
    let native: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    for remove_capability in [true, false] {
        let mut forged = native.clone();
        if remove_capability {
            forged["payload"]["required_capabilities"]
                .as_array_mut()
                .unwrap()
                .retain(|capability| capability != "precise_feature_batch_edits_v1");
        } else {
            forged["payload"]["history"][1]["commands"][0]["action"]["edits"][0]["params"]["height"] =
                5.into();
            forged["payload"]["requests"]["batch"] = forged["payload"]["history"][1].clone();
        }
        rechecksum(&mut forged);
        assert!(PreciseDocumentV1::from_json(&forged.to_string()).is_err());
    }
    d.undo().unwrap();
    d.apply(
        "branch".into(),
        detail_edit(precise::solid_detail::Params::Pocket {
            depth: 0.6,
            chamfer: 0.05,
        }),
        &mut Reference,
    )
    .unwrap();
    assert!(!d.can_redo());
    let reopened = PreciseDocumentV1::from_json(&d.to_json().unwrap()).unwrap();
    assert!(
        reopened
            .lookup_receipt("batch", &commands)
            .unwrap()
            .is_some()
    );
    assert!(exact(d.content(), reopened.content()));
    assert!(
        d.to_json()
            .unwrap()
            .contains("precise_feature_batch_edits_v1")
    );
}

#[test]
fn precise_feature_batch_shell_and_place_preserve_frozen_domains_and_single_edit_wire() {
    let mut d = fixture();
    d.apply("define".into(), define(), &mut Reference).unwrap();
    let original = d.content().clone();
    let placement = precise::placement::Params {
        matrix: [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
        offset: [17.123456789012345, 0., 4.],
    };
    let mut edits = coordinated_detail_edits(4.123456789012345, 0.75, 0.2);
    edits.extend([
        ParameterEdit::Shell {
            name: "shell".into(),
            thickness: Some(0.2),
            weights: Some(vec![1.; 4]),
        },
        ParameterEdit::Place {
            name: "placed".into(),
            params: placement.clone(),
        },
    ]);
    // Every typed batch update preserves the established individual-action wire shape.
    for edit in &edits {
        let bytes = serde_json::to_string(edit).unwrap();
        let single: Action = serde_json::from_str(&bytes).unwrap();
        assert_eq!(serde_json::to_string(&single).unwrap(), bytes);
        assert_eq!(
            serde_json::from_str::<ParameterEdit>(&bytes).unwrap(),
            *edit
        );
    }
    let receipt = d
        .apply(
            "batch".into(),
            batch_commands(edits.split_off(3)),
            &mut Reference,
        )
        .unwrap();
    assert_eq!(receipt.provenance.len(), 3);
    let stack = d.content().feature_stack.as_ref().unwrap();
    assert_eq!(
        stack.source,
        original.feature_stack.as_ref().unwrap().source
    );
    assert_eq!(
        stack.frozen_weight_domains,
        original
            .feature_stack
            .as_ref()
            .unwrap()
            .frozen_weight_domains
    );
    let FeatureOperation::QuadShell {
        thickness,
        weights: Some(weights),
        ..
    } = &stack.features[0].operation
    else {
        unreachable!()
    };
    assert_eq!(*thickness, 0.2);
    assert_eq!(weights.values, vec![1.; 4]);
    let FeatureOperation::Place { params } = &stack.features[1].operation else {
        unreachable!()
    };
    assert!(exact(params, &placement));
    assert_ne!(sorted_positions(d.content()), sorted_positions(&original));
    assert!(PreciseDocumentV1::from_json(&d.to_json().unwrap()).is_ok());
}

fn rounded_profile() -> precise::rounded_detail::Profile {
    precise::rounded_detail::Profile {
        points: vec![
            [1.123456789012345, 1.234567890123456, 3.],
            [3.123456789012345, 1.234567890123456, 3.],
            [3.123456789012345, 2.234567890123456, 3.],
            [1.123456789012345, 2.234567890123456, 3.],
        ],
        corner_radius: 0.25,
        corner_segments: 3,
    }
}
fn rounded_define(params: precise::rounded_detail::Params) -> Vec<Command> {
    let mut commands = detail_define(precise::solid_detail::Params::Pocket {
        depth: 0.5,
        chamfer: 0.,
    });
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    let exit = matches!(params, precise::rounded_detail::Params::Through { .. })
        .then(|| named_target("solid.bottom", EntityKind::Face, 2));
    features[1].operation = FeatureOperation::RoundedSolidDetail {
        profile: rounded_profile(),
        params,
        exit,
    };
    commands
}
fn rounded_params(depth: f64, segments: u32) -> precise::rounded_detail::Params {
    precise::rounded_detail::Params::Pocket {
        depth,
        rim_radius: 0.1,
        base_radius: 0.1,
        segments,
    }
}
fn rounded_edit(
    params: precise::rounded_detail::Params,
    profile: Option<precise::rounded_detail::Profile>,
) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::EditRoundedSolidDetail {
            name: "detail".into(),
            params,
            profile,
        },
    }]
}
#[test]
fn precise_rounded_detail_stack_edits_sampling_replay_and_native_recovery() {
    use precise::rounded_detail::Params;
    for (baseline, changed) in [
        (rounded_params(0.6, 3), rounded_params(0.8, 4)),
        (
            Params::Pad {
                height: 0.6,
                rim_radius: 0.1,
                base_radius: 0.1,
                segments: 3,
            },
            Params::Pad {
                height: 0.8,
                rim_radius: 0.1,
                base_radius: 0.1,
                segments: 4,
            },
        ),
        (
            Params::Through {
                rim_radius: 0.1,
                segments: 3,
            },
            Params::Through {
                rim_radius: 0.15,
                segments: 4,
            },
        ),
    ] {
        let mut d = empty_precise();
        let commands = rounded_define(baseline.clone());
        let source = d.content().clone();
        let preview = d
            .prepare("define".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert!(exact(d.content(), &source));
        drop(preview);
        d.apply("define".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert!(
            d.apply("define".into(), commands, &mut Reference)
                .unwrap()
                .replayed
        );
        let original = d.content().clone();
        for role in [
            "faces",
            "surface",
            "exit_surface",
            "walls",
            "floor",
            "top",
            "fillet",
            "rim_fillet",
            "base_fillet",
            "corner_patch",
        ] {
            assert!(
                d.content().outputs.contains_key(&format!("detail.{role}")),
                "{role}"
            );
        }
        let mut profile = rounded_profile();
        profile.corner_radius = 0.3;
        profile.corner_segments = 4;
        let commands = rounded_edit(changed.clone(), Some(profile.clone()));
        d.apply("edit".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert!(
            d.apply("edit".into(), commands, &mut Reference)
                .unwrap()
                .replayed
        );
        assert_ne!(sorted_positions(d.content()), sorted_positions(&original));
        assert_ne!(
            d.content().mesh.vertices.len(),
            original.mesh.vertices.len()
        );
        let stack = d.content().feature_stack.as_ref().unwrap();
        assert_eq!(
            stack.source,
            original.feature_stack.as_ref().unwrap().source
        );
        let FeatureOperation::RoundedSolidDetail {
            profile: actual,
            params,
            ..
        } = &stack.features[1].operation
        else {
            unreachable!()
        };
        assert_eq!(actual, &profile);
        assert_eq!(params, &changed);
        let native = d.to_json().unwrap();
        assert!(native.contains("precise_rounded_solid_detailing_v1"));
        let mut reopened = PreciseDocumentV1::from_json(&native).unwrap();
        assert_eq!(reopened.to_json().unwrap(), native);
        reopened.undo().unwrap();
        assert_eq!(
            sorted_positions(reopened.content()),
            sorted_positions(&original)
        );
        reopened.redo().unwrap();
        assert!(exact(reopened.content(), d.content()));
        reopened
            .apply(
                "baseline".into(),
                rounded_edit(baseline, Some(rounded_profile())),
                &mut Reference,
            )
            .unwrap();
        assert_eq!(
            sorted_positions(reopened.content()),
            sorted_positions(&original)
        );
    }
}
#[test]
fn precise_rounded_detail_atomic_batch_guards_and_native_forgery() {
    let mut d = empty_precise();
    d.apply(
        "define".into(),
        rounded_define(rounded_params(0.6, 3)),
        &mut Reference,
    )
    .unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let mut malformed_profile = rounded_profile();
    malformed_profile.points.pop();
    for commands in [
        rounded_edit(
            precise::rounded_detail::Params::Pad {
                height: 0.6,
                rim_radius: 0.1,
                base_radius: 0.1,
                segments: 3,
            },
            None,
        ),
        rounded_edit(rounded_params(0.6, 3), Some(malformed_profile)),
        rounded_edit(rounded_params(-0.6, 3), None),
        rounded_edit(rounded_params(0.6, 17), None),
        batch_commands(vec![
            ParameterEdit::ProfileSolid {
                name: "solid".into(),
                params: profile_params(4., 0.),
            },
            ParameterEdit::RoundedSolidDetail {
                name: "detail".into(),
                params: rounded_params(-0.8, 4),
                profile: None,
            },
        ]),
    ] {
        assert!(d.apply("invalid".into(), commands, &mut Reference).is_err());
        assert!(exact(d.content(), &before));
        assert_eq!(d.revision(), revision);
    }
    let mut profile = rounded_profile();
    profile.points.iter_mut().for_each(|p| p[2] = 4.);
    d.apply(
        "batch".into(),
        batch_commands(vec![
            ParameterEdit::ProfileSolid {
                name: "solid".into(),
                params: profile_params(4., 0.),
            },
            ParameterEdit::RoundedSolidDetail {
                name: "detail".into(),
                params: rounded_params(0.8, 4),
                profile: Some(profile),
            },
        ]),
        &mut Reference,
    )
    .unwrap();
    let native: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    for change in 0..6 {
        let mut value = native.clone();
        match change {
            0 => value["payload"]["required_capabilities"]
                .as_array_mut()
                .unwrap()
                .retain(|v| v != "precise_rounded_solid_detailing_v1"),
            1 => value["payload"]["required_capabilities"]
                .as_array_mut()
                .unwrap()
                .push("unknown".into()),
            2 => {
                value["payload"]["content"]["feature_stack"]["features"][1]["operation"]["profile"]
                    ["corner_radius"] = 0.4.into()
            }
            3 => {
                value["payload"]["content"]["feature_stack"]["features"][1]["target"]["source"]["name"] =
                    "solid.bottom".into()
            }
            4 => {
                value["payload"]["requests"]["batch"]["commands"][0]["action"]["edits"][1]["params"]
                    ["segments"] = 5.into()
            }
            _ => {
                value["payload"]["requests"]["define"]["plans"][1]["positions"][0]["anchor"][0] =
                    99.into()
            }
        }
        rechecksum(&mut value);
        assert!(
            PreciseDocumentV1::from_json(&value.to_string()).is_err(),
            "forgery {change}"
        );
    }
}
#[test]
fn precise_rounded_direct_retained_branch_capability_and_historical_bytes() {
    let mut d = empty_precise();
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = rounded_define(rounded_params(0.6, 3)).remove(0)
    else {
        unreachable!()
    };
    let FeatureOperation::ProfileSolid { profile, params } = features[0].operation.clone() else {
        unreachable!()
    };
    d.apply(
        "source".into(),
        vec![Command::PreciseProfileSolid {
            profile,
            params,
            output_prefix: Some("solid".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    let old = d.to_json().unwrap();
    assert!(!old.contains("precise_rounded_solid_detailing_v1"));
    assert_eq!(
        PreciseDocumentV1::from_json(&old)
            .unwrap()
            .to_json()
            .unwrap(),
        old
    );
    d.apply(
        "detail".into(),
        vec![Command::ApplyToTarget {
            target: named_target("solid.top", EntityKind::Face, 2),
            operation: SelectionOperation::PreciseRoundedSolidDetail {
                profile: rounded_profile(),
                params: rounded_params(0.6, 3),
                exit: None,
            },
            output_prefix: Some("detail".into()),
        }],
        &mut Reference,
    )
    .unwrap();
    d.undo().unwrap();
    d.apply(
        "branch".into(),
        vec![Command::SetSelection {
            name: "branch".into(),
            selection: Selection::default(),
        }],
        &mut Reference,
    )
    .unwrap();
    assert!(!d.can_redo());
    let native = d.to_json().unwrap();
    assert!(native.contains("precise_rounded_solid_detailing_v1"));
    assert_eq!(
        PreciseDocumentV1::from_json(&native)
            .unwrap()
            .to_json()
            .unwrap(),
        native
    );
    let mut value: serde_json::Value = serde_json::from_str(&native).unwrap();
    value["payload"]["required_capabilities"]
        .as_array_mut()
        .unwrap()
        .retain(|v| v != "precise_rounded_solid_detailing_v1");
    rechecksum(&mut value);
    assert!(PreciseDocumentV1::from_json(&value.to_string()).is_err());
}
#[test]
fn precise_rim_fillet_stack_edits_boundary_guard_and_native_recovery() {
    use precise::rounded_detail::RimFilletParams;
    use precise::solid_detail::RimBoundary;
    let mut commands = rounded_define(rounded_params(0.6, 3));
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    features[1].operation = FeatureOperation::RimFillet {
        params: RimFilletParams {
            radius: 0.1,
            segments: 3,
            boundary: RimBoundary::Outer,
        },
    };
    let mut d = empty_precise();
    d.apply("define".into(), commands, &mut Reference).unwrap();
    let original = d.content().clone();
    let edits = |boundary| {
        batch_commands(vec![ParameterEdit::RimFillet {
            name: "detail".into(),
            params: RimFilletParams {
                radius: 0.2,
                segments: 4,
                boundary,
            },
        }])
    };
    assert!(
        d.apply("invalid".into(), edits(RimBoundary::Inner), &mut Reference)
            .is_err()
    );
    assert!(exact(d.content(), &original));
    d.apply("edit".into(), edits(RimBoundary::Outer), &mut Reference)
        .unwrap();
    assert_ne!(sorted_positions(d.content()), sorted_positions(&original));
    let native = d.to_json().unwrap();
    let mut reopened = PreciseDocumentV1::from_json(&native).unwrap();
    assert_eq!(reopened.to_json().unwrap(), native);
    reopened.undo().unwrap();
    assert_eq!(
        sorted_positions(reopened.content()),
        sorted_positions(&original)
    );
    reopened.redo().unwrap();
    assert!(exact(reopened.content(), d.content()));
}

#[test]
fn precise_rounded_sampling_edits_recheck_downstream_count_and_publish_nothing() {
    let mut probe = empty_precise();
    let mut commands = rounded_define(rounded_params(0.6, 3));
    probe
        .apply("probe".into(), commands.clone(), &mut Reference)
        .unwrap();
    let count = probe.content().mesh.faces.len();
    let old_count = probe.content().outputs["solid.faces"].entities.len();
    let new_count = probe.content().outputs["detail.faces"].entities.len();
    let Command::PreciseFeatureStack {
        action: Action::Define { features },
    } = &mut commands[0]
    else {
        unreachable!()
    };
    features.push(Feature {
        name: "placed".into(),
        target: Some(program::Target {
            source: program::Source::Union {
                targets: vec![
                    named_target("solid.faces", EntityKind::Face, old_count),
                    named_target("detail.faces", EntityKind::Face, new_count),
                ],
            },
            entity_kind: EntityKind::Face,
            min_count: count,
            max_count: count,
        }),
        operation: FeatureOperation::Place {
            params: precise::placement::Params {
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset: [0., 0., 0.],
            },
        },
    });
    let mut d = empty_precise();
    d.apply("define".into(), commands, &mut Reference).unwrap();
    let before = d.content().clone();
    let revision = d.revision();
    let error = d
        .apply(
            "sampling".into(),
            rounded_edit(rounded_params(0.6, 4), None),
            &mut Reference,
        )
        .unwrap_err();
    assert!(error.to_string().contains("cardinality"), "{error}");
    assert!(exact(d.content(), &before));
    assert_eq!(d.revision(), revision);
}

fn constructor_operations() -> Vec<FeatureOperation> {
    use precise::constructors::*;
    vec![
        FeatureOperation::Revolve {
            source: RevolveSource {
                points: vec![
                    [1.123456789012345, 0.],
                    [2.123456789012345, 0.],
                    [2.123456789012345, 2.],
                    [1.123456789012345, 2.],
                ],
                material: 7,
                shading: Default::default(),
                colors: Some(vec![[0.2, 0.4, 0.8, 1.]; 4]),
                uv1: true,
            },
            params: RevolveParams {
                angle_degrees: 360.,
                segments: 16,
            },
        },
        FeatureOperation::ProfileSweep {
            source: authored_profile(),
            params: SweepParams {
                path: vec![[0.; 3], [0., 0., 3.123456789012345]],
                up: [0., 1., 0.],
                cap_ends: true,
            },
        },
        FeatureOperation::Loft {
            source: LoftSource {
                sections: vec![authored_profile(); 3],
            },
            params: LoftParams {
                heights: vec![0., 2.123456789012345, 4.123456789012345],
                cap_ends: true,
            },
        },
        FeatureOperation::OpenSweep {
            source: OpenSweepSource {
                points: vec![[-1.123456789012345, 0.], [0., 1.], [1.123456789012345, 0.]],
                material: 9,
                shading: Default::default(),
                colors: Some(vec![[0.3, 0.5, 0.7, 1.]; 3]),
                uv1: true,
            },
            params: OpenSweepParams {
                path: vec![[0.; 3], [0., 0., 3.123456789012345]],
                up: [0., 1., 0.],
            },
        },
    ]
}
fn constructor_edit(operation: &FeatureOperation, invalid: bool) -> Action {
    match operation {
        FeatureOperation::Revolve { params, .. } => {
            let mut params = params.clone();
            params.angle_degrees = if invalid { 0. } else { 270. };
            Action::EditRevolve {
                name: "body".into(),
                params,
            }
        }
        FeatureOperation::ProfileSweep { params, .. } => {
            let mut params = params.clone();
            params.path[1][2] = if invalid { 0. } else { 4.234567890123456 };
            Action::EditProfileSweep {
                name: "body".into(),
                params,
            }
        }
        FeatureOperation::Loft { params, .. } => {
            let mut params = params.clone();
            params.heights[1] = if invalid { 0. } else { 2.234567890123456 };
            Action::EditLoft {
                name: "body".into(),
                params,
            }
        }
        FeatureOperation::OpenSweep { params, .. } => {
            let mut params = params.clone();
            params.path[1][2] = if invalid { 0. } else { 4.234567890123456 };
            Action::EditOpenSweep {
                name: "body".into(),
                params,
            }
        }
        _ => unreachable!(),
    }
}
fn constructor_definition(operation: FeatureOperation) -> Vec<Command> {
    vec![Command::PreciseFeatureStack {
        action: Action::Define {
            features: vec![Feature {
                name: "body".into(),
                target: None,
                operation,
            }],
        },
    }]
}
#[test]
fn precise_constructors_direct_replay_stack_edits_and_recovery() {
    for operation in constructor_operations() {
        // Use the same stack expansion as direct clients, including named roles.
        let mut stack_doc = empty_precise();
        stack_doc
            .apply(
                "define".into(),
                constructor_definition(operation.clone()),
                &mut Reference,
            )
            .unwrap();
        let stack = stack_doc.content().feature_stack.as_ref().unwrap().clone();
        let commands = stack.commands();
        let mut direct = empty_precise();
        direct
            .apply("direct".into(), commands.clone(), &mut Reference)
            .unwrap();
        assert_eq!(
            sorted_positions(direct.content()),
            sorted_positions(stack_doc.content())
        );
        assert!(!direct.content().outputs["body.faces"].entities.is_empty());
        assert!(
            direct
                .apply("direct".into(), commands.clone(), &mut Reference)
                .unwrap()
                .replayed
        );
        assert!(
            stack_doc
                .apply("live-direct".into(), commands.clone(), &mut Reference)
                .is_err()
        );
        let original = stack_doc.content().clone();
        let changed = vec![Command::PreciseFeatureStack {
            action: constructor_edit(&operation, false),
        }];
        let candidate = stack_doc
            .prepare("preview".into(), changed.clone(), &mut Reference)
            .unwrap();
        assert!(exact(stack_doc.content(), &original));
        drop(candidate);
        stack_doc
            .apply("edit".into(), changed, &mut Reference)
            .unwrap();
        assert_ne!(
            sorted_positions(stack_doc.content()),
            sorted_positions(&original)
        );
        let current = stack_doc.content().clone();
        let revision = stack_doc.revision();
        assert!(
            stack_doc
                .apply(
                    "invalid".into(),
                    vec![Command::PreciseFeatureStack {
                        action: constructor_edit(&operation, true)
                    }],
                    &mut Reference
                )
                .is_err()
        );
        assert_eq!(stack_doc.revision(), revision);
        assert!(exact(stack_doc.content(), &current));
        assert!(
            stack_doc
                .apply(
                    "wrong-kind".into(),
                    vec![Command::PreciseFeatureStack {
                        action: Action::EditProfileSolid {
                            name: "body".into(),
                            params: profile_params(3., 0.)
                        }
                    }],
                    &mut Reference
                )
                .is_err()
        );
        assert!(exact(stack_doc.content(), &current));
        let native = stack_doc.to_json().unwrap();
        assert!(native.contains("precise_constructors_v1"));
        let mut loaded = PreciseDocumentV1::from_json(&native).unwrap();
        loaded.undo().unwrap();
        assert_eq!(
            sorted_positions(loaded.content()),
            sorted_positions(&original)
        );
        loaded.redo().unwrap();
        assert_eq!(
            sorted_positions(loaded.content()),
            sorted_positions(&current)
        );
        direct.undo().unwrap();
        direct
            .apply(
                "branch".into(),
                vec![Command::SetSelection {
                    name: "empty".into(),
                    selection: Selection::default(),
                }],
                &mut Reference,
            )
            .unwrap();
        let branched = direct.to_json().unwrap();
        assert!(branched.contains("precise_constructors_v1"));
        assert!(PreciseDocumentV1::from_json(&branched).is_ok());
        let mut ordinary = Document::new(PolyMesh::default()).unwrap();
        assert!(
            ordinary
                .apply_commands("ordinary", commands, &mut crate::MetadataExecutor)
                .is_err()
        );
    }
}
#[test]
fn precise_constructors_native_rejects_forged_source_parameters_and_requirements() {
    for operation in constructor_operations() {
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
            constructor_definition(operation),
            &mut Reference,
        )
        .unwrap();
        let original: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
        for mutation in 0..4 {
            let mut forged = original.clone();
            let op = &mut forged["payload"]["content"]["feature_stack"]["features"][0]["operation"];
            match mutation {
                0 => {
                    forged["payload"]["required_capabilities"] =
                        serde_json::json!(["precise_feature_stack_v1"])
                }
                1 => forged["payload"]["required_capabilities"] = serde_json::json!(["unknown"]),
                2 => {
                    let source = &mut op["source"];
                    if source.get("points").is_some() {
                        source["points"][0][0] = 0.5.into();
                    } else if source.get("outer").is_some() {
                        source["outer"][0][0] = 0.5.into();
                    } else {
                        source["sections"][0]["outer"][0][0] = 0.5.into();
                    }
                }
                _ => {
                    let params = &mut op["params"];
                    if params.get("angle_degrees").is_some() {
                        params["angle_degrees"] = 180.into();
                    } else if params.get("path").is_some() {
                        params["path"][1][2] = 5.into();
                    } else {
                        params["heights"][1] = 1.into();
                    }
                }
            }
            rechecksum(&mut forged);
            assert!(
                PreciseDocumentV1::from_json(&forged.to_string()).is_err(),
                "mutation {mutation}"
            );
        }
    }
}

#[test]
fn precise_constructor_batch_edits_and_frozen_domains_are_atomic() {
    for operation in constructor_operations() {
        let mut d = empty_precise();
        d.apply(
            "define".into(),
            constructor_definition(operation.clone()),
            &mut Reference,
        )
        .unwrap();
        let action = constructor_edit(&operation, false);
        let typed: ParameterEdit =
            serde_json::from_value(serde_json::to_value(&action).unwrap()).unwrap();
        d.apply(
            "batch".into(),
            vec![Command::PreciseFeatureStack {
                action: Action::EditBatch {
                    edits: vec![typed.clone()],
                },
            }],
            &mut Reference,
        )
        .unwrap();
        assert!(
            d.to_json()
                .unwrap()
                .contains("precise_feature_batch_edits_v1")
        );
        let original = d.content().clone();
        assert!(
            d.apply(
                "duplicate".into(),
                vec![Command::PreciseFeatureStack {
                    action: Action::EditBatch {
                        edits: vec![typed.clone(), typed]
                    }
                }],
                &mut Reference
            )
            .is_err()
        );
        assert!(exact(d.content(), &original));
        let mut bad = serde_json::to_value(&action).unwrap();
        if let Some(path) = bad["params"].get_mut("path") {
            path.as_array_mut()
                .unwrap()
                .push(serde_json::json!([0., 0., 7.]));
        } else if let Some(heights) = bad["params"].get_mut("heights") {
            heights.as_array_mut().unwrap().push(serde_json::json!(7.));
        } else {
            continue; // Revolve sampling count is editable, with geometry budgets enforced by its planner.
        }
        let action = serde_json::from_value(bad).unwrap();
        assert!(
            d.apply(
                "changed-domain".into(),
                vec![Command::PreciseFeatureStack { action }],
                &mut Reference
            )
            .is_err()
        );
        assert!(exact(d.content(), &original));
        assert!(PreciseDocumentV1::from_json(&d.to_json().unwrap()).is_ok());
    }
}
