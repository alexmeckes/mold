//! Independent adjacency review: source incidence must be filtered through each branch's overlay.
use mesh_core::{Mesh, SplitRequest};
use mesh_gpu::{
    GpuContext,
    branches::{BranchEngine, BranchLookup, BranchMode, WinnerOutcome},
};
use mesh_reference::prepared::{CpuWinnerOutcome, PreparedCpu};

fn program(edges: &[[u32; 2]]) -> Vec<SplitRequest> {
    edges
        .iter()
        .map(|&edge| SplitRequest { edge, t: 0.5 })
        .collect()
}
fn reference(source: &Mesh, rs: &[SplitRequest]) -> Mesh {
    rs.iter().fold(source.clone(), |m, &r| {
        mesh_reference::split_edges(&m, &[r]).unwrap()
    })
}
fn check(
    ctx: &GpuContext,
    engine: &BranchEngine,
    cpu: &PreparedCpu,
    candidates: &[Vec<SplitRequest>],
    target: [f32; 3],
    expected: Option<&Mesh>,
) {
    let c = cpu.winner(candidates, target).unwrap();
    for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
        for lookup in [BranchLookup::IndexedIncidence, BranchLookup::FaceScan] {
            let g = engine
                .evaluate_winner_with_lookup(ctx, mode, lookup, candidates, target)
                .unwrap()
                .download_winner(ctx)
                .unwrap();
            assert_eq!(g.branch_index(), c.selected_index, "{mode:?} {lookup:?}");
            assert_eq!(g.score(), c.selected_score);
            match &c.outcome {
                CpuWinnerOutcome::None => assert!(matches!(g, WinnerOutcome::NoWinner { .. })),
                CpuWinnerOutcome::RejectedWinner(_) => {
                    assert!(matches!(g, WinnerOutcome::Rejected { .. }))
                }
                CpuWinnerOutcome::Accepted(m) => {
                    assert_eq!(g.mesh(), Some(m));
                    assert_eq!(Some(m), expected);
                }
            }
            assert_eq!(
                g.stats().validation_calls,
                c.counters.full_validations as u32
            );
            assert_eq!(
                g.stats().materialization_calls,
                c.counters.full_mesh_materializations as u32
            );
        }
    }
}
#[test]
fn indexed_overlay_handles_replaced_and_appended_neighbors() {
    let ctx = GpuContext::new().unwrap();
    let source = mesh_reference::seam_fixture();
    let before = source.clone();
    let cpu = PreparedCpu::new(&source).unwrap();
    let programs = [
        // The second edge has one replaced source face and one appended face.
        program(&[[0, 3], [4, 1], [3, 4], [3, 6]]),
        // Repeated replacement of the same source face, reversed initial orientation.
        program(&[[3, 0], [3, 4], [3, 5], [3, 6]]),
        // Original cached source incident face no longer contains [0,1]; appended does.
        program(&[[0, 3], [0, 1], [0, 5], [0, 6]]),
    ];
    for patch_size in [1, 3, 64, 256] {
        let engine = BranchEngine::new(&ctx, &source, patch_size).unwrap();
        for rs in &programs {
            // Each prefix independently validates topology and canonical face/corner order.
            for n in if patch_size == 3 { 1..=4 } else { 4..=4 } {
                let expected = reference(&source, &rs[..n]);
                let target = *expected.positions.last().unwrap();
                check(
                    &ctx,
                    &engine,
                    &cpu,
                    &[rs[..n].to_vec()],
                    target,
                    Some(&expected),
                );
            }
        }
    }
    assert_eq!(source, before);
}
#[test]
fn indexed_lookup_matches_scan_for_selection_failures_and_ties() {
    let ctx = GpuContext::new().unwrap();
    let source = mesh_reference::seam_fixture();
    let cpu = PreparedCpu::new(&source).unwrap();
    let engine = BranchEngine::new(&ctx, &source, 3).unwrap();
    let valid = program(&[[0, 3], [4, 1], [3, 4], [3, 6]]);
    let expected = reference(&source, &valid);
    let retired = program(&[[0, 3], [0, 3]]);
    let mut candidates = vec![retired.clone(); 128];
    candidates[0] = vec![];
    candidates[1] = program(&[[1, 2]]);
    candidates[2] = vec![SplitRequest {
        edge: [0, 1],
        t: f32::NAN,
    }];
    candidates[126] = valid.clone();
    candidates[127] = valid;
    let target = *expected.positions.last().unwrap();
    assert_eq!(
        cpu.winner(&candidates, target).unwrap().selected_index,
        Some(126)
    );
    check(&ctx, &engine, &cpu, &candidates, target, Some(&expected));
    check(&ctx, &engine, &cpu, &[vec![], retired], target, None);
    // Finite positions may yield nonfinite squared distance: no eligible winner.
    check(
        &ctx,
        &engine,
        &cpu,
        &[program(&[[0, 1]])],
        [f32::MAX; 3],
        None,
    );
    let narrow = Mesh {
        positions: vec![
            [1., 0., 0.],
            [f32::from_bits(1f32.to_bits() + 1), 0., 0.],
            [0., 1., 0.],
        ],
        triangles: vec![[0, 1, 2]],
        corner_uvs: vec![[[0.; 2]; 3]],
    };
    let cpu = PreparedCpu::new(&narrow).unwrap();
    let engine = BranchEngine::new(&ctx, &narrow, 1).unwrap();
    check(
        &ctx,
        &engine,
        &cpu,
        &[program(&[[0, 1]]), program(&[[0, 2]])],
        [1., 0., 0.],
        None,
    );
}

#[test]
fn indexed_source_table_extremes_and_full_overlay() {
    let ctx = GpuContext::new().unwrap();
    let empty = mesh_reference::grid(0, 0);
    let cpu = PreparedCpu::new(&empty).unwrap();
    let engine = BranchEngine::new(&ctx, &empty, 1).unwrap();
    check(
        &ctx,
        &engine,
        &cpu,
        &[vec![], program(&[[0, 1]])],
        [0.; 3],
        None,
    );
    let source = Mesh {
        positions: vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        triangles: vec![[0, 1, 2]],
        corner_uvs: vec![[[0., 0.], [1., 0.], [0., 1.]]],
    };
    let cpu = PreparedCpu::new(&source).unwrap();
    let engine = BranchEngine::new(&ctx, &source, 1).unwrap();
    for edge in [[0, 1], [1, 2]] {
        let rs = program(&[edge]);
        let expected = reference(&source, &rs);
        check(
            &ctx,
            &engine,
            &cpu,
            &[rs],
            *expected.positions.last().unwrap(),
            Some(&expected),
        );
    }
    let source = mesh_reference::grid(3, 3);
    let cpu = PreparedCpu::new(&source).unwrap();
    let engine = BranchEngine::new(&ctx, &source, 3).unwrap();
    // Four disjoint interior diagonals replace eight distinct original faces.
    let rs = program(&[[0, 5], [2, 7], [8, 13], [10, 15]]);
    let expected = reference(&source, &rs);
    check(
        &ctx,
        &engine,
        &cpu,
        &[rs],
        *expected.positions.last().unwrap(),
        Some(&expected),
    );
    // Absent pairs probe low, middle and high source-table insertion positions.
    check(
        &ctx,
        &engine,
        &cpu,
        &[program(&[[0, 2]]), program(&[[5, 7]]), program(&[[13, 15]])],
        [0.; 3],
        None,
    );
}
