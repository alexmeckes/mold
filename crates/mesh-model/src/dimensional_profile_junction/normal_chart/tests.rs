use super::*;

fn reference(curvature: f32, distance: f32) -> character_topology::ReferenceSurface {
    let mut mesh = PolyMesh::default();
    let mut ids = Vec::new();
    for y in -1..=1 {
        for x in -1..=1 {
            let (x, y) = (x as f32, y as f32);
            ids.push(add_vertex(&mut mesh, [x, y, curvature * (x * x + 0.5 * y * y)]).unwrap());
        }
    }
    for y in 0..2 {
        for x in 0..2 {
            let i = y * 3 + x;
            add_face(
                &mut mesh,
                vec![ids[i], ids[i + 1], ids[i + 4], ids[i + 3]],
                vec![[0.; 2]; 4],
                0,
            )
            .unwrap();
        }
    }
    rebuild_edges(&mut mesh).unwrap();
    character_topology::ReferenceSurface {
        faces: mesh.faces.keys().copied().collect(),
        mesh,
        max_distance: distance,
    }
}

#[test]
fn curved_normal_offset_inverse_recovers_baseline_and_signed_depth() {
    let chart = NormalChart::new(&reference(0.04, 0.5), [0., 0., 1.]).unwrap();
    for coordinates in [[0.25, 0.4], [0.8, 1.2], [1.4, 1.6], [1., 1.]] {
        for depth in [-0.3, 0., 0.3] {
            let forward = chart.lookup(coordinates, depth).unwrap();
            let inverse = chart.inverse(forward.point).unwrap();
            assert!(norm(minus(inverse.baseline, forward.baseline)) < 1e-10);
            assert!((inverse.signed_depth - depth).abs() < 1e-10);
            assert!(inverse.reconstruction_residual < 1e-10);
            assert!(inverse.barycentric.iter().all(|w| *w >= -1e-10));
            assert!(inverse.triangle < 8);
        }
    }
}

#[test]
fn tilted_source_frame_cannot_change_immutable_reference_chart() {
    let reference = reference(0.04, 0.5);
    let preferred = [0.06, 0., (1_f64 - 0.06_f64.powi(2)).sqrt()];
    let chart = NormalChart::new(&reference, preferred).unwrap();
    let unchanged = NormalChart::new(&reference, [0., 0., 1.]).unwrap();
    assert_eq!(chart.axes, unchanged.axes);
    let sample = chart.lookup([0.5, 0.5], 0.25).unwrap();
    let inverse = chart.inverse(sample.point).unwrap();
    assert!(norm(minus(sample.baseline, inverse.baseline)) < 1e-10);
    assert!((inverse.signed_depth - 0.25).abs() < 1e-10);
}

#[test]
fn reference_chart_lookup_and_inverse_follow_rigid_rotation_and_translation() {
    // Dyadic coordinates keep the transformed reference exactly representable
    // in f32; this test isolates chart covariance from source quantization.
    let reference = reference(0.0625, 0.5);
    let chart = NormalChart::new(&reference, [0., 0., 1.]).unwrap();
    let transform = |p: [f64; 3]| [p[2] + 4., p[1] - 2., 8. - p[0]];
    let rotate = |p: [f64; 3]| [p[2], p[1], -p[0]];
    let mut transformed = reference.clone();
    for p in transformed.mesh.vertices.values_mut() {
        *p = transform(p.map(f64::from)).map(|x| x as f32);
    }
    let rotated = NormalChart::new(&transformed, [1., 0., 0.]).unwrap();
    for coordinates in [[0.25, 0.4], [1., 1.], [1.4, 1.6]] {
        for depth in [-0.25, 0., 0.25] {
            let before = chart.lookup(coordinates, depth).unwrap();
            let after = rotated.lookup(coordinates, depth).unwrap();
            assert!(norm(minus(after.point, transform(before.point))) < 1e-11);
            assert!(norm(minus(after.baseline, transform(before.baseline))) < 1e-11);
            assert!(norm(minus(after.normal, rotate(before.normal))) < 1e-12);
            let inverse = rotated.inverse(transform(before.point)).unwrap();
            assert!(norm(minus(inverse.baseline, transform(before.baseline))) < 1e-11);
            assert!((inverse.signed_depth - depth).abs() < 1e-11);
            assert!(
                (inverse.coordinates[0] - coordinates[0])
                    .hypot(inverse.coordinates[1] - coordinates[1])
                    < 1e-11
            );
        }
    }
}

#[test]
fn shared_edge_normal_chart_is_consistent_without_ignoring_adjacent_hits() {
    let chart = NormalChart::new(&reference(0.04, 0.5), [0., 0., 1.]).unwrap();
    let forward = chart.lookup([1., 1.], 0.2).unwrap();
    let inverse = chart.inverse(forward.point).unwrap();
    assert!(norm(minus(inverse.normal, forward.normal)) < 1e-10);
    assert!(norm(minus(inverse.point, forward.point)) < 1e-10);
}

#[test]
fn projected_boundary_fixed_point_never_substitutes_for_inverse_root() {
    let chart = NormalChart::new(&reference(0., 0.5), [0., 0., 1.]).unwrap();
    assert!(chart.inverse([1.1, 0., 0.1]).is_err());
    assert!(chart.inverse([0., 0., 0.6]).is_err());
    assert!(chart.inverse([f64::NAN, 0., 0.]).is_err());
    assert!(chart.lookup([-0.1, 0.5], 0.).is_err());
}

#[test]
fn projected_boundary_backtracking_and_repeated_traversal_reject() {
    assert!(
        audit_boundary(
            &[[0., 0.], [2., 0.], [1., 0.], [2., 2.], [0., 2.]],
            0.1,
            1e-12
        )
        .is_err()
    );
    let repeated = [
        [0., 0.],
        [2., 0.],
        [2., 2.],
        [0., 2.],
        [0., 0.],
        [2., 0.],
        [2., 2.],
        [0., 2.],
    ];
    assert!(audit_boundary(&repeated, 0.1, 1e-12).is_err());
    assert!(
        audit_boundary(
            &[[0., 0.], [1., 0.], [2., 0.], [2., 2.], [0., 2.]],
            0.1,
            1e-12
        )
        .is_ok()
    );
}

#[test]
fn reference_polygon_hole_is_not_concatenated_into_disk_chart() {
    let mut mesh = PolyMesh::default();
    let ids = [
        [-2., -2., 0.],
        [2., -2., 0.],
        [2., 2., 0.],
        [-2., 2., 0.],
        [-1., -1., 0.],
        [-1., 1., 0.],
        [1., 1., 0.],
        [1., -1., 0.],
    ]
    .map(|p| add_vertex(&mut mesh, p).unwrap());
    let face = add_face(&mut mesh, ids.to_vec(), vec![[0.; 2]; 8], 0).unwrap();
    mesh.faces.get_mut(&face).unwrap().hole_starts = vec![4];
    mesh.faces.get_mut(&face).unwrap().hole_names = vec!["opening".into()];
    rebuild_edges(&mut mesh).unwrap();
    validate(&mesh).expect("the polygon-with-hole fixture must be valid before chart rejection");
    let reference = character_topology::ReferenceSurface {
        mesh,
        faces: vec![face],
        max_distance: 0.5,
    };
    let error = NormalChart::new(&reference, [0., 0., 1.]).err().unwrap();
    assert!(
        error
            .to_string()
            .contains("normal chart reference polygons cannot contain holes")
    );
}

#[test]
fn uncertifiable_high_curvature_and_reversed_graphs_reject() {
    assert!(NormalChart::new(&reference(0.5, 2.), [0., 0., 1.]).is_err());
    assert!(NormalChart::new(&reference(0.04, 0.5), [0., 0., -1.]).is_err());
    let mut marked = reference(0.04, 0.5);
    marked.mesh.edges.values_mut().next().unwrap().seam = true;
    assert!(NormalChart::new(&marked, [0., 0., 1.]).is_err());
}
