use mesh_core::{Mesh, ValidationMode, validate_mesh, validate_mesh_with};

fn grid(n: u32) -> Mesh {
    let positions = (0..=n)
        .flat_map(|y| (0..=n).map(move |x| [x as f32, y as f32, 0.]))
        .collect();
    let mut triangles = vec![];
    for y in 0..n {
        for x in 0..n {
            let a = y * (n + 1) + x;
            triangles.extend([[a, a + 1, a + n + 2], [a, a + n + 2, a + n + 1]]);
        }
    }
    Mesh {
        positions,
        corner_uvs: vec![[[0.; 2]; 3]; triangles.len()],
        triangles,
    }
}

#[test]
fn globally_connected_surface_can_have_disconnected_vertex_fans() {
    let mut mesh = grid(4);
    // Identify distant boundary corners. The face adjacency graph remains
    // connected, but the two incident fans at vertex zero remain disconnected.
    // A DSU over whole faces instead of per-vertex corners would miss this.
    for triangle in &mut mesh.triangles {
        for v in triangle {
            if *v == 24 {
                *v = 0;
            }
        }
    }
    mesh.positions.pop();
    let reference = validate_mesh(&mesh).unwrap_err().to_string();
    assert!(reference.contains("disconnected vertex fan"), "{reference}");
    let optimized = validate_mesh_with(&mesh, ValidationMode::Optimized)
        .unwrap_err()
        .to_string();
    assert!(optimized.contains("disconnected vertex fan"), "{optimized}");
}

#[test]
fn disconnected_surfaces_are_valid_and_face_order_does_not_matter() {
    let mut mesh = grid(3);
    let second = grid(2);
    let offset = mesh.positions.len() as u32;
    mesh.positions
        .extend(second.positions.into_iter().map(|p| [p[0] + 10., p[1], 1.]));
    mesh.triangles
        .extend(second.triangles.into_iter().map(|t| t.map(|v| v + offset)));
    mesh.corner_uvs.extend(second.corner_uvs);
    for _ in 0..3 {
        validate_mesh(&mesh).unwrap();
        validate_mesh_with(&mesh, ValidationMode::Optimized).unwrap();
        mesh.triangles.reverse();
        mesh.corner_uvs.reverse();
        for (t, uv) in mesh.triangles.iter_mut().zip(&mut mesh.corner_uvs) {
            t.rotate_left(1);
            uv.rotate_left(1);
        }
    }
}
