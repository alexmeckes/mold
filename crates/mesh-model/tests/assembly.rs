use mesh_model::{assembly::*, *};
use std::collections::BTreeMap;
fn source() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(game::GameOperation::Create {
                surface: game::Surface::Grid {
                    size: [2.; 2],
                    divisions: [1; 2],
                },
                origin: [2., 0., 0.],
                material: 3,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn independent_parts_can_share_coordinates_and_ids_without_merging() {
    let mesh = source();
    let part = ResolvedPart {
        mesh: mesh.clone(),
        pivot: [0.; 3],
        sockets: BTreeMap::from([("attach".into(), Frame::default())]),
    };
    let mut parts = BTreeMap::from([("first".into(), part.clone()), ("second".into(), part)]);
    let instances = vec![
        Instance {
            name: "first_instance".into(),
            part: "first".into(),
            placement: Placement::Frame {
                frame: Frame::default(),
            },
        },
        Instance {
            name: "second_instance".into(),
            part: "second".into(),
            placement: Placement::Snap {
                target_instance: "first_instance".into(),
                target_socket: "attach".into(),
                source_socket: "attach".into(),
            },
        },
    ];
    let output = resolve_parts(parts.clone(), &instances).unwrap();
    assert_eq!(output.parts["first"].mesh, mesh);
    assert_eq!(output.parts["second"].mesh, mesh);
    assert_eq!(output.instances[0].frame, output.instances[1].frame);
    assert!(resolve_parts(parts.clone(), &[instances[1].clone(), instances[0].clone()]).is_err());
    parts
        .get_mut("second")
        .unwrap()
        .sockets
        .get_mut("attach")
        .unwrap()
        .rotation[0][0] = 2.;
    assert!(resolve_parts(parts.clone(), &instances).is_err());
    parts.get_mut("second").unwrap().sockets.clear();
    parts
        .get_mut("second")
        .unwrap()
        .mesh
        .vertices
        .values_mut()
        .next()
        .unwrap()[0] = f32::NAN;
    assert!(resolve_parts(parts, &instances[..1]).is_err());
}
#[test]
fn local_pivot_snap_and_validation() {
    let m = source();
    let socket = Frame {
        translation: [1., 0., 0.],
        ..Frame::default()
    };
    let part = Part {
        name: "wall".into(),
        faces: m.faces.keys().copied().collect(),
        pivot: [2., 0., 0.],
        sockets: BTreeMap::from([("end".into(), socket), ("start".into(), Frame::default())]),
    };
    let mut spec = Spec {
        parts: vec![part],
        instances: vec![
            Instance {
                name: "a".into(),
                part: "wall".into(),
                placement: Placement::Frame {
                    frame: Frame {
                        translation: [2., 0., 0.],
                        ..Frame::default()
                    },
                },
            },
            Instance {
                name: "b".into(),
                part: "wall".into(),
                placement: Placement::Snap {
                    target_instance: "a".into(),
                    target_socket: "end".into(),
                    source_socket: "start".into(),
                },
            },
        ],
    };
    let o = resolve(&m, &spec).unwrap();
    assert_eq!(o.instances[1].frame.translation, [3., 0., 0.]);
    assert!(
        o.parts["wall"]
            .mesh
            .vertices
            .values()
            .all(|p| p[0].abs() <= 1.)
    );
    assert_eq!(
        o.parts["wall"].mesh.faces.values().next().unwrap().material,
        3
    );
    spec.instances.swap(0, 1);
    assert!(resolve(&m, &spec).is_err());
    spec.instances.swap(0, 1);
    spec.instances[0].placement = Placement::Frame {
        frame: Frame {
            rotation: [[-1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            ..Frame::default()
        },
    };
    assert!(resolve(&m, &spec).is_err());
}
#[test]
fn rotated_socket_snap_matches_world_frames_without_double_pivot() {
    let m = source();
    let rotation = [[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]];
    let local = Frame {
        translation: [1., 2., 0.],
        rotation,
    };
    let target = Frame {
        translation: [8., 3., 0.],
        rotation,
    };
    let spec = Spec {
        parts: vec![Part {
            name: "part".into(),
            faces: m.faces.keys().copied().collect(),
            pivot: [2., 0., 0.],
            sockets: BTreeMap::from([
                ("end".into(), local.clone()),
                (
                    "start".into(),
                    Frame {
                        translation: [-1., 0., 0.],
                        ..Default::default()
                    },
                ),
            ]),
        }],
        instances: vec![
            Instance {
                name: "target".into(),
                part: "part".into(),
                placement: Placement::Frame { frame: target },
            },
            Instance {
                name: "snapped".into(),
                part: "part".into(),
                placement: Placement::Snap {
                    target_instance: "target".into(),
                    target_socket: "end".into(),
                    source_socket: "start".into(),
                },
            },
        ],
    };
    let output = resolve(&m, &spec).unwrap();
    let a = output.instances[0]
        .frame
        .compose(&output.parts["part"].sockets["end"]);
    let b = output.instances[1]
        .frame
        .compose(&output.parts["part"].sockets["start"]);
    assert_eq!(a, b);
}
#[test]
fn arbitrary_output_rejects_empty_parts_and_overflowing_world_sockets() {
    let m = source();
    let spec = Spec {
        parts: vec![Part {
            name: "part".into(),
            faces: m.faces.keys().copied().collect(),
            pivot: [2., 0., 0.],
            sockets: BTreeMap::new(),
        }],
        instances: vec![Instance {
            name: "a".into(),
            part: "part".into(),
            placement: Placement::Frame {
                frame: Frame::default(),
            },
        }],
    };
    let mut output = resolve(&m, &spec).unwrap();
    let original = output.clone();
    output.parts.get_mut("part").unwrap().mesh = PolyMesh::default();
    assert!(validate_output(&output).is_err());
    let mut output = original;
    output.instances[0].frame.translation = [f32::MAX, 0., 0.];
    output.parts.get_mut("part").unwrap().sockets.insert(
        "far".into(),
        Frame {
            translation: [f32::MAX, 0., 0.],
            ..Default::default()
        },
    );
    assert!(validate_output(&output).is_err());
    assert!(game::assembly_export::glb(&output, &Default::default()).is_err());
}
