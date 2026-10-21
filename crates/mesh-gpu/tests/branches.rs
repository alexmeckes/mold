use mesh_core::SplitRequest;
use mesh_gpu::{
    GpuContext,
    branches::{BranchEngine, BranchMode},
};
#[test]
fn parallel_dependent_patches_match_dense_and_reference() {
    let ctx = GpuContext::new().unwrap();
    let m = mesh_reference::seam_fixture();
    let nv = m.positions.len() as u32;
    let engine = BranchEngine::new(&ctx, &m, 2).unwrap();
    let rs = vec![
        SplitRequest {
            edge: [3, 0],
            t: 0.3,
        },
        SplitRequest {
            edge: [nv, 3],
            t: 0.4,
        },
    ];
    let mut expected = m.clone();
    for r in &rs {
        expected = mesh_reference::split_edges(&expected, &[*r]).unwrap();
    }
    for n in [1, 8, 32] {
        for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
            let mut reqs = vec![rs.clone(); n];
            if n > 1 {
                reqs[n - 1][0].edge = [1, 2];
            }
            let mut batch = engine.evaluate(&ctx, mode, &reqs).unwrap();
            let out = batch.download(&ctx).unwrap();
            let peak = batch.stats.peak_bytes;
            assert_eq!(batch.download(&ctx).unwrap(), out);
            assert_eq!(batch.stats.peak_bytes, peak);
            for actual in out.iter().take(if n > 1 { n - 1 } else { n }) {
                let a = actual.as_ref().unwrap();
                assert_eq!(a.triangles, expected.triangles);
                for (x, y) in a
                    .positions
                    .iter()
                    .flatten()
                    .zip(expected.positions.iter().flatten())
                {
                    assert!((x - y).abs() < 2e-6);
                }
                for (x, y) in a
                    .corner_uvs
                    .iter()
                    .flatten()
                    .flatten()
                    .zip(expected.corner_uvs.iter().flatten().flatten())
                {
                    assert!((x - y).abs() < 2e-6);
                }
            }
            if n > 1 {
                assert!(out[n - 1].is_none());
            }
        }
    }
    assert!(
        engine
            .evaluate(&ctx, BranchMode::SharedPatches, &vec![rs.clone(); 129])
            .is_err()
    );
    assert!(
        engine
            .evaluate(&ctx, BranchMode::SharedPatches, &[vec![rs[0]; 5]])
            .is_err()
    );
}
