use mesh_core::SplitRequest;
use mesh_gpu::{
    GpuContext,
    branches::{BranchEngine, BranchMode, WinnerOutcome},
};
use mesh_reference::prepared::{CpuWinnerOutcome, PreparedCpu};

// Cross-backend policy review, including four dependent edits and mixed program lengths.
#[test]
fn cpu_gpu_share_selection_and_publication_policy() {
    let ctx = GpuContext::new().unwrap();
    let source = mesh_reference::seam_fixture();
    let cpu = PreparedCpu::new(&source).unwrap();
    let mut program = vec![];
    let mut expected = source.clone();
    for step in 0..4 {
        let request = SplitRequest {
            edge: if step == 0 {
                [3, 0]
            } else {
                [3, (source.positions.len() + step - 1) as u32]
            },
            t: 0.5,
        };
        program.push(request);
        expected = mesh_reference::split_edges(&expected, &[request]).unwrap();
    }
    let target = *expected.positions.last().unwrap();
    let mut candidates = vec![vec![]; 128];
    candidates[0] = vec![SplitRequest {
        edge: [0, 1],
        t: f32::NAN,
    }];
    candidates[1] = vec![SplitRequest {
        edge: [1, 2],
        t: 0.5,
    }];
    candidates[2] = program[..2].to_vec();
    candidates[126] = program.clone();
    candidates[127] = program;
    for patch_size in [1, 3, 256] {
        let gpu = BranchEngine::new(&ctx, &source, patch_size).unwrap();
        for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
            let c = cpu.winner(&candidates, target).unwrap();
            let g = gpu
                .evaluate_winner(&ctx, mode, &candidates, target)
                .unwrap()
                .download_winner(&ctx)
                .unwrap();
            assert_eq!(c.selected_index, Some(126));
            assert_eq!(g.branch_index(), c.selected_index);
            assert_eq!(g.score(), c.selected_score);
            let CpuWinnerOutcome::Accepted(cmesh) = c.outcome else {
                panic!("CPU winner not accepted")
            };
            assert_eq!(cmesh, expected);
            assert_eq!(g.mesh(), Some(&expected));
            assert_eq!(g.stats().materialization_calls, 1);
            assert_eq!(g.stats().validation_calls, 1);
            assert_eq!(c.counters.full_mesh_materializations, 1);
            assert_eq!(c.counters.full_validations, 1);
            let no_winner = &candidates[..2];
            let c = cpu.winner(no_winner, target).unwrap();
            let g = gpu
                .evaluate_winner(&ctx, mode, no_winner, target)
                .unwrap()
                .download_winner(&ctx)
                .unwrap();
            assert!(matches!(c.outcome, CpuWinnerOutcome::None));
            assert!(matches!(g, WinnerOutcome::NoWinner { .. }));
            assert_eq!(c.counters.full_validations, 0);
            assert_eq!(g.stats().validation_calls, 0);
            assert_eq!(g.stats().geometry_readback_bytes, 0);
        }
    }
    let narrow = mesh_core::Mesh {
        positions: vec![
            [1., 0., 0.],
            [f32::from_bits(1f32.to_bits() + 1), 0., 0.],
            [0., 1., 0.],
        ],
        triangles: vec![[0, 1, 2]],
        corner_uvs: vec![[[0.; 2]; 3]],
    };
    let rs = vec![
        vec![SplitRequest {
            edge: [0, 1],
            t: 0.5,
        }],
        vec![SplitRequest {
            edge: [0, 2],
            t: 0.5,
        }],
    ];
    let cpu = PreparedCpu::new(&narrow).unwrap();
    let gpu = BranchEngine::new(&ctx, &narrow, 1).unwrap();
    for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
        let c = cpu.winner(&rs, [1., 0., 0.]).unwrap();
        let g = gpu
            .evaluate_winner(&ctx, mode, &rs, [1., 0., 0.])
            .unwrap()
            .download_winner(&ctx)
            .unwrap();
        assert_eq!(c.selected_index, Some(0));
        assert_eq!(g.branch_index(), c.selected_index);
        assert!(matches!(c.outcome, CpuWinnerOutcome::RejectedWinner(_)));
        assert!(matches!(g, WinnerOutcome::Rejected { .. }));
        assert_eq!(c.counters.full_validations, 1);
        assert_eq!(g.stats().validation_calls, 1);
    }
}
