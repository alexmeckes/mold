use mesh_model::*;
use std::collections::BTreeSet;

fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn edge(mesh: &PolyMesh) -> EdgeId {
    mesh.edges
        .iter()
        .find_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][1] == -1.)
                .then_some(id)
        })
        .unwrap()
}
fn spin(edges: Vec<EdgeId>, angle: f32, travel: f32, segments: u32) -> Operation {
    Operation::SpinExtrude {
        edges,
        center: [0., -2., 0.],
        axis: [2., 0., 0.],
        angle_degrees: angle,
        axial_distance: travel,
        segments,
    }
}
fn area(mesh: &PolyMesh, faces: &[FaceId]) -> f64 {
    faces
        .iter()
        .map(|id| {
            let face = &mesh.faces[id];
            face_triangles(mesh, face)
                .unwrap()
                .iter()
                .map(|tri| {
                    let [a, b, c] = tri.map(|i| mesh.vertices[&face.vertices[i]].map(f64::from));
                    let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
                    let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
                    let cross = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    cross.iter().map(|x| x * x).sum::<f64>().sqrt() / 2.
                })
                .sum::<f64>()
        })
        .sum()
}
#[test]
fn signed_quarter_turn_has_independent_radii_positions_area_and_frontier() {
    let source = plane();
    for angle in [-90., 90.] {
        let p = plan(&source, &spin(vec![edge(&source)], angle, 0., 4)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert_eq!(out.faces.len(), 5);
        assert_eq!(out.vertices.len(), 12);
        assert_eq!(p.output_roles["sides"].len(), 4);
        assert_eq!(p.edge_roles["frontier"], p.edge_roles["top"]);
        assert_eq!(p.vertex_roles["frontier"], p.vertex_roles["top"]);
        for i in 1..=4 {
            let theta = (f64::from(angle) * i as f64 / 4.).to_radians();
            for v in &p.vertex_roles[&format!("ring_{i}")] {
                let q = out.vertices[v].map(f64::from);
                assert!((q[1] - (-2. + theta.cos())).abs() < 2e-7);
                assert!((q[2] - theta.sin()).abs() < 2e-7);
                assert!((q[0].abs() - 1.).abs() < 1e-7);
                assert!(((q[1] + 2.).hypot(q[2]) - 1.).abs() < 2e-7);
            }
        }
        let expected = 4. * 4. * (std::f64::consts::PI / 16.).sin();
        assert!((area(&out, &p.output_roles["sides"]) - expected).abs() < 1e-6);
        validate(&out).unwrap();
        let next = plan(
            &out,
            &Operation::ExtrudeEdges {
                edges: p.edge_roles["frontier"].clone(),
                offset: [0., -1., 0.],
                segments: 1,
            },
        )
        .unwrap();
        validate(&evaluate_reference(&next).unwrap()).unwrap();
    }
}
#[test]
fn screw_full_and_multiple_turns_stay_open_and_use_signed_axis_travel() {
    let source = plane();
    for (angle, travel, segments) in [(360., 8., 16), (-360., -8., 16), (720., 16., 32)] {
        let p = plan(&source, &spin(vec![edge(&source)], angle, travel, segments)).unwrap();
        let out = evaluate_reference(&p).unwrap();
        assert_eq!(p.edge_roles["frontier"].len(), 1);
        let root = source.edges[&edge(&source)]
            .vertices
            .into_iter()
            .collect::<BTreeSet<_>>();
        assert!(p.vertex_roles["top"].iter().all(|v| !root.contains(v)));
        for v in &p.vertex_roles["top"] {
            let q = out.vertices[v];
            assert!((q[0] - travel).abs() == 1.);
            assert!((q[1] + 1.).abs() < 1e-6);
            assert!(q[2].abs() < 1e-6);
        }
        validate(&out).unwrap();
    }
}
#[test]
fn loop_winding_is_selection_order_independent_and_attributes_are_explicit() {
    let mut source = plane();
    let owner = *source.faces.keys().next().unwrap();
    let face = source.faces.get_mut(&owner).unwrap();
    face.material = 7;
    face.shading = FaceShading::Smooth;
    face.corner_uvs = vec![[2., 3.], [4., 5.], [6., 7.], [8., 9.]];
    source
        .game_attributes
        .uv1
        .insert(owner, face.corner_uvs.clone());
    source.game_attributes.colors.insert(
        owner,
        vec![
            [1., 0., 0., 1.],
            [0., 1., 0., 1.],
            [0., 0., 1., 1.],
            [1.; 4],
        ],
    );
    for e in source.edges.values_mut() {
        e.crease = 0.375;
        e.seam = false;
    }
    let before = source.clone();
    let edges = source.edges.keys().copied().collect::<Vec<_>>();
    let mut reversed = edges.clone();
    reversed.reverse();
    let p = plan(&source, &spin(edges, 90., 0., 4)).unwrap();
    assert_eq!(
        p.topology,
        plan(&source, &spin(reversed, 90., 0., 4)).unwrap().topology
    );
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(source, before);
    assert_eq!(out.faces[&owner], source.faces[&owner]);
    assert_eq!(
        out.game_attributes.uv1[&owner],
        source.game_attributes.uv1[&owner]
    );
    assert_eq!(
        out.game_attributes.colors[&owner],
        source.game_attributes.colors[&owner]
    );
    for (&id, e) in &source.edges {
        assert_eq!(&out.edges[&id], e);
    }
    for id in &p.output_roles["sides"] {
        let f = &out.faces[id];
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(f.corner_uvs, vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
        assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
        let colors = &out.game_attributes.colors[id];
        assert_eq!(colors[0], colors[3]);
        assert_eq!(colors[1], colors[2]);
        assert!(source.game_attributes.colors[&owner].contains(&colors[0]));
        assert!(source.game_attributes.colors[&owner].contains(&colors[1]));
        assert_eq!(p.provenance[id], vec![owner]);
        assert!(f.quad_diagonal.is_some());
    }
    for id in &p.edge_roles["top"] {
        assert!(out.edges[id].seam);
        assert_eq!(out.edges[id].crease, 0.375);
    }
}
#[test]
fn invalid_inputs_fail_without_mutating_source() {
    let source = plane();
    let before = source.clone();
    let e = edge(&source);
    let bad = [
        spin(vec![], 90., 0., 4),
        spin(vec![e, e], 90., 0., 4),
        spin(vec![EdgeId(u64::MAX)], 90., 0., 4),
        spin(vec![e], 0., 0., 4),
        spin(vec![e], f32::NAN, 0., 4),
        spin(vec![e], 1441., 8., 64),
        spin(vec![e], 90., f32::INFINITY, 4),
        spin(vec![e], 90., 0., 0),
        spin(vec![e], 90., 0., 257),
        spin(vec![e], 90., 0., 1),
        spin(vec![e], 360., 0., 16),
        spin(vec![e], -720., 0., 32),
        spin(vec![e], 1e-10, 0., 4),
        Operation::SpinExtrude {
            edges: vec![e],
            center: [0., -2., 0.],
            axis: [0.; 3],
            angle_degrees: 90.,
            axial_distance: 0.,
            segments: 4,
        },
        Operation::SpinExtrude {
            edges: vec![e],
            center: [0., -1., 0.],
            axis: [1., 0., 0.],
            angle_degrees: 90.,
            axial_distance: 0.,
            segments: 4,
        },
        Operation::SpinExtrude {
            edges: vec![e],
            center: [f32::NAN, 0., 0.],
            axis: [1., 0., 0.],
            angle_degrees: 90.,
            axial_distance: 0.,
            segments: 4,
        },
    ];
    for (i, op) in bad.iter().enumerate() {
        assert!(plan(&source, op).is_err(), "case {i}");
        assert_eq!(source, before);
    }
    // A root with two incident faces is never an extrudable boundary.
    let cube = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        plan(
            &cube,
            &spin(vec![*cube.edges.keys().next().unwrap()], 90., 0., 4)
        )
        .is_err()
    );
    // Two opposite edges are two chains.
    let other = source
        .edges
        .iter()
        .find_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| source.vertices[v][1] == 1.)
                .then_some(id)
        })
        .unwrap();
    assert!(plan(&source, &spin(vec![e, other], 90., 0., 4)).is_err());
}
#[test]
fn candidate_contact_with_source_and_screw_overlap_are_rejected() {
    let source = plane();
    let e = edge(&source);
    // Rotation about Z enters the authored planar face immediately.
    let inward = Operation::SpinExtrude {
        edges: vec![e],
        center: [-2., -1., 0.],
        axis: [0., 0., 1.],
        angle_degrees: 45.,
        axial_distance: 0.,
        segments: 4,
    };
    assert!(plan(&source, &inward).is_err());
    // Pitch below source-edge length overlaps successive turns.
    assert!(plan(&source, &spin(vec![e], 720., 1., 32)).is_err());
}
#[test]
fn oversized_source_rejects_triangle_work_before_geometry_validation() {
    let mut source = PolyMesh::default();
    for i in 0..300 {
        source.faces.insert(
            FaceId(i + 1),
            PolyFace {
                vertices: (0..64).map(VertexId).collect(),
                corner_uvs: vec![[0.; 2]; 64],
                material: 0,
                hole_starts: vec![],
                hole_names: vec![],
                quad_diagonal: None,
                shading: Default::default(),
            },
        );
    }
    let err = plan(&source, &spin(vec![EdgeId(999)], 90., 0., 4)).unwrap_err();
    assert!(err.to_string().contains("16384 triangles"), "{err}");
}
#[test]
fn arbitrary_axis_matches_rodrigues_rotation_at_each_sample() {
    let source = plane();
    let e = edge(&source);
    let op = Operation::SpinExtrude {
        edges: vec![e],
        center: [0., -2., 0.],
        axis: [3., 0., 3.],
        angle_degrees: 45.,
        axial_distance: 0.5,
        segments: 4,
    };
    let p = plan(&source, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let a = 1. / 2_f64.sqrt();
    for i in 1..=4 {
        let t = i as f64 / 4.;
        let theta = (45. * t).to_radians();
        let expected = source.edges[&e].vertices.map(|v| {
            let [x, y, z] = source.vertices[&v].map(f64::from);
            let y = y + 2.;
            let parallel = (x + z) * a;
            [
                x * theta.cos() - a * y * theta.sin()
                    + a * parallel * (1. - theta.cos())
                    + 0.5 * t * a,
                -2. + y * theta.cos() + a * (x - z) * theta.sin(),
                z * theta.cos()
                    + a * y * theta.sin()
                    + a * parallel * (1. - theta.cos())
                    + 0.5 * t * a,
            ]
        });
        for v in &p.vertex_roles[&format!("ring_{i}")] {
            let actual = out.vertices[v].map(f64::from);
            assert!(
                expected
                    .iter()
                    .any(|q| q.iter().zip(actual).all(|(x, y)| (x - y).abs() < 2e-7)),
                "{actual:?} {expected:?}"
            );
        }
    }
}

#[test]
fn oversized_edge_table_rejects_before_source_validation() {
    let mut source = PolyMesh::default();
    for i in 0..32769 {
        source.edges.insert(
            EdgeId(i + 1),
            PolyEdge {
                vertices: [VertexId(1), VertexId(2)],
                seam: false,
                crease: 0.,
            },
        );
    }
    let before = source.clone();
    let error = plan(&source, &spin(vec![EdgeId(1)], 90., 0., 4)).unwrap_err();
    assert!(error.to_string().contains("32768 edges"), "{error}");
    assert_eq!(source, before);
}

#[test]
fn equivalent_axis_centers_preserve_samples_or_reject_unsafe_frame_atomically() {
    let source = plane();
    let before = source.clone();
    let e = edge(&source);
    // These vectors have the same normalized direction; an axial shift of the
    // center describes exactly the same geometric axis for each represented
    // input. Cover signed unequal components as well as the reported diagonal.
    for axis in [[3., 0., 3.], [3., 0., 6.], [-3., 0., -3.]] {
        let operation = |shift: f32| Operation::SpinExtrude {
            edges: vec![e],
            center: [shift * axis[0], -2., shift * axis[2]],
            axis,
            angle_degrees: 45.,
            axial_distance: 0.5,
            segments: 4,
        };
        let near = plan(&source, &operation(0.)).unwrap_or_else(|e| panic!("axis {axis:?}: {e}"));
        let near_mesh = evaluate_reference(&near).unwrap();
        for shift in [1., 1024., 65536.] {
            let shifted = plan(&source, &operation(shift)).unwrap();
            let mesh = evaluate_reference(&shifted).unwrap();
            for i in 1..=4 {
                let role = format!("ring_{i}");
                for (a, b) in near.vertex_roles[&role]
                    .iter()
                    .zip(&shifted.vertex_roles[&role])
                {
                    assert!(
                        near_mesh.vertices[a]
                            .iter()
                            .zip(mesh.vertices[b])
                            .all(|(x, y)| (f64::from(*x) - f64::from(y)).abs() <= 1e-7),
                        "axis {axis:?}, center shift {shift}, sample {i}"
                    );
                }
            }
        }
        for shift in [1e10, 1e12, -1e12] {
            let error = plan(&source, &operation(shift)).unwrap_err();
            assert!(error.to_string().contains("conditioning bound"), "{error}");
            assert_eq!(source, before);
        }
    }
    // Exact regression for the reviewed 1e12 diagonal-axis counterexample.
    let remote = Operation::SpinExtrude {
        edges: vec![e],
        center: [1e12, -2., 1e12],
        axis: [3., 0., 3.],
        angle_degrees: 45.,
        axial_distance: 0.5,
        segments: 4,
    };
    assert!(
        plan(&source, &remote)
            .unwrap_err()
            .to_string()
            .contains("conditioning bound")
    );
    assert_eq!(source, before);
}
