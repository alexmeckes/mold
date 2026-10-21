//! Independent integration checks added during review.
use mesh_core::{Mesh, SplitRequest, validate_mesh};
use mesh_gpu::GpuContext;

fn tetrahedron() -> Mesh {
    Mesh {
        positions: vec![
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
        ],
        triangles: vec![[0, 2, 1], [0, 1, 3], [1, 2, 3], [2, 0, 3]],
        // Different per-face coordinates deliberately create seams on every edge.
        corner_uvs: (0..4)
            .map(|f| {
                let offset = f as f32 * 4.0;
                [[offset, 0.0], [offset + 1.0, 0.0], [offset, 1.0]]
            })
            .collect(),
    }
}

fn assert_equivalent(actual: &Mesh, expected: &Mesh) {
    validate_mesh(actual).unwrap();
    assert_eq!(actual.positions.len(), expected.positions.len());
    assert_eq!(actual.triangles, expected.triangles);
    assert_eq!(actual.corner_uvs.len(), expected.corner_uvs.len());
    for (a, b) in actual
        .positions
        .iter()
        .flatten()
        .chain(actual.corner_uvs.iter().flatten().flatten())
        .zip(
            expected
                .positions
                .iter()
                .flatten()
                .chain(expected.corner_uvs.iter().flatten().flatten()),
        )
    {
        assert!((a - b).abs() <= 2e-6, "constructed value {a} != {b}");
    }
}

#[test]
fn closed_surface_all_edge_orientations_and_seams() {
    let gpu = GpuContext::new().expect("review requires a real GPU");
    let mesh = tetrahedron();
    validate_mesh(&mesh).unwrap();
    let base = gpu.upload(&mesh).unwrap();
    let edges = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];
    for edge in edges {
        for edge in [edge, [edge[1], edge[0]]] {
            let request = [SplitRequest { edge, t: 0.3 }];
            let expected = mesh_reference::split_edges(&mesh, &request).unwrap();
            let result = gpu.split_edges(&base, &request).unwrap();
            let actual = gpu.download(&result).unwrap();
            assert_equivalent(&actual, &expected);
            // Splits preserve old positions and faces outside the incident region exactly.
            for (a, b) in actual.positions[..mesh.positions.len()]
                .iter()
                .flatten()
                .zip(mesh.positions.iter().flatten())
            {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            for (i, face) in mesh.triangles.iter().enumerate() {
                if !edge.iter().all(|v| face.contains(v)) {
                    assert_eq!(actual.triangles[i], *face);
                    for (a, b) in actual.corner_uvs[i]
                        .iter()
                        .flatten()
                        .zip(mesh.corner_uvs[i].iter().flatten())
                    {
                        assert_eq!(a.to_bits(), b.to_bits());
                    }
                }
            }
            assert_eq!(gpu.download(&base).unwrap(), mesh);
        }
    }
}

#[test]
fn rejected_conflict_does_not_modify_existing_branch() {
    let gpu = GpuContext::new().expect("review requires a real GPU");
    let mesh = tetrahedron();
    let base = gpu.upload(&mesh).unwrap();
    let request = [SplitRequest {
        edge: [0, 1],
        t: 0.4,
    }];
    let branch = gpu.split_edges(&base, &request).unwrap();
    let before = gpu.download(&branch).unwrap();
    // These are distinct edges with overlapping incident faces.
    let conflict = [
        SplitRequest {
            edge: [0, 4],
            t: 0.5,
        },
        SplitRequest {
            edge: [0, 2],
            t: 0.5,
        },
    ];
    assert!(gpu.split_edges(&branch, &conflict).is_err());
    assert_eq!(gpu.download(&branch).unwrap(), before);
    assert_eq!(gpu.download(&base).unwrap(), mesh);
    // A subsequent valid edit must still work after the failed dispatch.
    let request = [SplitRequest {
        edge: [0, 4],
        t: 0.5,
    }];
    let next = gpu.split_edges(&branch, &request).unwrap();
    assert_equivalent(
        &gpu.download(&next).unwrap(),
        &mesh_reference::split_edges(&before, &request).unwrap(),
    );
}
