use mesh_core::{Mesh, ScorePolicy, SplitRequest, ValidationMode, materialized_score};
use mesh_gpu::{
    GpuContext,
    branches::{BranchEngine, BranchLookup, BranchMode, WinnerOutcome, WinnerTiming},
};
fn requests(mesh: &Mesh, edge: [u32; 2]) -> Vec<Vec<SplitRequest>> {
    [0.25, 0.5, 0.75]
        .into_iter()
        .map(|t| {
            vec![
                SplitRequest { edge, t },
                SplitRequest {
                    edge: [edge[0], mesh.positions.len() as u32],
                    t: 0.5,
                },
            ]
        })
        .collect()
}
#[test]
fn parallel_surface_scores_match_materialized_objective_and_keep_one_output() {
    let ctx = GpuContext::new().unwrap();
    let policy = ScorePolicy::BrushField {
        inverse_radius_squared: 0.75,
    };
    // 128 base faces exercises full tiles, a partial tile and appended faces.
    for (mesh, edge) in [
        (mesh_reference::grid(8, 8), [0, 1]),
        (mesh_reference::seam_fixture(), [3, 0]),
    ] {
        let engine = BranchEngine::new(&ctx, &mesh, 2).unwrap();
        let programs = requests(&mesh, edge);
        let mut expected = vec![];
        for program in &programs {
            let mut m = mesh.clone();
            for request in program {
                m = mesh_reference::split_edges(&m, &[*request]).unwrap();
            }
            expected.push(m);
        }
        for storage in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
            for lookup in [BranchLookup::FaceScan, BranchLookup::IndexedIncidence] {
                for index in 0..programs.len() {
                    let target = *expected[index].positions.last().unwrap();
                    let winner = engine
                        .evaluate_winner_with_policy(
                            &ctx, storage, lookup, &programs, target, policy,
                        )
                        .unwrap()
                        .download_winner_with_options(
                            &ctx,
                            WinnerTiming::Normal,
                            ValidationMode::ChangedRegion,
                        )
                        .unwrap();
                    assert_eq!(winner.branch_index(), Some(index));
                    assert!(winner.score().unwrap().abs() <= 1e-12);
                    assert_eq!(winner.mesh(), Some(&expected[index]));
                    assert_eq!(winner.stats().compact_readback_bytes, 16);
                    assert_eq!(winner.stats().materialization_calls, 1);
                    assert_eq!(winner.stats().validation_calls, 1);
                    assert_eq!(winner.stats().score_policy, policy);
                    assert_eq!(
                        winner.stats().centroid_bytes,
                        mesh.triangles.len() as u64 * 12
                    );
                    let tiles = (mesh.triangles.len() + 8).div_ceil(64);
                    assert_eq!(
                        winner.stats().scoring_work_bytes,
                        ((mesh.triangles.len() + programs.len() * tiles + programs.len()) * 4)
                            as u64
                    );
                    assert_eq!(
                        winner.stats().scoring_dispatch_lanes,
                        (programs.len() * tiles * 64) as u64
                    );
                    let single = engine
                        .evaluate_winner_with_policy(
                            &ctx,
                            storage,
                            lookup,
                            &[programs[index].clone()],
                            target,
                            policy,
                        )
                        .unwrap()
                        .download_winner(&ctx)
                        .unwrap();
                    assert_eq!(
                        single.stats().geometry_readback_bytes,
                        winner.stats().geometry_readback_bytes
                    );
                }
                // Nonzero objective checks terms and reduction rather than only zero ranking.
                let target = [0.625, 0.75, 0.125];
                let score = engine
                    .evaluate_winner_with_policy(
                        &ctx,
                        storage,
                        lookup,
                        &[programs[0].clone()],
                        target,
                        policy,
                    )
                    .unwrap()
                    .download_winner(&ctx)
                    .unwrap()
                    .score()
                    .unwrap();
                let oracle = materialized_score(&expected[0], target, policy).unwrap();
                assert!(
                    (score - oracle).abs() <= 1e-7 + oracle.abs() * 1e-5,
                    "{score} vs {oracle}"
                );
            }
        }
        let ties = vec![programs[0].clone(); 8];
        let winner = engine
            .evaluate_winner_with_policy(
                &ctx,
                BranchMode::SharedPatches,
                BranchLookup::IndexedIncidence,
                &ties,
                [0.; 3],
                policy,
            )
            .unwrap()
            .download_winner(&ctx)
            .unwrap();
        assert_eq!(winner.branch_index(), Some(0));
        let mixed = vec![
            vec![SplitRequest {
                edge: [0, 0],
                t: 0.5,
            }],
            vec![],
            programs[1].clone(),
        ];
        let winner = engine
            .evaluate_winner_with_policy(
                &ctx,
                BranchMode::SharedPatches,
                BranchLookup::IndexedIncidence,
                &mixed,
                [0.; 3],
                policy,
            )
            .unwrap()
            .download_winner(&ctx)
            .unwrap();
        assert_eq!(winner.branch_index(), Some(2));
        let none = engine
            .evaluate_winner_with_policy(
                &ctx,
                BranchMode::SharedPatches,
                BranchLookup::IndexedIncidence,
                &mixed[..2],
                [0.; 3],
                policy,
            )
            .unwrap()
            .download_winner(&ctx)
            .unwrap();
        assert!(matches!(none, WinnerOutcome::NoWinner { .. }));
        assert_eq!(none.stats().geometry_readback_bytes, 0);
        assert_eq!(none.stats().validation_calls, 0);
        for r in [0., -1., f32::INFINITY, f32::NAN] {
            assert!(
                engine
                    .evaluate_winner_with_policy(
                        &ctx,
                        BranchMode::SharedPatches,
                        BranchLookup::IndexedIncidence,
                        &programs,
                        [0.; 3],
                        ScorePolicy::BrushField {
                            inverse_radius_squared: r
                        }
                    )
                    .is_err()
            );
        }
    }
}
#[test]
fn nonfinite_radial_intermediates_exclude_without_readback_or_validation() {
    let ctx = GpuContext::new().unwrap();
    let mesh = mesh_reference::grid(2, 2);
    let engine = BranchEngine::new(&ctx, &mesh, 2).unwrap();
    let programs = vec![vec![SplitRequest {
        edge: [0, 1],
        t: 0.5,
    }]];
    let winner = engine
        .evaluate_winner_with_policy(
            &ctx,
            BranchMode::SharedPatches,
            BranchLookup::IndexedIncidence,
            &programs,
            [f32::MAX; 3],
            ScorePolicy::BrushField {
                inverse_radius_squared: 1.,
            },
        )
        .unwrap()
        .download_winner(&ctx)
        .unwrap();
    assert!(matches!(winner, WinnerOutcome::NoWinner { .. }));
    assert_eq!(winner.stats().geometry_readback_bytes, 0);
    assert_eq!(winner.stats().validation_calls, 0);
}

#[test]
fn brush_rejection_and_prepared_centroid_overflow_preserve_legacy_policy() {
    let ctx = GpuContext::new().unwrap();
    let brush = ScorePolicy::BrushField {
        inverse_radius_squared: 1.,
    };
    let tiny = Mesh {
        positions: vec![
            [1., 0., 0.],
            [f32::from_bits(1f32.to_bits() + 1), 0., 0.],
            [0., 1., 0.],
        ],
        triangles: vec![[0, 1, 2]],
        corner_uvs: vec![[[0.; 2]; 3]],
    };
    let engine = BranchEngine::new(&ctx, &tiny, 1).unwrap();
    let programs = vec![
        vec![SplitRequest {
            edge: [0, 1],
            t: 0.5,
        }],
        vec![SplitRequest {
            edge: [0, 2],
            t: 0.5,
        }],
    ];
    for validation in [ValidationMode::Optimized, ValidationMode::ChangedRegion] {
        let winner = engine
            .evaluate_winner_with_policy(
                &ctx,
                BranchMode::SharedPatches,
                BranchLookup::IndexedIncidence,
                &programs,
                [1., 0., 0.],
                brush,
            )
            .unwrap()
            .download_winner_with_options(&ctx, WinnerTiming::Normal, validation)
            .unwrap();
        assert!(matches!(
            winner,
            WinnerOutcome::Rejected {
                branch_index: 0,
                ..
            }
        ));
        assert!(winner.mesh().is_none());
        assert_eq!(winner.stats().validation_calls, 1);
    }
    let extreme = Mesh {
        positions: vec![[f32::MAX, 0., 0.], [f32::MAX, 1., 0.], [f32::MAX, 0., 1.]],
        triangles: vec![[0, 1, 2]],
        corner_uvs: vec![[[0.; 2]; 3]],
    };
    let engine = BranchEngine::new(&ctx, &extreme, 1).unwrap();
    let programs = vec![vec![SplitRequest {
        edge: [0, 1],
        t: 0.5,
    }]];
    let latest = engine
        .evaluate_winner(
            &ctx,
            BranchMode::SharedPatches,
            &programs,
            [f32::MAX, 0.5, 0.],
        )
        .unwrap()
        .download_winner(&ctx)
        .unwrap();
    assert!(latest.mesh().is_some());
    assert_eq!(latest.score(), Some(0.));
    let winner = engine
        .evaluate_winner_with_policy(
            &ctx,
            BranchMode::SharedPatches,
            BranchLookup::IndexedIncidence,
            &programs,
            [f32::MAX, 0.5, 0.],
            brush,
        )
        .unwrap()
        .download_winner(&ctx)
        .unwrap();
    assert!(matches!(winner, WinnerOutcome::NoWinner { .. }));
    assert_eq!(winner.stats().geometry_readback_bytes, 0);
    let source = mesh_reference::grid(2, 2);
    let engine = BranchEngine::new(&ctx, &source, 1).unwrap();
    let winner = engine
        .evaluate_winner_with_policy(
            &ctx,
            BranchMode::SharedPatches,
            BranchLookup::IndexedIncidence,
            &programs,
            [10.; 3],
            ScorePolicy::BrushField {
                inverse_radius_squared: f32::MAX,
            },
        )
        .unwrap()
        .download_winner(&ctx)
        .unwrap();
    assert!(matches!(winner, WinnerOutcome::NoWinner { .. }));
    assert_eq!(winner.stats().validation_calls, 0);
}

#[test]
fn cached_dirty_masks_cover_both_halves_and_tile_boundaries() {
    let ctx = GpuContext::new().unwrap();
    let source = mesh_reference::grid(8, 8);
    let engine = BranchEngine::new(&ctx, &source, 2).unwrap();
    let policy = ScorePolicy::BrushField {
        inverse_radius_squared: 0.75,
    };
    let target = [0.625, 0.75, 0.125];
    for face in [0, 31, 32, 63, 64, 95, 96, 127] {
        let t = source.triangles[face];
        let program = vec![SplitRequest {
            edge: [t[0], t[1]],
            t: 0.5,
        }];
        let expected = mesh_reference::split_edges(&source, &program).unwrap();
        let oracle = materialized_score(&expected, target, policy).unwrap();
        for storage in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
            let winner = engine
                .evaluate_winner_with_policy(
                    &ctx,
                    storage,
                    BranchLookup::IndexedIncidence,
                    std::slice::from_ref(&program),
                    target,
                    policy,
                )
                .unwrap()
                .download_winner(&ctx)
                .unwrap();
            assert_eq!(winner.mesh(), Some(&expected));
            let score = winner.score().unwrap();
            assert!(
                (score - oracle).abs() <= 1e-7 + oracle.abs() * 1e-5,
                "face {face}: {score} vs {oracle}"
            );
        }
    }
}
