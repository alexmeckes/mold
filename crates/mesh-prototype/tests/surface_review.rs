use mesh_core::{Mesh, ScorePolicy, SplitRequest, ValidationMode};
use mesh_gpu::{
    GpuContext,
    branches::{
        BranchEngine, BranchLookup, BranchMode, BranchSchedule, WinnerOutcome, WinnerRunOptions,
        WinnerTiming,
    },
};
use mesh_reference::prepared::{CpuWinnerOutcome, PreparedCpu};

// Independent analytic audit: binary64 evaluation and a sequential sum, without
// production centroid, field or reduction helpers. This tests the objective,
// while the production contract deliberately uses a fixed binary32 tree.
fn analytic_score(mesh: &Mesh, target: [f32; 3], inverse_radius_squared: f32) -> f64 {
    let anchor = mesh.positions.last().unwrap().map(f64::from);
    let target = target.map(f64::from);
    let mut total = 0.0;
    for triangle in &mesh.triangles {
        let mut centroid = [0.0; 3];
        for &vertex in triangle {
            for (axis, c) in centroid.iter_mut().enumerate() {
                *c += f64::from(mesh.positions[vertex as usize][axis]) / 3.0;
            }
        }
        let field = |center: [f64; 3]| {
            let distance: f64 = (0..3).map(|k| (centroid[k] - center[k]).powi(2)).sum();
            1.0 / (1.0 + f64::from(inverse_radius_squared) * distance)
        };
        total += (field(anchor) - field(target)).powi(2);
    }
    total / mesh.triangles.len() as f64
}

#[test]
fn nonzero_whole_surface_objective_matches_independent_analytic_audit() {
    let ctx = GpuContext::new().expect("actual GPU required");
    let mut base = mesh_reference::grid(9, 9);
    for position in &mut base.positions {
        // Nonplanar dyadic input prevents this being only a flat-grid test.
        position[2] = position[0] * position[1] / 16.0;
    }
    let candidates = [0, 17, 49, 117].map(|fi| {
        let tri = base.triangles[fi];
        vec![
            SplitRequest {
                edge: [tri[0], tri[1]],
                t: 0.5,
            },
            SplitRequest {
                edge: [tri[0], base.positions.len() as u32],
                t: 0.25,
            },
        ]
    });
    let target = [1.13, 2.47, 0.4];
    let radius = 0.25;
    let policy = ScorePolicy::BrushField {
        inverse_radius_squared: radius,
    };
    let cpu = PreparedCpu::new(&base).unwrap();
    let gpu = BranchEngine::new(&ctx, &base, 64).unwrap();
    let expected: Vec<_> = candidates
        .iter()
        .map(|requests| {
            let mut mesh = base.clone();
            for &request in requests {
                mesh = mesh_reference::split_edges(&mesh, &[request]).unwrap();
            }
            mesh
        })
        .collect();
    let analytic: Vec<_> = expected
        .iter()
        .map(|m| analytic_score(m, target, radius))
        .collect();
    assert!(analytic.iter().all(|s| *s > 1e-6));
    let mut order = (0..analytic.len()).collect::<Vec<_>>();
    order.sort_by(|&a, &b| analytic[a].total_cmp(&analytic[b]));
    assert!(analytic[order[1]] - analytic[order[0]] > 1e-5);
    for (i, requests) in candidates.iter().enumerate() {
        let observed = gpu
            .evaluate_winner_with_policy(
                &ctx,
                BranchMode::SharedPatches,
                BranchLookup::IndexedIncidence,
                std::slice::from_ref(requests),
                target,
                policy,
            )
            .unwrap()
            .download_winner_with_options(&ctx, WinnerTiming::Normal, ValidationMode::ChangedRegion)
            .unwrap();
        assert!((f64::from(observed.score().unwrap()) - analytic[i]).abs() < 1e-6);
        match observed {
            WinnerOutcome::Accepted { mesh, .. } => assert_eq!(mesh, expected[i]),
            other => panic!("unexpected outcome {other:?}"),
        }
    }
    for workers in [1, 2, 18] {
        let observed = cpu
            .winner_with_policy_parallel(
                &candidates,
                target,
                ValidationMode::ChangedRegion,
                policy,
                workers,
            )
            .unwrap();
        assert_eq!(observed.selected_index, Some(order[0]));
        assert!((f64::from(observed.selected_score.unwrap()) - analytic[order[0]]).abs() < 1e-6);
        match observed.outcome {
            CpuWinnerOutcome::Accepted(mesh) => assert_eq!(mesh, expected[order[0]]),
            other => panic!("unexpected outcome {other:?}"),
        }
    }
    let observed = gpu
        .evaluate_winner_with_policy(
            &ctx,
            BranchMode::SharedPatches,
            BranchLookup::IndexedIncidence,
            &candidates,
            target,
            policy,
        )
        .unwrap()
        .download_winner_with_options(&ctx, WinnerTiming::Normal, ValidationMode::ChangedRegion)
        .unwrap();
    assert_eq!(observed.branch_index(), Some(order[0]));
    assert!((f64::from(observed.score().unwrap()) - analytic[order[0]]).abs() < 1e-6);

    // Reusing memory must not reuse a prior target field, candidate count, or
    // winner. Independently recompute the objective on the curved surface as
    // the batch shrinks and grows and both field parameters change.
    let mut workspace = gpu
        .create_winner_workspace(&ctx, BranchMode::SharedPatches, candidates.len(), policy)
        .unwrap();
    for (count, target, radius) in [
        (4, [7.1, 6.3, 3.0], 0.5),
        (1, [0.2, 0.8, -0.3], 0.125),
        (3, [3.4, 4.7, 1.0], 0.75),
        (4, [1.13, 2.47, 0.4], 0.25),
    ] {
        let mut ranked: Vec<_> = expected[..count]
            .iter()
            .enumerate()
            .map(|(index, mesh)| (index, analytic_score(mesh, target, radius)))
            .collect();
        ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
        if count > 1 {
            assert!(ranked[1].1 - ranked[0].1 > 1e-8);
        }
        let policy = ScorePolicy::BrushField {
            inverse_radius_squared: radius,
        };
        let observed = gpu
            .evaluate_winner_reusing(
                &ctx,
                &mut workspace,
                &candidates[..count],
                WinnerRunOptions {
                    schedule: BranchSchedule::ActiveSteps,
                    lookup: BranchLookup::IndexedIncidence,
                    target,
                    score_policy: policy,
                    timing: WinnerTiming::Normal,
                    validation_mode: ValidationMode::ChangedRegion,
                },
            )
            .unwrap();
        assert_eq!(observed.branch_index(), Some(ranked[0].0));
        assert_eq!(observed.mesh(), Some(&expected[ranked[0].0]));
        assert!((f64::from(observed.score().unwrap()) - ranked[0].1).abs() < 1e-6);
        let cpu = cpu
            .winner_with_policy_parallel(
                &candidates[..count],
                target,
                ValidationMode::ChangedRegion,
                policy,
                18,
            )
            .unwrap();
        assert_eq!(cpu.selected_index, observed.branch_index());
        assert!((cpu.selected_score.unwrap() - observed.score().unwrap()).abs() < 1e-6);
    }
}
