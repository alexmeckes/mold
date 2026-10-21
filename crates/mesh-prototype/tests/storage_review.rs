//! Parent review: all eight COW slots used, partial patches, and exact preservation.
use mesh_core::{Mesh, SplitRequest};
use mesh_gpu::{
    GpuContext,
    branches::{BranchEngine, BranchMode},
};

fn expected(base: &Mesh, requests: &[SplitRequest]) -> Mesh {
    requests.iter().fold(base.clone(), |m, &r| {
        mesh_reference::split_edges(&m, &[r]).unwrap()
    })
}

#[test]
fn four_disjoint_interior_splits_fill_eight_private_patches() {
    let gpu = GpuContext::new().expect("storage review requires a real GPU");
    let mut mesh = mesh_reference::grid(8, 8);
    mesh.positions[0][2] = -0.0;
    mesh.corner_uvs[10][0] = [f32::from_bits(1), -0.0];
    let requests: Vec<_> = [(0, 0), (3, 2), (6, 5), (7, 7)]
        .into_iter()
        .map(|(x, y)| {
            let bottom_left = y * 9 + x;
            SplitRequest {
                edge: [bottom_left, bottom_left + 10],
                t: 0.25,
            }
        })
        .collect();
    let want = expected(&mesh, &requests);
    for patch_size in [1, 3, 64] {
        let engine = BranchEngine::new(&gpu, &mesh, patch_size).unwrap();
        for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
            let mut batch = engine
                .evaluate(&gpu, mode, &[requests.clone(), vec![], requests.clone()])
                .unwrap();
            let outputs = batch.download(&gpu).unwrap();
            assert_eq!(
                outputs,
                vec![Some(want.clone()), Some(mesh.clone()), Some(want.clone())]
            );
            // Numeric equality hides signed-zero changes; verify preserved words separately.
            for out in outputs.iter().flatten() {
                for (a, b) in out.positions[..mesh.positions.len()]
                    .iter()
                    .flatten()
                    .zip(mesh.positions.iter().flatten())
                {
                    assert_eq!(a.to_bits(), b.to_bits());
                }
                for (a, b) in out.corner_uvs[10]
                    .iter()
                    .flatten()
                    .zip(mesh.corner_uvs[10].iter().flatten())
                {
                    assert_eq!(a.to_bits(), b.to_bits());
                }
            }
            let peak = batch.stats.peak_bytes;
            assert_eq!(batch.download(&gpu).unwrap(), outputs);
            assert_eq!(
                batch.stats.peak_bytes, peak,
                "peak is not cumulative transfer volume"
            );
        }
    }
}
