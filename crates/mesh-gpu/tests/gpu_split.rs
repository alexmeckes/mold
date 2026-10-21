use mesh_core::{Mesh, SplitRequest, validate_mesh};
use mesh_gpu::GpuContext;
fn context() -> GpuContext {
    let gpu =
        GpuContext::new().expect("real GPU required: unavailable adapter is an unmet GPU gate");
    eprintln!("real GPU adapter: {:?}", gpu.adapter_info());
    gpu
}
fn compare(actual: &Mesh, expected: &Mesh) {
    assert_eq!(actual.triangles, expected.triangles);
    assert_eq!(actual.positions.len(), expected.positions.len());
    assert_eq!(actual.corner_uvs.len(), expected.corner_uvs.len());
    for (a, b) in actual
        .positions
        .iter()
        .flatten()
        .zip(expected.positions.iter().flatten())
    {
        assert!((a - b).abs() < 2e-6, "position {a} != {b}");
    }
    for (a, b) in actual
        .corner_uvs
        .iter()
        .flatten()
        .flatten()
        .zip(expected.corner_uvs.iter().flatten().flatten())
    {
        assert!((a - b).abs() < 2e-6, "UV {a} != {b}");
    }
    validate_mesh(actual).unwrap();
}
#[test]
fn resident_dependent_splits_seams_and_branch_isolation() {
    let gpu = context();
    let mesh = mesh_reference::seam_fixture();
    let base = gpu.upload(&mesh).unwrap();
    let edge = [3, 0];
    let req = [SplitRequest { edge, t: 0.3 }];
    let expected = mesh_reference::split_edges(&mesh, &req).unwrap();
    let candidate = gpu.split_edges(&base, &req).unwrap();
    compare(&gpu.download(&candidate).unwrap(), &expected);
    let req2 = [SplitRequest {
        edge: [edge[0], mesh.positions.len() as u32],
        t: 0.4,
    }];
    let expected2 = mesh_reference::split_edges(&expected, &req2).unwrap();
    let next = gpu.split_edges(&candidate, &req2).unwrap();
    compare(&gpu.download(&next).unwrap(), &expected2);
    assert_eq!(gpu.download(&base).unwrap(), mesh);
    compare(&gpu.download(&candidate).unwrap(), &expected);
    let sibling = gpu
        .split_edges(&base, &[SplitRequest { edge, t: 0.7 }])
        .unwrap();
    assert_ne!(gpu.download(&sibling).unwrap(), expected);
    assert!(
        gpu.split_edges(
            &base,
            &[
                SplitRequest {
                    edge: [0, 3],
                    t: 0.5
                },
                SplitRequest {
                    edge: [0, 1],
                    t: 0.5
                }
            ]
        )
        .is_err()
    );
    assert!(
        gpu.split_edges(
            &base,
            &[SplitRequest {
                edge: [0, 0],
                t: 0.5
            }]
        )
        .is_err()
    );
    assert!(gpu.split_edges(&base, &[req[0], req[0]]).is_err());
    assert_eq!(gpu.download(&base).unwrap(), mesh);
}
#[test]
fn independent_batch_empty_and_failures() {
    let gpu = context();
    let mesh = mesh_reference::grid(8, 8);
    let base = gpu.upload(&mesh).unwrap();
    let req = [
        SplitRequest {
            edge: [0, 1],
            t: 0.25,
        },
        SplitRequest {
            edge: [79, 80],
            t: 0.75,
        },
    ];
    let output = gpu.split_edges(&base, &req).unwrap();
    compare(
        &gpu.download(&output).unwrap(),
        &mesh_reference::split_edges(&mesh, &req).unwrap(),
    );
    let unchanged = gpu.split_edges(&base, &[]).unwrap();
    assert_eq!(gpu.download(&unchanged).unwrap(), mesh);
    assert!(
        gpu.split_edges(
            &base,
            &[SplitRequest {
                edge: [0, 80],
                t: 0.5
            }]
        )
        .is_err()
    );
    assert!(
        gpu.split_edges(
            &base,
            &[SplitRequest {
                edge: [0, 1],
                t: f32::NAN
            }]
        )
        .is_err()
    );
    assert!(gpu.split_edges(&base, &vec![req[0]; 4097]).is_err());
    let empty = Mesh {
        positions: vec![],
        triangles: vec![],
        corner_uvs: vec![],
    };
    let m = gpu.upload(&empty).unwrap();
    let m = gpu.split_edges(&m, &[]).unwrap();
    assert_eq!(gpu.download(&m).unwrap(), empty);
}

#[test]
fn preserved_bits_and_rounded_degenerate_rejection() {
    let gpu = context();
    let mut mesh = mesh_reference::grid(2, 2);
    mesh.positions[0][2] = -0.0;
    mesh.corner_uvs[6][0] = [f32::from_bits(1), -0.0];
    let base = gpu.upload(&mesh).unwrap();
    let out = gpu
        .split_edges(
            &base,
            &[SplitRequest {
                edge: [0, 1],
                t: 0.3,
            }],
        )
        .unwrap();
    let actual = gpu.download(&out).unwrap();
    for (a, b) in actual.positions[..mesh.positions.len()]
        .iter()
        .flatten()
        .zip(mesh.positions.iter().flatten())
    {
        assert_eq!(a.to_bits(), b.to_bits());
    }
    for (a, b) in actual.corner_uvs[6]
        .iter()
        .flatten()
        .zip(mesh.corner_uvs[6].iter().flatten())
    {
        assert_eq!(a.to_bits(), b.to_bits());
    }
    let tiny = Mesh {
        positions: vec![
            [1.0, 0.0, 0.0],
            [f32::from_bits(1.0f32.to_bits() + 1), 0.0, 0.0],
            [0.0, 1.0, 0.0],
        ],
        triangles: vec![[0, 1, 2]],
        corner_uvs: vec![[[0.0; 2]; 3]],
    };
    let resident = gpu.upload(&tiny).unwrap();
    let empty = gpu.split_edges(&resident, &[]).unwrap();
    assert_eq!(gpu.download(&empty).unwrap(), tiny);
    assert!(
        gpu.split_edges(
            &resident,
            &[SplitRequest {
                edge: [0, 1],
                t: 0.5
            }]
        )
        .is_err()
    );
    assert_eq!(gpu.download(&resident).unwrap(), tiny);
}
