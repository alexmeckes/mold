use mesh_model::{assembly::*, game, subassemblies, *};
use std::collections::BTreeMap;

fn base() -> Output {
    let mesh = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid {
                    size: [2.; 2],
                    divisions: [1; 2],
                },
                origin: [0.; 3],
                material: 7,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    resolve_parts(
        BTreeMap::from([(
            "panel".into(),
            ResolvedPart {
                mesh,
                pivot: [1., 2., 3.],
                sockets: BTreeMap::from([("attach".into(), Frame::default())]),
            },
        )]),
        &instances(Frame::default()),
    )
    .unwrap()
}

fn instances(frame: Frame) -> Vec<Instance> {
    vec![
        Instance {
            name: "first".into(),
            part: "panel".into(),
            placement: Placement::Frame { frame },
        },
        Instance {
            name: "second".into(),
            part: "panel".into(),
            placement: Placement::Snap {
                target_instance: "first".into(),
                target_socket: "attach".into(),
                source_socket: "attach".into(),
            },
        },
        Instance {
            name: "third".into(),
            part: "panel".into(),
            placement: Placement::Snap {
                target_instance: "second".into(),
                target_socket: "attach".into(),
                source_socket: "attach".into(),
            },
        },
    ]
}

fn sockets(output: &Output) -> BTreeMap<String, BTreeMap<String, Frame>> {
    output
        .parts
        .iter()
        .map(|(name, part)| (name.clone(), part.sockets.clone()))
        .collect()
}

fn bytes(output: &impl serde::Serialize) -> Vec<u8> {
    serde_json::to_vec(output).unwrap()
}

fn ordinary(
    source: &Output,
    sockets: BTreeMap<String, BTreeMap<String, Frame>>,
    instances: &[Instance],
) -> Result<Output, ModelError> {
    let mut parts = source.parts.clone();
    for (name, sockets) in sockets {
        parts.get_mut(&name).unwrap().sockets = sockets;
    }
    resolve_parts(parts, instances)
}

#[test]
fn resolving_prepared_sources_preserves_full_guards_and_immutable_output() {
    let source = base();
    let definitions = instances(Frame {
        translation: [3.25, -0., 0.],
        ..Default::default()
    });
    let proof = PreparedOutput::resolve_parts(source.parts.clone(), &definitions).unwrap();
    let full = resolve_parts(source.parts.clone(), &definitions).unwrap();
    assert_eq!(bytes(proof.output()), bytes(&full));
    for instance in &proof.output().instances {
        assert_eq!(instance.frame.translation[0], 3.25);
    }
    let alias = proof.clone();
    let original = bytes(proof.output());
    let mut external = alias.output().clone();
    external.parts.get_mut("panel").unwrap().mesh = PolyMesh::default();
    assert!(PreparedOutput::new(external).is_err());
    assert_eq!(bytes(proof.output()), original);
    assert_eq!(bytes(alias.output()), original);

    let mut nonfinite = source.parts.clone();
    nonfinite
        .get_mut("panel")
        .unwrap()
        .mesh
        .vertices
        .values_mut()
        .next()
        .unwrap()[0] = f32::NAN;
    let mut empty_mesh = source.parts.clone();
    empty_mesh.get_mut("panel").unwrap().mesh = PolyMesh::default();
    let mut nonrigid = definitions.clone();
    nonrigid[0].placement = Placement::Frame {
        frame: Frame {
            rotation: [[2., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            ..Default::default()
        },
    };
    let mut forward_snap = definitions.clone();
    forward_snap.swap(0, 1);
    for (parts, instances) in [
        (BTreeMap::new(), definitions.clone()),
        (source.parts.clone(), vec![]),
        (nonfinite, definitions.clone()),
        (empty_mesh, definitions.clone()),
        (source.parts.clone(), nonrigid),
        (source.parts.clone(), forward_snap),
    ] {
        assert_eq!(
            PreparedOutput::resolve_parts(parts.clone(), &instances)
                .unwrap_err()
                .to_string(),
            resolve_parts(parts, &instances).unwrap_err().to_string()
        );
    }
    assert_eq!(bytes(proof.output()), original);
}

#[test]
fn prepared_bindings_match_full_resolution_and_preserve_immutable_sources() {
    let source = base();
    let proof = PreparedOutput::new(source.clone()).unwrap();
    let alias = proof.clone();
    for x in [0., -0., 3.25, -7.] {
        let definitions = instances(Frame {
            translation: [x, -0., 0.],
            rotation: [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]],
        });
        let mut maps = sockets(&source);
        maps.get_mut("panel")
            .unwrap()
            .get_mut("attach")
            .unwrap()
            .translation = [2., x, -0.];
        let updated = proof.replace_bindings(maps.clone(), &definitions).unwrap();
        let fresh = ordinary(&source, maps, &definitions).unwrap();
        assert_eq!(bytes(updated.output()), bytes(&fresh));
        assert_eq!(
            updated.output().parts["panel"].mesh,
            source.parts["panel"].mesh
        );
        assert_eq!(updated.output().parts["panel"].pivot, [1., 2., 3.]);
        for instance in &updated.output().instances {
            assert_eq!(instance.frame.translation, [x, -0., 0.]);
        }
        validate_output(updated.output()).unwrap();
    }
    let mut external = alias.output().clone();
    external.parts.get_mut("panel").unwrap().mesh = PolyMesh::default();
    assert!(PreparedOutput::new(external).is_err());
    assert_eq!(bytes(proof.output()), bytes(&source));
    assert_eq!(bytes(alias.output()), bytes(&source));
}

#[test]
fn prepared_bindings_retain_signed_zero_before_and_after_empty_staging() {
    let source = base();
    let proof = PreparedOutput::new(source.clone()).unwrap();
    let mut maps = sockets(&source);
    maps.get_mut("panel")
        .unwrap()
        .get_mut("attach")
        .unwrap()
        .translation = [-0.; 3];
    let staged = proof.replace_bindings(maps.clone(), &[]).unwrap();
    assert!(staged.output().instances.is_empty());
    assert_eq!(
        staged.output().parts["panel"].sockets["attach"]
            .translation
            .map(f32::to_bits),
        [-0.0f32; 3].map(f32::to_bits)
    );
    assert!(validate_output(staged.output()).is_err());
    let definitions = instances(Frame {
        translation: [-0.; 3],
        ..Default::default()
    });
    let replaced = staged.replace_bindings(maps.clone(), &definitions).unwrap();
    assert_eq!(
        bytes(replaced.output()),
        bytes(&ordinary(&source, maps, &definitions).unwrap())
    );
    let empty = PreparedOutput::new(Output {
        parts: BTreeMap::new(),
        instances: vec![],
    })
    .unwrap();
    assert!(empty.replace_bindings(BTreeMap::new(), &[]).is_ok());
}

#[test]
fn metadata_and_placement_rejections_match_full_resolution_atomically() {
    let source = base();
    let proof = PreparedOutput::new(source.clone()).unwrap();
    let original = bytes(proof.output());
    let mut bad_socket = sockets(&source);
    bad_socket
        .get_mut("panel")
        .unwrap()
        .get_mut("attach")
        .unwrap()
        .rotation[0][0] = 2.;
    let mut oversized = sockets(&source);
    oversized.insert(
        "panel".into(),
        (0..129)
            .map(|i| (format!("socket{i}"), Frame::default()))
            .collect(),
    );
    let mut nonfinite = sockets(&source);
    nonfinite
        .get_mut("panel")
        .unwrap()
        .get_mut("attach")
        .unwrap()
        .translation[0] = f32::NAN;
    let mut missing_socket = sockets(&source);
    missing_socket.get_mut("panel").unwrap().clear();
    let mut world_socket = sockets(&source);
    world_socket
        .get_mut("panel")
        .unwrap()
        .get_mut("attach")
        .unwrap()
        .translation[0] = f32::MAX;
    let mut duplicate = instances(Frame::default());
    duplicate[1].name = "first".into();
    let mut missing_part = instances(Frame::default());
    missing_part[0].part = "absent".into();
    let mut forward_snap = instances(Frame::default());
    forward_snap.swap(0, 1);
    let overflowing = instances(Frame {
        translation: [f32::MAX, 0., 0.],
        ..Default::default()
    });
    for (maps, definitions) in [
        (bad_socket, instances(Frame::default())),
        (oversized, instances(Frame::default())),
        (nonfinite, instances(Frame::default())),
        (missing_socket, instances(Frame::default())),
        (world_socket, overflowing),
        (sockets(&source), duplicate),
        (sockets(&source), missing_part),
        (sockets(&source), forward_snap),
        (
            sockets(&source),
            vec![instances(Frame::default())[0].clone(); 1025],
        ),
    ] {
        assert_eq!(
            proof
                .replace_bindings(maps.clone(), &definitions)
                .unwrap_err()
                .to_string(),
            ordinary(&source, maps, &definitions)
                .unwrap_err()
                .to_string()
        );
        assert_eq!(bytes(proof.output()), original);
    }
    assert!(proof.replace_bindings(BTreeMap::new(), &[]).is_err());
    let mut extra = sockets(&source);
    extra.insert("extra".into(), BTreeMap::new());
    assert!(proof.replace_bindings(extra, &[]).is_err());
}

#[test]
fn replacing_prototypes_reexpands_nested_copies_and_socket_frames() {
    let source = base();
    let definitions = vec![subassemblies::Group {
        name: "module".into(),
        origin: Default::default(),
        children: vec![subassemblies::Child {
            path: subassemblies::PathSegment::Named {
                name: "copy".into(),
            },
            source: subassemblies::Source::Prototype {
                name: "third".into(),
            },
            frame: Default::default(),
            tolerance: None,
        }],
        sockets: BTreeMap::new(),
        tolerance: 0.,
    }];
    let roots = vec![subassemblies::Child {
        path: subassemblies::PathSegment::Named {
            name: "placed".into(),
        },
        source: subassemblies::Source::Group {
            name: "module".into(),
        },
        frame: subassemblies::Frame64 {
            translation: [10., 0., 0.],
            ..Default::default()
        },
        tolerance: None,
    }];
    let prepared = subassemblies::PreparedHierarchy::new(
        PreparedOutput::new(source.clone()).unwrap(),
        definitions.clone(),
        roots.clone(),
    )
    .unwrap();
    let mut maps = sockets(&source);
    maps.get_mut("panel")
        .unwrap()
        .get_mut("attach")
        .unwrap()
        .translation[0] = 2.;
    let prototypes = instances(Frame {
        translation: [4., 0., 0.],
        ..Default::default()
    });
    let refreshed = prepared
        .prepared_base()
        .replace_bindings(maps.clone(), &prototypes)
        .unwrap();
    let changed =
        subassemblies::PreparedHierarchy::new(refreshed, definitions.clone(), roots.clone())
            .unwrap();
    let ordinary_base = ordinary(&source, maps, &prototypes).unwrap();
    let full = subassemblies::resolve(&ordinary_base, &definitions, &roots).unwrap();
    assert_eq!(bytes(changed.output()), bytes(&full));
    assert_eq!(
        changed.output().assembly.instances[0].frame.translation[0],
        14.
    );
    assert_eq!(
        changed.output().nodes[1]
            .world_socket("attach")
            .unwrap()
            .translation[0],
        16.
    );
    assert_eq!(
        prepared.output().assembly.instances[0].frame.translation[0],
        10.
    );
    assert_eq!(bytes(prepared.prepared_base().output()), bytes(&source));
}
