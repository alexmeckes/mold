use mesh_core::SplitRequest;
use mesh_gpu::{
    GpuContext,
    branches::{BranchEngine, BranchMode},
};
#[test]
fn four_dependent_steps_large_patches_and_mixed_statuses() {
    let ctx = GpuContext::new().unwrap();
    let mesh = mesh_reference::seam_fixture();
    let nv = mesh.positions.len() as u32;
    let requests = vec![
        SplitRequest {
            edge: [3, 0],
            t: 0.3,
        },
        SplitRequest {
            edge: [nv, 3],
            t: 0.4,
        },
        SplitRequest {
            edge: [nv + 1, 3],
            t: 0.5,
        },
        SplitRequest {
            edge: [nv + 2, 3],
            t: 0.6,
        },
    ];
    let mut expected = mesh.clone();
    for r in &requests {
        expected = mesh_reference::split_edges(&expected, &[*r]).unwrap();
    }
    for ps in [1, 2, 128, 256] {
        let engine = BranchEngine::new(&ctx, &mesh, ps).unwrap();
        for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
            let bad = vec![SplitRequest {
                edge: [u32::MAX, 0],
                t: 0.5,
            }];
            let missing = vec![SplitRequest {
                edge: [1, 2],
                t: 0.5,
            }];
            let mut batch = engine
                .evaluate(
                    &ctx,
                    mode,
                    &[requests.clone(), bad, vec![], missing, requests.clone()],
                )
                .unwrap();
            assert_eq!(batch.statuses[0], 0);
            assert_eq!(batch.statuses[1], 8);
            assert_eq!(batch.statuses[2], 0);
            assert_eq!(batch.statuses[3], 2);
            assert_eq!(batch.statuses[4], 0);
            let out = batch.download(&ctx).unwrap();
            assert!(out[1].is_none());
            assert!(out[3].is_none());
            assert_eq!(out[2].as_ref().unwrap(), &mesh);
            for i in [0, 4] {
                let m = out[i].as_ref().unwrap();
                assert_eq!(m.triangles, expected.triangles);
                for (a, b) in m
                    .positions
                    .iter()
                    .flatten()
                    .zip(expected.positions.iter().flatten())
                {
                    assert!((a - b).abs() < 2e-6);
                }
                for (a, b) in m
                    .corner_uvs
                    .iter()
                    .flatten()
                    .flatten()
                    .zip(expected.corner_uvs.iter().flatten().flatten())
                {
                    assert!((a - b).abs() < 2e-6);
                }
            }
        }
    }
}
