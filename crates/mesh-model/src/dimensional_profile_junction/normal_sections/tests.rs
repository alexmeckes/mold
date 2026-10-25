use super::*;
#[test]
fn station_delta_preserves_longitudinal_drift_and_floor_residual() {
    let mut frame = SectionFrame {
        midpoint: [0., 0.],
        transverse: [1., 0.],
        outward: [0., 1.],
        source: vec![(0.3, -0.5, 0)],
        targets: vec![[0.3, -0.5]],
        samples: vec![],
    };
    let coordinates = [0.42, -2.7];
    let depth = -0.53;
    assert_eq!(
        transport_delta(coordinates, depth, &frame, 0, 1.),
        (coordinates, depth)
    );
    frame.targets[0] = [0.5, -0.6];
    let (moved, h) = transport_delta(coordinates, depth, &frame, 0, 0.5);
    assert!((moved[0] - 0.52).abs() < 1e-14);
    assert_eq!(moved[1], coordinates[1]);
    assert!((h + 0.58).abs() < 1e-14);
    assert!((moved[0] - (frame.source[0].0 + 0.1) - 0.12).abs() < 1e-14);
    assert!((h - (-0.55) - (-0.03)).abs() < 1e-14);
}

fn strip_grid() -> (PolyMesh, Vec<FaceId>, [[VertexId; 3]; 3]) {
    let mut mesh = PolyMesh::default();
    let mut rows = [[VertexId(0); 3]; 3];
    for (y, row) in rows.iter_mut().enumerate() {
        for (x, v) in row.iter_mut().enumerate() {
            *v = add_vertex(&mut mesh, [x as f32, y as f32, 0.]).unwrap();
        }
    }
    let mut faces = Vec::new();
    for y in 0..2 {
        for x in 0..2 {
            faces.push(
                add_face(
                    &mut mesh,
                    vec![
                        rows[y][x],
                        rows[y][x + 1],
                        rows[y + 1][x + 1],
                        rows[y + 1][x],
                    ],
                    vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                    0,
                )
                .unwrap(),
            );
        }
    }
    (mesh, faces, rows)
}

#[test]
fn opposite_quad_strips_preserve_station_orientation() {
    let (mesh, faces, rows) = strip_grid();
    let sentinel = VertexId(u64::MAX);
    let labels = route_mouth_stations(&mesh, &faces, &[rows[0].to_vec()], sentinel).unwrap();
    for row in rows {
        for (station, v) in row.into_iter().enumerate() {
            assert_eq!(labels[&v], Some((0, station)));
        }
    }
    let reversed = route_mouth_stations(
        &mesh,
        &faces,
        &[rows[0].into_iter().rev().collect()],
        sentinel,
    )
    .unwrap();
    for row in rows {
        for (physical_station, v) in row.into_iter().enumerate() {
            assert_eq!(reversed[&v], Some((0, 2 - physical_station)));
        }
    }
}

#[test]
fn station_propagation_stops_before_center_adjacent_faces() {
    let (mesh, faces, rows) = strip_grid();
    let labels = route_mouth_stations(&mesh, &faces, &[rows[0].to_vec()], rows[2][1]).unwrap();
    for row in &rows[..2] {
        for (station, &v) in row.iter().enumerate() {
            assert_eq!(labels[&v], Some((0, station)));
        }
    }
    for v in rows[2] {
        assert!(
            !labels.contains_key(&v),
            "center-adjacent opposite edge must not receive a station"
        );
    }
}

#[test]
fn conflicting_branch_labels_are_unclaimed_instead_of_averaged() {
    let (mesh, faces, rows) = strip_grid();
    let labels = route_mouth_stations(
        &mesh,
        &faces,
        &[rows[0].to_vec(), rows[2].to_vec()],
        VertexId(u64::MAX),
    )
    .unwrap();
    for row in rows {
        for v in row {
            assert_eq!(labels[&v], None);
        }
    }
}

#[test]
fn band_routes_reject_nonquads_and_holes_before_propagation() {
    let (mut mesh, faces, rows) = strip_grid();
    let original = mesh.faces[&faces[0]].clone();
    mesh.faces.get_mut(&faces[0]).unwrap().vertices.pop();
    assert!(route_mouth_stations(&mesh, &faces, &[rows[0].to_vec()], VertexId(u64::MAX)).is_err());
    mesh.faces.insert(faces[0], original);
    mesh.faces.get_mut(&faces[0]).unwrap().hole_starts.push(2);
    assert!(route_mouth_stations(&mesh, &faces, &[rows[0].to_vec()], VertexId(u64::MAX)).is_err());
}

#[test]
fn explicit_band_validation_rejects_mixed_signed_normal_relief() {
    let bands = PhysicalBands {
        spans: [
            [0, 1],
            [1, 2],
            [2, 3],
            [3, 3],
            [3, 5],
            [5, 5],
            [5, 6],
            [6, 7],
            [7, 8],
        ],
    };
    let row = [
        (-1.5, 0.),
        (-1.25, 0.),
        (-1., 0.),
        (-0.6, -0.45),
        (0., -0.45),
        (0.6, -0.45),
        (1., 0.),
        (1.25, 0.),
        (1.5, 0.),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (x, h))| (x, h, i))
    .collect::<Vec<_>>();
    for sign in [1., -1.] {
        let mut row = row
            .iter()
            .map(|&(x, h, i)| (x, h * sign, i))
            .collect::<Vec<_>>();
        let p = Incoming {
            bands: Some(bands.clone()),
            boundary_start: 0,
            boundary_count: 9,
            width: 2.,
            depth: 0.45 * sign,
            shoulder_radius: 0.1,
            blend_length: 1.,
        };
        assert!(sections::band_targets(&row, &bands, &p, 1e-5).is_ok());
        row[0].1 = sign * 1e-3;
        assert!(
            sections::band_targets(&row, &bands, &p, 1e-5)
                .unwrap_err()
                .to_string()
                .contains("opposes")
        );
    }
}
