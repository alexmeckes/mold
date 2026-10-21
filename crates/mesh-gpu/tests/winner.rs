use mesh_core::SplitRequest;
use mesh_gpu::{
    GpuContext,
    branches::{BranchEngine, BranchMode, WinnerOutcome},
};
#[test]
fn resident_selection_and_single_output() {
    let ctx = GpuContext::new().unwrap();
    let source = mesh_reference::seam_fixture();
    let original = source.clone();
    let engine = BranchEngine::new(&ctx, &source, 2).unwrap();
    let requests: Vec<_> = [0.25, 0.5, 0.75]
        .iter()
        .map(|&t| vec![SplitRequest { edge: [3, 0], t }])
        .collect();
    for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
        let mut bytes = 0;
        for index in 0..3 {
            let expected = mesh_reference::split_edges(&source, &requests[index]).unwrap();
            let target = *expected.positions.last().unwrap();
            let outcome = engine
                .evaluate_winner(&ctx, mode, &requests, target)
                .unwrap()
                .download_winner(&ctx)
                .unwrap();
            assert_eq!(outcome.branch_index(), Some(index));
            assert_eq!(outcome.score(), Some(0.));
            assert_eq!(outcome.mesh(), Some(&expected));
            assert_eq!(outcome.stats().compact_readback_bytes, 16);
            assert_eq!(outcome.stats().validation_calls, 1);
            bytes = outcome.stats().geometry_readback_bytes;
        }
        let ties = vec![requests[0].clone(); 32];
        let outcome = engine
            .evaluate_winner(&ctx, mode, &ties, [0.; 3])
            .unwrap()
            .download_winner(&ctx)
            .unwrap();
        assert_eq!(outcome.branch_index(), Some(0));
        assert_eq!(outcome.stats().geometry_readback_bytes, bytes);
        let mixed = vec![
            vec![SplitRequest {
                edge: [1, 2],
                t: 0.5,
            }],
            requests[1].clone(),
            vec![],
        ];
        let outcome = engine
            .evaluate_winner(&ctx, mode, &mixed, [0.; 3])
            .unwrap()
            .download_winner(&ctx)
            .unwrap();
        assert_eq!(outcome.branch_index(), Some(1));
        let none = engine
            .evaluate_winner(&ctx, mode, &[mixed[0].clone(), vec![]], [0.; 3])
            .unwrap()
            .download_winner(&ctx)
            .unwrap();
        assert!(matches!(none, WinnerOutcome::NoWinner { .. }));
        assert_eq!(none.stats().geometry_readback_bytes, 0);
        assert_eq!(none.stats().validation_calls, 0);
    }
    let overflow = engine
        .evaluate_winner(&ctx, BranchMode::SharedPatches, &requests, [f32::MAX; 3])
        .unwrap()
        .download_winner(&ctx)
        .unwrap();
    assert!(matches!(overflow, WinnerOutcome::NoWinner { .. }));
    assert_eq!(overflow.stats().geometry_readback_bytes, 0);
    assert_eq!(source, original);
    assert!(
        engine
            .evaluate_winner(
                &ctx,
                BranchMode::SharedPatches,
                &requests,
                [f32::NAN, 0., 0.]
            )
            .is_err()
    );
    let other = GpuContext::new().unwrap();
    assert!(
        engine
            .evaluate_winner(&other, BranchMode::SharedPatches, &requests, [0.; 3])
            .is_err()
    );
    assert!(
        engine
            .evaluate_winner(&ctx, BranchMode::SharedPatches, &requests, [0.; 3])
            .unwrap()
            .download_winner(&other)
            .is_err()
    );
}
#[test]
fn selected_invalid_mesh_is_rejected_without_fallback() {
    let ctx = GpuContext::new().unwrap();
    let mesh = mesh_core::Mesh {
        positions: vec![
            [1., 0., 0.],
            [f32::from_bits(1f32.to_bits() + 1), 0., 0.],
            [0., 1., 0.],
        ],
        triangles: vec![[0, 1, 2]],
        corner_uvs: vec![[[0.; 2]; 3]],
    };
    let engine = BranchEngine::new(&ctx, &mesh, 1).unwrap();
    for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
        let requests = vec![
            vec![SplitRequest {
                edge: [0, 1],
                t: 0.5,
            }],
            vec![SplitRequest {
                edge: [0, 2],
                t: 0.5,
            }],
        ];
        let outcome = engine
            .evaluate_winner(&ctx, mode, &requests, [1., 0., 0.])
            .unwrap()
            .download_winner(&ctx)
            .unwrap();
        assert!(matches!(
            outcome,
            WinnerOutcome::Rejected {
                branch_index: 0,
                ..
            }
        ));
        assert!(outcome.mesh().is_none());
        assert_eq!(outcome.stats().validation_calls, 1);
    }
}

#[test]
fn winner_preserves_untouched_float_words_and_finite_extreme_uvs() {
    let ctx = GpuContext::new().unwrap();
    let mut source = mesh_reference::grid(2, 2);
    source.positions[8][2] = f32::from_bits(1);
    source.positions[7][2] = -0.0;
    source.corner_uvs[6][0] = [f32::from_bits(1), -0.0];
    // Exercise the finite exponent guards on newly constructed UV values.
    for uv in &mut source.corner_uvs[..2] {
        for corner in uv {
            *corner = [f32::MAX, -f32::MAX];
        }
    }
    let original = source.clone();
    let engine = BranchEngine::new(&ctx, &source, 2).unwrap();
    let requests = vec![vec![SplitRequest {
        edge: [0, 1],
        t: 0.5,
    }]];
    for mode in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
        let outcome = engine
            .evaluate_winner(&ctx, mode, &requests, [0.; 3])
            .unwrap()
            .download_winner(&ctx)
            .unwrap();
        let actual = outcome
            .mesh()
            .expect("finite UV interpolation remains eligible");
        for (a, b) in actual.positions[..source.positions.len()]
            .iter()
            .flatten()
            .zip(source.positions.iter().flatten())
        {
            assert_eq!(a.to_bits(), b.to_bits());
        }
        for (a, b) in actual.corner_uvs[6]
            .iter()
            .flatten()
            .zip(source.corner_uvs[6].iter().flatten())
        {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }
    assert_eq!(source, original);
}

#[test]
fn winner_phase_timings_are_disjoint_and_no_winner_is_zero() {
    use mesh_gpu::branches::WinnerTiming;
    let ctx = GpuContext::new().unwrap();
    let source = mesh_reference::seam_fixture();
    let engine = BranchEngine::new(&ctx, &source, 2).unwrap();
    let requests = vec![vec![SplitRequest {
        edge: [3, 0],
        t: 0.5,
    }]];
    for timing in [WinnerTiming::Normal, WinnerTiming::Separated] {
        let out = engine
            .evaluate_winner(&ctx, BranchMode::SharedPatches, &requests, [0.; 3])
            .unwrap()
            .download_winner_with_timing(&ctx, timing)
            .unwrap();
        assert!(out.mesh().is_some());
        let stats = out.stats();
        let phases = [
            stats.materialize_submit_ms,
            stats.materialize_wait_ms,
            stats.geometry_readback_ms,
            stats.mesh_decode_ms,
            stats.validation_ms,
        ];
        assert!(phases.iter().all(|x| x.is_finite() && *x >= 0.));
        assert!(phases.iter().sum::<f64>() <= stats.materialize_ms);
        assert_eq!(stats.materialize_fenced, timing == WinnerTiming::Separated);
        if timing == WinnerTiming::Normal {
            assert_eq!(stats.materialize_wait_ms, 0.);
        }
        let out = engine
            .evaluate_winner(&ctx, BranchMode::SharedPatches, &[vec![]], [0.; 3])
            .unwrap()
            .download_winner_with_timing(&ctx, timing)
            .unwrap();
        let stats = out.stats();
        assert_eq!(
            [
                stats.materialize_ms,
                stats.materialize_submit_ms,
                stats.materialize_wait_ms,
                stats.geometry_readback_ms,
                stats.mesh_decode_ms,
                stats.validation_ms
            ],
            [0.; 6]
        );
        assert!(!stats.materialize_fenced);
    }
}

#[test]
fn selected_winner_explicit_validator_modes_preserve_policy() {
    use mesh_core::ValidationMode;
    use mesh_gpu::branches::WinnerTiming;
    let ctx = GpuContext::new().unwrap();
    let source = mesh_reference::seam_fixture();
    let engine = BranchEngine::new(&ctx, &source, 2).unwrap();
    let requests = vec![vec![SplitRequest {
        edge: [3, 0],
        t: 0.5,
    }]];
    let mut results = vec![];
    for mode in [ValidationMode::Reference, ValidationMode::Optimized] {
        let outcome = engine
            .evaluate_winner(&ctx, BranchMode::SharedPatches, &requests, [0.; 3])
            .unwrap()
            .download_winner_with_options(&ctx, WinnerTiming::Normal, mode)
            .unwrap();
        assert_eq!(outcome.stats().validation_mode, mode);
        assert_eq!(outcome.stats().validation_calls, 1);
        results.push(outcome.mesh().unwrap().clone());
        let none = engine
            .evaluate_winner(&ctx, BranchMode::SharedPatches, &[vec![]], [0.; 3])
            .unwrap()
            .download_winner_with_options(&ctx, WinnerTiming::Normal, mode)
            .unwrap();
        assert_eq!(none.stats().validation_mode, mode);
        assert_eq!(none.stats().validation_calls, 0);
        assert!(none.mesh().is_none());
    }
    assert_eq!(results[0], results[1]);
}

#[test]
fn changed_region_validates_actual_boundary_seam_and_dependent_winners() {
    use mesh_core::ValidationMode;
    use mesh_gpu::branches::WinnerTiming;
    let ctx = GpuContext::new().unwrap();
    for (source, edge) in [
        (mesh_reference::grid(2, 2), [0, 1]),
        (mesh_reference::seam_fixture(), [3, 0]),
    ] {
        let nv = source.positions.len() as u32;
        let engine = BranchEngine::new(&ctx, &source, 2).unwrap();
        let requests = vec![vec![
            SplitRequest { edge, t: 0.5 },
            SplitRequest {
                edge: [nv, edge[0]],
                t: 0.5,
            },
        ]];
        for storage in [BranchMode::DenseCopy, BranchMode::SharedPatches] {
            let mut outputs = vec![];
            for mode in [
                ValidationMode::Reference,
                ValidationMode::Optimized,
                ValidationMode::ChangedRegion,
            ] {
                let outcome = engine
                    .evaluate_winner(&ctx, storage, &requests, [0.; 3])
                    .unwrap()
                    .download_winner_with_options(&ctx, WinnerTiming::Normal, mode)
                    .unwrap();
                let stats = outcome.stats();
                assert_eq!(stats.validation_mode, mode);
                assert_eq!(stats.validation_calls, 1);
                assert_eq!(
                    stats.full_validation_calls + stats.region_validation_calls,
                    1
                );
                if mode == ValidationMode::ChangedRegion {
                    assert_eq!(stats.region_validation_calls, 1);
                    assert!(stats.validation_changed_faces > 0);
                    assert!(stats.validation_affected_vertices > 0);
                    assert_eq!(stats.validation_fallback_ms, 0.);
                    assert!(
                        stats.validation_discovery_ms + stats.validation_local_ms
                            <= stats.validation_ms
                    );
                } else {
                    assert_eq!(stats.full_validation_calls, 1);
                }
                outputs.push(outcome.mesh().expect("valid dependent winner").clone());
            }
            assert_eq!(outputs[0], outputs[1]);
            assert_eq!(outputs[0], outputs[2]);
        }
        let none = engine
            .evaluate_winner(&ctx, BranchMode::SharedPatches, &[vec![]], [0.; 3])
            .unwrap()
            .download_winner_with_options(&ctx, WinnerTiming::Normal, ValidationMode::ChangedRegion)
            .unwrap();
        assert_eq!(none.stats().validation_calls, 0);
        assert_eq!(none.stats().full_validation_calls, 0);
        assert_eq!(none.stats().region_validation_calls, 0);
        assert_eq!(
            [
                none.stats().validation_discovery_ms,
                none.stats().validation_local_ms,
                none.stats().validation_fallback_ms
            ],
            [0.; 3]
        );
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
    let engine = BranchEngine::new(&ctx, &tiny, 1).unwrap();
    let requests = vec![
        vec![SplitRequest {
            edge: [0, 1],
            t: 0.5,
        }],
        vec![SplitRequest {
            edge: [0, 2],
            t: 0.5,
        }],
    ];
    for mode in [
        ValidationMode::Reference,
        ValidationMode::Optimized,
        ValidationMode::ChangedRegion,
    ] {
        let outcome = engine
            .evaluate_winner(&ctx, BranchMode::SharedPatches, &requests, [1., 0., 0.])
            .unwrap()
            .download_winner_with_options(&ctx, WinnerTiming::Normal, mode)
            .unwrap();
        assert!(matches!(
            outcome,
            WinnerOutcome::Rejected {
                branch_index: 0,
                ..
            }
        ));
        assert!(outcome.mesh().is_none());
        assert_eq!(outcome.stats().validation_calls, 1);
        assert_eq!(
            outcome.stats().full_validation_calls + outcome.stats().region_validation_calls,
            1
        );
    }
}
