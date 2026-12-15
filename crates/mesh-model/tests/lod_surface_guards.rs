use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{self, LodMethod, LodOptions, LodQualityLimits},
    },
    quality, *,
};

fn sphere() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Icosphere {
                    radius: 1.,
                    subdivisions: 1,
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn options(limits: LodQualityLimits) -> LodOptions {
    LodOptions {
        method: LodMethod::Qem,
        quality_limits: Some(limits),
        ..Default::default()
    }
}
fn loose() -> LodQualityLimits {
    LodQualityLimits {
        maximum_sampled_distance: Some(10.),
        ..Default::default()
    }
}

#[test]
fn guard_report_equals_independent_full_surface_inspection() {
    let source = sphere();
    let settings = options(loose());
    let lod = derived::simplify_with_options(&source, 76, 0.5, &settings).unwrap();
    assert!(lod.lod.target_reached);
    assert_eq!(lod.lod.collapsed_edges, 2);
    let guard = lod.quality_guard.as_ref().unwrap();
    assert!(guard.passed);
    let measured = quality::inspect(
        &lod.lod.mesh,
        Some(&source),
        &settings.quality_limits.as_ref().unwrap().quality,
    )
    .unwrap();
    assert_eq!(guard.report, measured);
    let reference = measured.reference.unwrap();
    assert_eq!(reference.reference_to_candidate.source_triangles, 80);
    assert_eq!(reference.candidate_to_reference.source_triangles, 76);
    assert_eq!(
        reference.reference_to_candidate.sampled_source_triangles,
        80
    );
    assert!(reference.reference_to_candidate.distance.max > 0.);
    assert!(reference.candidate_to_reference.distance.max > 0.);
}

#[test]
fn strict_surface_distance_keeps_passing_source_even_when_target_fails() {
    let source = sphere();
    let self_report = quality::inspect(&source, Some(&source), &Default::default()).unwrap();
    let self_distance = self_report.reference.unwrap().maximum_sampled_distance;
    let settings = options(LodQualityLimits {
        maximum_sampled_distance: Some(self_distance),
        max_evaluations: 4096,
        ..Default::default()
    });
    let lod = derived::simplify_with_options(&source, 78, 0.5, &settings).unwrap();
    assert!(!lod.lod.target_reached);
    assert_eq!(lod.lod.mesh, source);
    assert_eq!(lod.lod.termination, "quality_constraints");
    assert!(lod.quality_guard.unwrap().passed);
    let diagnostics = lod.diagnostics.unwrap();
    assert!(diagnostics.rejections.sampled_distance_limit > 0);
    assert_eq!(
        lod.candidate_attempts,
        lod.lod.collapsed_edges + diagnostics.rejections.total()
    );
}

#[test]
fn explicit_evaluation_budget_returns_last_passing_mesh() {
    let source = sphere();
    let settings = options(LodQualityLimits {
        max_evaluations: 1,
        ..loose()
    });
    let lod = derived::simplify_with_options(&source, 60, 0.5, &settings).unwrap();
    assert_eq!(lod.lod.termination, "quality_work_budget");
    assert!(!lod.lod.target_reached);
    assert!(lod.quality_guard.unwrap().passed);
    let diagnostics = lod.diagnostics.unwrap();
    assert!(diagnostics.quality_budget_exhausted);
    assert_eq!(diagnostics.quality_evaluations, 1);
    assert_eq!(
        lod.candidate_attempts,
        lod.lod.collapsed_edges + diagnostics.rejections.total()
    );
}

#[test]
fn rejects_invalid_limits_source_and_sampling_budget_before_reduction() {
    let source = sphere();
    let before = source.clone();
    for limits in [
        LodQualityLimits::default(),
        LodQualityLimits {
            minimum_triangle_shape: Some(1.),
            ..Default::default()
        },
        LodQualityLimits {
            minimum_triangle_shape: Some(f64::NAN),
            ..Default::default()
        },
        LodQualityLimits {
            maximum_sampled_distance: Some(-1.),
            ..Default::default()
        },
        LodQualityLimits {
            max_evaluations: 0,
            ..loose()
        },
        LodQualityLimits {
            max_evaluations: 4097,
            ..loose()
        },
        LodQualityLimits {
            quality: quality::Options {
                max_triangle_tests: 1,
                ..Default::default()
            },
            ..loose()
        },
    ] {
        assert!(derived::simplify_with_options(&source, 80, 0.5, &options(limits)).is_err());
    }
    assert_eq!(source, before);
    let midpoint = LodOptions {
        method: LodMethod::Midpoint,
        ..options(loose())
    };
    assert!(derived::simplify_with_options(&source, 80, 0.5, &midpoint).is_err());
}

#[test]
fn omitted_guard_preserves_wire_shape_and_trajectory() {
    let source = sphere();
    let settings = LodOptions {
        method: LodMethod::Qem,
        ..Default::default()
    };
    let encoded = serde_json::to_value(&settings).unwrap();
    assert!(encoded.get("quality_limits").is_none());
    let restored: LodOptions = serde_json::from_value(encoded).unwrap();
    let baseline = derived::simplify_with_options(&source, 76, 0.5, &settings).unwrap();
    assert_eq!(
        baseline,
        derived::simplify_with_options(&source, 76, 0.5, &restored).unwrap()
    );
    assert!(
        serde_json::to_value(baseline)
            .unwrap()
            .get("quality_guard")
            .is_none()
    );
}

#[test]
fn shape_limit_checks_global_candidate_triangles_after_real_collapses() {
    let source = sphere();
    let settings = options(LodQualityLimits {
        minimum_triangle_shape: Some(0.2),
        ..loose()
    });
    let lod = derived::simplify_with_options(&source, 72, 0.5, &settings).unwrap();
    assert!(lod.lod.collapsed_edges > 1);
    assert!(
        lod.lod
            .mesh
            .faces
            .iter()
            .any(|(id, face)| source.faces.get(id) != Some(face))
    );
    // Recompute the shape formula directly on each represented output triangle,
    // without using the inspector's distribution or its rejection result.
    let represented = triangulate(&lod.lod.mesh).unwrap().mesh;
    for triangle in represented.triangles {
        let [a, b, c] = triangle.map(|v| represented.positions[v as usize].map(f64::from));
        let ab: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let ac: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
        let bc: [f64; 3] = std::array::from_fn(|i| c[i] - b[i]);
        let cross: [f64; 3] = std::array::from_fn(|i| {
            ab[(i + 1) % 3] * ac[(i + 2) % 3] - ab[(i + 2) % 3] * ac[(i + 1) % 3]
        });
        let squared = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>();
        let shape =
            2. * 3_f64.sqrt() * squared(cross).sqrt() / (squared(ab) + squared(ac) + squared(bc));
        assert!(shape >= 0.2);
    }
}

#[test]
fn original_shape_angle_and_edge_extrema_reject_degraded_candidates() {
    let source = sphere();
    let report = quality::inspect(&source, None, &Default::default()).unwrap();
    let policies = [
        LodQualityLimits {
            minimum_triangle_shape: Some(report.triangle_shape.unwrap().min),
            max_evaluations: 4096,
            ..Default::default()
        },
        LodQualityLimits {
            minimum_triangle_angle_degrees: Some(
                report.triangle_minimum_angle_degrees.unwrap().min,
            ),
            max_evaluations: 4096,
            ..Default::default()
        },
        LodQualityLimits {
            maximum_triangle_edge_ratio: Some(report.triangle_edge_ratio.unwrap().max),
            max_evaluations: 4096,
            ..Default::default()
        },
    ];
    for (metric, limits) in policies.into_iter().enumerate() {
        let lod = derived::simplify_with_options(&source, 60, 0.5, &options(limits)).unwrap();
        let guard = lod.quality_guard.unwrap();
        assert!(guard.passed);
        assert!(guard.report.reference.is_none());
        let rejected = lod.diagnostics.unwrap().rejections;
        assert_eq!(
            lod.candidate_attempts,
            lod.lod.collapsed_edges + rejected.total()
        );
        assert!(
            [
                rejected.triangle_shape_limit,
                rejected.triangle_angle_limit,
                rejected.triangle_edge_ratio_limit
            ][metric]
                > 0
        );
        assert!(!lod.lod.target_reached);
    }
}

#[test]
fn quad_chain_levels_compare_independently_to_original_source() {
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface: Surface::Grid {
                    size: [4.; 2],
                    divisions: [4; 2],
                },
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        let settings = LodOptions {
            method,
            ..options(loose())
        };
        let chain = derived::lod_chain_with_options(&source, &[30, 28], 1., &settings).unwrap();
        for (lod, target) in chain.iter().zip([30, 28]) {
            assert!(lod.lod.collapsed_edges > 0);
            assert_eq!(
                *lod,
                derived::simplify_with_options(&source, target, 1., &settings).unwrap()
            );
            assert_eq!(
                lod.quality_guard.as_ref().unwrap().report,
                quality::inspect(
                    &lod.lod.mesh,
                    Some(&source),
                    &settings.quality_limits.as_ref().unwrap().quality
                )
                .unwrap()
            );
        }
    }
}

#[test]
fn shape_only_guard_does_not_spend_surface_sampling_budget() {
    let source = sphere();
    let settings = options(LodQualityLimits {
        minimum_triangle_shape: Some(0.2),
        quality: quality::Options {
            max_triangle_tests: 1,
            ..Default::default()
        },
        ..Default::default()
    });
    let lod = derived::simplify_with_options(&source, 78, 0.5, &settings).unwrap();
    assert!(lod.lod.target_reached);
    assert!(lod.quality_guard.unwrap().report.reference.is_none());
}

#[test]
fn sampled_normal_limit_rejects_changes_against_original_surface() {
    let source = sphere();
    let self_report = quality::inspect(&source, Some(&source), &Default::default()).unwrap();
    let original_peak = self_report
        .reference
        .unwrap()
        .maximum_sampled_normal_deviation_degrees;
    let settings = options(LodQualityLimits {
        maximum_sampled_normal_deviation_degrees: Some(original_peak),
        max_evaluations: 4096,
        ..Default::default()
    });
    let lod = derived::simplify_with_options(&source, 78, 0.5, &settings).unwrap();
    assert!(!lod.lod.target_reached);
    assert_eq!(lod.lod.termination, "quality_constraints");
    assert_eq!(lod.lod.mesh, source);
    assert!(lod.quality_guard.unwrap().passed);
    let diagnostics = lod.diagnostics.unwrap();
    assert!(diagnostics.rejections.sampled_normal_limit > 0);
    assert_eq!(
        lod.candidate_attempts,
        lod.lod.collapsed_edges + diagnostics.rejections.total()
    );
}
