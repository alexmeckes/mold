use mesh_model::{
    game::{BoundarySelector, GameOperation, Surface},
    *,
};
fn run(m: &PolyMesh, op: GameOperation) -> PolyMesh {
    evaluate_reference(&plan(m, &Operation::Game(op)).unwrap()).unwrap()
}
fn sweep() -> Surface {
    Surface::BezierSweep {
        control_points: [[0., 0., 0.], [0., 0., 1.], [1., 0., 2.], [1., 1., 3.]],
        segments: 16,
        sides: 8,
        radius: [0.1, 0.18],
        width: [0.15, 0.12],
        roll: [0., 1.],
        up: [1., 0., 0.],
        capped: true,
    }
}
#[test]
fn nonplanar_variable_cable_preserves_channels() {
    let m = run(
        &PolyMesh::default(),
        GameOperation::Create {
            surface: sweep(),
            origin: [0.; 3],
            material: 3,
        },
    );
    assert_eq!(m.faces.len(), 130);
    assert!(m.faces.values().all(|f| f.material == 3));
    validate(&m).unwrap();
    assert!(
        plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::BezierSweep {
                    control_points: [[0.; 3]; 4],
                    segments: 16,
                    sides: 8,
                    radius: [1.; 2],
                    width: [1.; 2],
                    roll: [0.; 2],
                    up: [1., 0., 0.],
                    capped: true
                },
                origin: [0.; 3],
                material: 0
            })
        )
        .is_err()
    );
}
#[test]
fn segmented_quad_bridge() {
    let mut m = run(
        &PolyMesh::default(),
        GameOperation::Create {
            surface: Surface::Disc {
                radius: 1.,
                segments: 8,
            },
            origin: [0.; 3],
            material: 0,
        },
    );
    let second = run(
        &PolyMesh::default(),
        GameOperation::Create {
            surface: Surface::Disc {
                radius: 1.,
                segments: 8,
            },
            origin: [0., 0., 2.],
            material: 0,
        },
    ); // Separate IDs by appending via create then reverse second cap.
    m = run(
        &m,
        GameOperation::Create {
            surface: Surface::Disc {
                radius: 1.,
                segments: 8,
            },
            origin: [0., 0., 2.],
            material: 0,
        },
    );
    let _ = second;
    for f in m.faces.values_mut() {
        if f.vertices.iter().all(|v| m.vertices[v][2] > 1.) {
            f.vertices.reverse();
            f.corner_uvs.reverse();
        }
    }
    let q = run(
        &m,
        GameOperation::QuadBridge {
            first: BoundarySelector {
                near: [0.; 3],
                max_distance: 0.2,
            },
            second: BoundarySelector {
                near: [0., 0., 2.],
                max_distance: 0.2,
            },
            segments: 3,
            twist: 0,
            material: 2,
        },
    );
    assert_eq!(q.faces.len(), m.faces.len() + 24);
    validate(&q).unwrap();
}
#[test]
fn grid_fill_and_bounded_queries() {
    let mut m = run(
        &PolyMesh::default(),
        GameOperation::Create {
            surface: Surface::SegmentedBox {
                size: [2.; 3],
                divisions: [2; 3],
            },
            origin: [0.; 3],
            material: 0,
        },
    );
    let top = m
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().all(|v| m.vertices[v][2] > 0.9))
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    for id in top {
        m.faces.remove(&id);
    } // Rebuild stale edge inventory by serializing through plan? remove unused vertices/edges explicitly.
    let used = m
        .faces
        .values()
        .flat_map(|f| f.vertices.iter().copied())
        .collect::<std::collections::BTreeSet<_>>();
    m.vertices.retain(|id, _| used.contains(id));
    let pairs = m
        .faces
        .values()
        .flat_map(|f| {
            f.boundary_corner_pairs()
                .unwrap()
                .into_iter()
                .map(|(i, j)| {
                    let mut e = [f.vertices[i], f.vertices[j]];
                    e.sort();
                    e
                })
                .collect::<Vec<_>>()
        })
        .collect::<std::collections::BTreeSet<_>>();
    m.edges.retain(|_, e| {
        let mut v = e.vertices;
        v.sort();
        pairs.contains(&v)
    });
    validate(&m).unwrap();
    let op = GameOperation::GridFill {
        boundary: BoundarySelector {
            near: [0., 0., 1.],
            max_distance: 0.1,
        },
        columns: 2,
        rows: 2,
        material: 4,
    };
    let filled = run(&m, op);
    assert_eq!(filled.faces.len(), m.faces.len() + 4);
    validate(&filled).unwrap();
    assert!(
        plan(
            &m,
            &Operation::Game(GameOperation::GridFill {
                boundary: BoundarySelector {
                    near: [99.; 3],
                    max_distance: 0.1
                },
                columns: 2,
                rows: 2,
                material: 0
            })
        )
        .is_err()
    );
}
