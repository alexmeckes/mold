use mesh_core::{ScorePolicy, SplitRequest, ValidationMode};
use mesh_gpu::{
    GpuContext,
    branches::{
        BranchEngine, BranchLookup, BranchMode, BranchSchedule, WinnerOutcome, WinnerRunOptions,
        WinnerTiming,
    },
};
fn options(policy: ScorePolicy, lookup: BranchLookup) -> WinnerRunOptions {
    WinnerRunOptions {
        schedule: BranchSchedule::FixedFour,
        lookup,
        target: [0.125, 0.25, 0.125],
        score_policy: policy,
        timing: WinnerTiming::Normal,
        validation_mode: ValidationMode::ChangedRegion,
    }
}
#[test]
fn reusable_workspace_resets_every_lifecycle_and_checks_identity() {
    let ctx = GpuContext::new().unwrap();
    let mesh = mesh_reference::grid(2, 2);
    let engine = BranchEngine::new(&ctx, &mesh, 2).unwrap();
    let sibling = BranchEngine::new(&ctx, &mesh, 2).unwrap();
    let success = vec![vec![SplitRequest {
        edge: [0, 1],
        t: 0.5,
    }]];
    for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
        for policy in [
            ScorePolicy::LatestVertexDistance,
            ScorePolicy::BrushField {
                inverse_radius_squared: 0.75,
            },
        ] {
            let mut workspace = engine
                .create_winner_workspace(&ctx, mode, 2, policy)
                .unwrap();
            assert!(workspace.setup_ms() >= 0.);
            assert!(workspace.allocated_bytes() > 0);
            assert_eq!(workspace.branch_capacity(), 2);
            for lookup in [BranchLookup::IndexedIncidence, BranchLookup::FaceScan] {
                let opts = options(policy, lookup);
                assert!(
                    sibling
                        .evaluate_winner_reusing(&ctx, &mut workspace, &success, opts)
                        .is_err()
                );
                assert!(
                    engine
                        .evaluate_winner_reusing(
                            &ctx,
                            &mut workspace,
                            &vec![success[0].clone(); 3],
                            opts
                        )
                        .is_err()
                );
                assert!(
                    engine
                        .evaluate_winner_reusing(
                            &ctx,
                            &mut workspace,
                            &[vec![success[0][0]; 5]],
                            opts
                        )
                        .is_err()
                );
                let wrong = match policy {
                    ScorePolicy::LatestVertexDistance => ScorePolicy::BrushField {
                        inverse_radius_squared: 1.,
                    },
                    _ => ScorePolicy::LatestVertexDistance,
                };
                assert!(
                    engine
                        .evaluate_winner_reusing(
                            &ctx,
                            &mut workspace,
                            &success,
                            options(wrong, lookup)
                        )
                        .is_err()
                );
                assert!(!workspace.is_poisoned());
                assert!(
                    engine
                        .evaluate_winner_reusing(&ctx, &mut workspace, &[], opts)
                        .is_err()
                );
                assert!(!workspace.is_poisoned());
                for repeat in 0..3 {
                    let request = if repeat % 2 == 0 {
                        &success[..]
                    } else {
                        &vec![success[0].clone(); 2][..]
                    };
                    let actual = engine
                        .evaluate_winner_reusing(&ctx, &mut workspace, request, opts)
                        .unwrap();
                    let fresh = engine
                        .evaluate_winner_with_policy(
                            &ctx,
                            mode,
                            lookup,
                            request,
                            opts.target,
                            policy,
                        )
                        .unwrap()
                        .download_winner_with_options(&ctx, opts.timing, opts.validation_mode)
                        .unwrap();
                    assert_eq!(actual.mesh(), fresh.mesh());
                    assert_eq!(actual.branch_index(), fresh.branch_index());
                    assert_eq!(actual.score(), fresh.score());
                    assert!(actual.stats().reused_workspace);
                    assert_eq!(actual.stats().buffer_allocations, 0);
                    assert_eq!(actual.stats().bind_group_creations, 0);
                    assert_eq!(actual.stats().encoder_creations, 4);
                    assert_eq!(actual.stats().submissions, 4);
                    assert_eq!(
                        actual.stats().compute_passes,
                        if matches!(policy, ScorePolicy::BrushField { .. }) {
                            18
                        } else {
                            15
                        }
                    );
                    assert_eq!(
                        actual.stats().peak_bytes,
                        engine.base_bytes() + workspace.allocated_bytes()
                    );
                    let none = engine
                        .evaluate_winner_reusing(&ctx, &mut workspace, &[vec![]], opts)
                        .unwrap();
                    assert!(matches!(none, WinnerOutcome::NoWinner { .. }));
                    assert_eq!(none.stats().geometry_readback_bytes, 0);
                    assert_eq!(none.stats().validation_calls, 0);
                }
            }
        }
    }
    let tiny = mesh_core::Mesh {
        positions: vec![
            [1., 0., 0.],
            [f32::from_bits(1f32.to_bits() + 1), 0., 0.],
            [0., 1., 0.],
        ],
        triangles: vec![[0, 1, 2]],
        corner_uvs: vec![[[0.; 2]; 3]],
    };
    let tiny_engine = BranchEngine::new(&ctx, &tiny, 1).unwrap();
    for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
        for policy in [
            ScorePolicy::LatestVertexDistance,
            ScorePolicy::BrushField {
                inverse_radius_squared: 0.75,
            },
        ] {
            let mut workspace = tiny_engine
                .create_winner_workspace(&ctx, mode, 1, policy)
                .unwrap();
            for lookup in [BranchLookup::FaceScan, BranchLookup::IndexedIncidence] {
                let opts = options(policy, lookup);
                let rejected = tiny_engine
                    .evaluate_winner_reusing(
                        &ctx,
                        &mut workspace,
                        &[vec![SplitRequest {
                            edge: [0, 1],
                            t: 0.5,
                        }]],
                        opts,
                    )
                    .unwrap();
                assert!(matches!(rejected, WinnerOutcome::Rejected { .. }));
                assert!(rejected.mesh().is_none());
                assert!(!workspace.is_poisoned());
                let accepted = tiny_engine
                    .evaluate_winner_reusing(
                        &ctx,
                        &mut workspace,
                        &[vec![SplitRequest {
                            edge: [0, 2],
                            t: 0.5,
                        }]],
                        opts,
                    )
                    .unwrap();
                assert!(accepted.mesh().is_some());
                assert!(!workspace.is_poisoned());
            }
        }
    }
    let other = GpuContext::new().unwrap();
    let mut workspace = engine
        .create_winner_workspace(
            &ctx,
            BranchMode::SharedPatches,
            1,
            ScorePolicy::LatestVertexDistance,
        )
        .unwrap();
    assert!(
        engine
            .evaluate_winner_reusing(
                &other,
                &mut workspace,
                &success,
                options(
                    ScorePolicy::LatestVertexDistance,
                    BranchLookup::IndexedIncidence
                )
            )
            .is_err()
    );
    assert!(
        engine
            .evaluate_winner_reusing(
                &ctx,
                &mut workspace,
                &success,
                options(
                    ScorePolicy::LatestVertexDistance,
                    BranchLookup::IndexedIncidence
                )
            )
            .unwrap()
            .mesh()
            .is_some()
    );
}
#[test]
fn profiled_fresh_and_reused_calls_report_passes_and_reset_queries() {
    let ctx = GpuContext::new_with_profiling(true).unwrap();
    let mesh = mesh_reference::grid(2, 2);
    let engine = BranchEngine::new(&ctx, &mesh, 2).unwrap();
    let policy = ScorePolicy::BrushField {
        inverse_radius_squared: 0.75,
    };
    let opts = options(policy, BranchLookup::IndexedIncidence);
    let success = vec![vec![SplitRequest {
        edge: [0, 1],
        t: 0.5,
    }]];
    let mut workspace = engine
        .create_winner_workspace(&ctx, BranchMode::SharedPatches, 2, policy)
        .unwrap();
    for _ in 0..2 {
        let actual = engine
            .evaluate_winner_reusing(&ctx, &mut workspace, &success, opts)
            .unwrap();
        let profile = actual.stats().device_profile.as_ref().unwrap();
        assert_eq!(profile.status, ctx.timestamp_status());
        if profile.status == mesh_gpu::profiling::TimestampStatus::Available {
            assert_eq!(profile.query_count, 36);
            assert_eq!(profile.phases.len(), 18);
            assert!(
                profile
                    .phases
                    .iter()
                    .all(|p| p.valid == p.milliseconds.is_some()
                        && p.milliseconds.is_none_or(|ms| ms.is_finite() && ms >= 0.)
                        && p.valid == p.invalid_reason.is_none())
            );
        }
        let none = engine
            .evaluate_winner_reusing(&ctx, &mut workspace, &[vec![]], opts)
            .unwrap();
        assert!(matches!(none, WinnerOutcome::NoWinner { .. }));
    }
    let fresh = engine
        .evaluate_winner_with_policy(
            &ctx,
            BranchMode::SharedPatches,
            opts.lookup,
            &success,
            opts.target,
            policy,
        )
        .unwrap()
        .download_winner_with_options(&ctx, opts.timing, opts.validation_mode)
        .unwrap();
    assert!(fresh.stats().device_profile.is_some());
    assert!(!fresh.stats().reused_workspace);
}

#[test]
fn active_schedule_matches_fixed_for_zero_through_four_dependent_steps() {
    let ctx = GpuContext::new().unwrap();
    let source = mesh_reference::grid(2, 2);
    let engine = BranchEngine::new(&ctx, &source, 2).unwrap();
    let nv = source.positions.len() as u32;
    for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
        for lookup in [BranchLookup::FaceScan, BranchLookup::IndexedIncidence] {
            for policy in [
                ScorePolicy::LatestVertexDistance,
                ScorePolicy::BrushField {
                    inverse_radius_squared: 0.75,
                },
            ] {
                let mut workspace = engine
                    .create_winner_workspace(&ctx, mode, 2, policy)
                    .unwrap();
                for steps in 0..=4 {
                    let program: Vec<_> = (0..steps)
                        .map(|step| SplitRequest {
                            edge: if step == 0 {
                                [0, 1]
                            } else {
                                [0, nv + step as u32 - 1]
                            },
                            t: 0.5,
                        })
                        .collect();
                    let requests = vec![
                        program,
                        vec![
                            SplitRequest {
                                edge: [0, 0],
                                t: 0.5
                            };
                            steps
                        ],
                    ];
                    let fixed_options = options(policy, lookup);
                    let mut active_options = fixed_options;
                    active_options.schedule = BranchSchedule::ActiveSteps;
                    let fixed = engine
                        .evaluate_winner_reusing(&ctx, &mut workspace, &requests, fixed_options)
                        .unwrap();
                    let active = engine
                        .evaluate_winner_reusing(&ctx, &mut workspace, &requests, active_options)
                        .unwrap();
                    let fresh = engine
                        .evaluate_winner_with_policy(
                            &ctx,
                            mode,
                            lookup,
                            &requests,
                            fixed_options.target,
                            policy,
                        )
                        .unwrap()
                        .download_winner_with_options(
                            &ctx,
                            fixed_options.timing,
                            fixed_options.validation_mode,
                        )
                        .unwrap();
                    assert_eq!(active.branch_index(), fixed.branch_index());
                    assert_eq!(active.mesh(), fixed.mesh());
                    assert_eq!(active.score(), fixed.score());
                    assert_eq!(active.branch_index(), fresh.branch_index());
                    assert_eq!(active.mesh(), fresh.mesh());
                    assert_eq!(active.score(), fresh.score());
                    assert_eq!(active.stats().schedule, BranchSchedule::ActiveSteps);
                    assert_eq!(active.stats().mutation_rounds, steps as u32);
                    assert_eq!(fixed.stats().mutation_rounds, 4);
                    let scoring = if matches!(policy, ScorePolicy::BrushField { .. }) {
                        4
                    } else {
                        1
                    };
                    assert_eq!(
                        active.stats().compute_passes,
                        1 + 3 * steps as u32 + scoring + u32::from(steps > 0)
                    );
                    assert_eq!(active.stats().dispatches, active.stats().compute_passes);
                }
            }
        }
    }
}
