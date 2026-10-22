use mesh_model::{
    conform::{MissPolicy, Projection},
    deform::{Deformation, LatticeOutside},
    game::{GameOperation, Surface},
    *,
};
fn eval(m: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(m, &op).unwrap()).unwrap()
}
fn cube() -> PolyMesh {
    eval(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    )
}
fn grid(z: f32) -> PolyMesh {
    eval(
        &PolyMesh::default(),
        Operation::Game(GameOperation::Create {
            surface: Surface::Grid {
                size: [2.; 2],
                divisions: [2; 2],
            },
            origin: [0., 0., z],
            material: 3,
        }),
    )
}
fn authored(m: &mut PolyMesh) {
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32, id.0 as f32])
                .collect(),
        );
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    for e in m.edges.values_mut() {
        e.seam = true;
    }
}
fn lattice(controls: Vec<[f32; 3]>, outside: LatticeOutside) -> Deformation {
    Deformation::Lattice {
        min: [-1.; 3],
        max: [1.; 3],
        resolution: [3; 3],
        control_points: controls,
        outside,
    }
}
fn controls() -> Vec<[f32; 3]> {
    (0..27)
        .map(|i| {
            [
                (i % 3) as f32 - 1.,
                ((i / 3) % 3) as f32 - 1.,
                (i / 9) as f32 - 1.,
            ]
        })
        .collect()
}
#[test]
fn lattice_identity_affine_and_nonaffine_preserve_ids_and_charts() {
    let mut m = grid(0.);
    authored(&mut m);
    let vertices = m.vertices.keys().copied().collect::<Vec<_>>();
    let identity = eval(
        &m,
        Operation::Deform {
            vertices: vertices.clone(),
            deformation: lattice(controls(), LatticeOutside::Reject),
        },
    );
    assert_eq!(identity.vertices, m.vertices);
    assert_eq!(identity.game_attributes, m.game_attributes);
    assert_eq!(identity.edges, m.edges);
    let mut control = controls();
    for c in &mut control {
        c[0] += 0.1 * c[1];
        c[2] += 0.2;
    }
    let affine = eval(
        &m,
        Operation::Deform {
            vertices: vertices.clone(),
            deformation: lattice(control, LatticeOutside::Reject),
        },
    );
    for (&id, p) in &m.vertices {
        let actual = affine.vertices[&id];
        assert!((actual[0] - (p[0] + 0.1 * p[1])).abs() < 1e-6);
        assert!((actual[2] - 0.2).abs() < 1e-6);
    }
    assert_eq!(affine.game_attributes, m.game_attributes);
    let mut control = controls();
    control[13][2] = 0.2;
    let bulge = eval(
        &m,
        Operation::Deform {
            vertices,
            deformation: lattice(control, LatticeOutside::Keep),
        },
    );
    let center = *m
        .vertices
        .iter()
        .find(|(_, p)| p[0] == 0. && p[1] == 0.)
        .unwrap()
        .0;
    assert!((bulge.vertices[&center][2] - 0.025).abs() < 1e-6);
    assert!(bulge.faces.values().all(|f| f.quad_diagonal.is_some()));
    assert_eq!(bulge.game_attributes, m.game_attributes);
    assert_eq!(
        bulge.faces.keys().collect::<Vec<_>>(),
        m.faces.keys().collect::<Vec<_>>()
    );
}
#[test]
fn lattice_bounds_fold_and_boundary_contracts_are_atomic() {
    let m = grid(0.);
    let vertices = m.vertices.keys().copied().collect::<Vec<_>>();
    let mut fold = controls();
    for c in &mut fold {
        c[0] = -c[0];
    }
    let mut boundary = controls();
    boundary[0][2] += 0.1;
    let invalid = vec![
        lattice(fold, LatticeOutside::Reject),
        lattice(boundary, LatticeOutside::Keep),
        Deformation::Lattice {
            min: [-1.; 3],
            max: [1.; 3],
            resolution: [3; 3],
            control_points: vec![],
            outside: LatticeOutside::Reject,
        },
    ];
    for deformation in invalid {
        let before = m.clone();
        assert!(
            plan(
                &m,
                &Operation::Deform {
                    vertices: vertices.clone(),
                    deformation
                }
            )
            .is_err()
        );
        assert_eq!(m, before);
    }
    let outside = grid(2.);
    assert!(
        plan(
            &outside,
            &Operation::Deform {
                vertices: outside.vertices.keys().copied().collect(),
                deformation: lattice(controls(), LatticeOutside::Reject)
            }
        )
        .is_err()
    );
    let kept = eval(
        &outside,
        Operation::Deform {
            vertices: outside.vertices.keys().copied().collect(),
            deformation: lattice(controls(), LatticeOutside::Keep),
        },
    );
    assert_eq!(kept.vertices, outside.vertices);
}
#[test]
fn conform_nearest_and_directional_use_oriented_offset_and_preserve_attributes() {
    let mut m = grid(0.5);
    authored(&mut m);
    let target = grid(0.);
    let vertices = m.vertices.keys().copied().collect::<Vec<_>>();
    for projection in [
        Projection::Nearest,
        Projection::Directional {
            direction: [0., 0., -5.],
        },
        Projection::Directional {
            direction: [0., 0., -1e-20],
        },
    ] {
        let out = eval(
            &m,
            Operation::Conform {
                vertices: vertices.clone(),
                target: Box::new(target.clone()),
                projection,
                max_distance: 1.,
                offset: 0.1,
                miss: MissPolicy::Reject,
            },
        );
        for p in out.vertices.values() {
            assert!((p[2] - 0.1).abs() < 1e-6);
        }
        assert_eq!(out.game_attributes, m.game_attributes);
        assert_eq!(out.edges, m.edges);
        assert_eq!(
            out.faces.keys().collect::<Vec<_>>(),
            m.faces.keys().collect::<Vec<_>>()
        );
    }
    let mut reversed = target;
    for f in reversed.faces.values_mut() {
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    let below = eval(
        &m,
        Operation::Conform {
            vertices,
            target: Box::new(reversed),
            projection: Projection::Nearest,
            max_distance: 1.,
            offset: 0.1,
            miss: MissPolicy::Reject,
        },
    );
    assert!(below.vertices.values().all(|p| (p[2] + 0.1).abs() < 1e-6));
}
#[test]
fn conform_misses_collapses_and_touching_components_reject_atomically() {
    let m = grid(0.5);
    let target = grid(0.);
    let op = |projection, miss, max_distance| Operation::Conform {
        vertices: m.vertices.keys().copied().collect(),
        target: Box::new(target.clone()),
        projection,
        max_distance,
        offset: 0.,
        miss,
    };
    assert!(
        plan(
            &m,
            &op(
                Projection::Directional {
                    direction: [0., 0., 1.]
                },
                MissPolicy::Reject,
                1.
            )
        )
        .is_err()
    );
    let kept = eval(
        &m,
        op(
            Projection::Directional {
                direction: [0., 0., 1.],
            },
            MissPolicy::Keep,
            1.,
        ),
    );
    assert_eq!(kept.vertices, m.vertices);
    assert!(plan(&m, &op(Projection::Nearest, MissPolicy::Reject, 0.1)).is_err());
    assert!(
        plan(
            &m,
            &op(
                Projection::Directional {
                    direction: [f32::NAN, 0., 0.]
                },
                MissPolicy::Keep,
                1.
            )
        )
        .is_err()
    );
    let closed = cube();
    assert!(
        plan(
            &closed,
            &Operation::Conform {
                vertices: closed.vertices.keys().copied().collect(),
                target: Box::new(target.clone()),
                projection: Projection::Nearest,
                max_distance: 3.,
                offset: 0.1,
                miss: MissPolicy::Reject
            }
        )
        .is_err()
    );
    let combined = eval(
        &target,
        Operation::Game(GameOperation::Create {
            surface: Surface::Grid {
                size: [2.; 2],
                divisions: [2; 2],
            },
            origin: [0., 0., 0.5],
            material: 4,
        }),
    );
    let moved = combined
        .vertices
        .iter()
        .filter(|(_, p)| p[2] > 0.1)
        .map(|(&v, _)| v)
        .collect();
    let before = combined.clone();
    assert!(
        plan(
            &combined,
            &Operation::Conform {
                vertices: moved,
                target: Box::new(target),
                projection: Projection::Nearest,
                max_distance: 1.,
                offset: 0.,
                miss: MissPolicy::Reject
            }
        )
        .is_err()
    );
    assert_eq!(combined, before);
}
