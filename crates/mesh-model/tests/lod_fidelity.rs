use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{self, LodMethod, LodOptions, QualityLod},
    },
    *,
};

fn create(surface: Surface) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Game(GameOperation::Create {
                surface,
                origin: [0.; 3],
                material: 0,
            }),
        )
        .unwrap(),
    )
    .unwrap()
}

fn qem() -> LodOptions {
    LodOptions {
        method: LodMethod::Qem,
        ..LodOptions::default()
    }
}

fn check_quality_stop(lod: &QualityLod) {
    let diagnostics = lod.diagnostics.as_ref().unwrap();
    assert!(!lod.lod.target_reached);
    assert_eq!(lod.lod.termination, "quality_constraints");
    assert!(
        diagnostics.last_pass_rejections.normal_limit + diagnostics.last_pass_rejections.uv_limit
            > 0
    );
    assert_eq!(
        lod.candidate_attempts,
        lod.lod.collapsed_edges + diagnostics.rejections.total()
    );
    assert_eq!(
        diagnostics.last_pass_attempts,
        diagnostics.last_pass_rejections.total()
    );
    validate(&lod.lod.mesh).unwrap();
}

#[test]
fn zero_normal_limit_reports_stall_on_curved_surface() {
    let source = create(Surface::Icosphere {
        radius: 1.,
        subdivisions: 1,
    });
    let baseline = derived::simplify_with_options(&source, 78, 0.5, &qem()).unwrap();
    assert!(baseline.lod.target_reached);

    let options = LodOptions {
        max_normal_deviation_degrees: Some(0.),
        ..qem()
    };
    let guarded = derived::simplify_with_options(&source, 78, 0.5, &options).unwrap();
    check_quality_stop(&guarded);
    let diagnostics = guarded.diagnostics.unwrap();
    assert!(diagnostics.last_pass_rejections.normal_limit > 0);
    assert_eq!(diagnostics.rejections.uv_limit, 0);
    assert_eq!(guarded.lod.mesh, source);
}

#[test]
fn unit_stretch_limit_checks_each_authored_uv_channel() {
    let mut source = create(Surface::Grid {
        size: [4.; 2],
        divisions: [4; 2],
    });
    for face in source.faces.values_mut() {
        face.corner_uvs.fill([0.; 2]);
    }

    // A continuous non-affine chart, without introducing a discontinuity pin.
    // Zero-area charts are excluded, so each iteration isolates one channel.
    for uv1 in [false, true] {
        let mut charted = source.clone();
        for (&id, face) in &mut charted.faces {
            let chart: Vec<_> = face
                .vertices
                .iter()
                .map(|vertex| {
                    let [x, y, _] = charted.vertices[vertex];
                    [x + 0.1 * x * x, y + 0.1 * y * y]
                })
                .collect();
            if uv1 {
                charted.game_attributes.uv1.insert(id, chart);
            } else {
                face.corner_uvs = chart;
            }
        }
        validate(&charted).unwrap();
        let reported = LodOptions {
            report_fidelity: true,
            ..qem()
        };
        let baseline = derived::simplify_with_options(&charted, 30, 1., &reported).unwrap();
        assert!(baseline.lod.target_reached);
        let fidelity = baseline.fidelity.as_ref().unwrap();
        assert_eq!(fidelity.surviving_triangles, 30);
        assert_eq!(
            fidelity.rank_deficient_source_uv_charts,
            if uv1 { 30 } else { 0 }
        );
        assert_eq!(fidelity.finite_uv_charts + fidelity.unbounded_uv_charts, 30);

        let options = LodOptions {
            max_uv_stretch: Some(1.),
            ..qem()
        };
        let guarded = derived::simplify_with_options(&charted, 30, 1., &options).unwrap();
        check_quality_stop(&guarded);
        let diagnostics = guarded.diagnostics.unwrap();
        assert!(diagnostics.last_pass_rejections.uv_limit > 0);
        assert_eq!(diagnostics.rejections.normal_limit, 0);

        // Boundary endpoints remain exact under either policy.
        for (&vertex, &position) in &charted.vertices {
            if position[0].abs() == 2. || position[1].abs() == 2. {
                assert_eq!(baseline.lod.mesh.vertices[&vertex], position);
                assert_eq!(guarded.lod.mesh.vertices[&vertex], position);
            }
        }
    }
}

#[test]
fn fidelity_options_preserve_omitted_defaults_and_validate_bounds() {
    let old_json = serde_json::json!({
        "method": "qem",
        "attribute_weight": 1.0,
        "feature_weight": 1.0,
        "near_equal_relative": 1e-6
    });
    assert_eq!(
        serde_json::from_value::<LodOptions>(old_json.clone()).unwrap(),
        qem()
    );
    assert_eq!(serde_json::to_value(qem()).unwrap(), old_json);

    let source = create(Surface::Icosphere {
        radius: 1.,
        subdivisions: 1,
    });
    let baseline = derived::simplify_with_options(&source, 78, 0.5, &qem()).unwrap();
    let diagnostics = serde_json::to_value(baseline.diagnostics.unwrap()).unwrap();
    assert!(diagnostics["rejections"].get("normal_limit").is_none());
    assert!(diagnostics["rejections"].get("uv_limit").is_none());

    for options in [
        LodOptions {
            normal_weight: f64::NAN,
            ..qem()
        },
        LodOptions {
            uv_weight: -1.,
            ..qem()
        },
        LodOptions {
            max_normal_deviation_degrees: Some(181.),
            ..qem()
        },
        LodOptions {
            max_uv_stretch: Some(0.99),
            ..qem()
        },
        LodOptions {
            normal_weight: 1.,
            ..LodOptions::default()
        },
    ] {
        // Validate even when there would be no need to reduce the source.
        assert!(derived::simplify_with_options(&source, 80, 0.5, &options).is_err());
    }
}

#[test]
fn report_only_preserves_legacy_reduction_and_stop_diagnostics() {
    let source = create(Surface::Icosphere {
        radius: 1.,
        subdivisions: 1,
    });
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        let options = LodOptions { method, ..qem() };
        let baseline = derived::simplify_with_options(&source, 68, 0.5, &options).unwrap();
        assert!(baseline.lod.collapsed_edges > 1);
        let options = LodOptions {
            report_fidelity: true,
            ..options
        };
        let mut measured = derived::simplify_with_options(&source, 68, 0.5, &options).unwrap();
        assert!(measured.fidelity.take().is_some());
        assert_eq!(measured, baseline);
    }
}

fn worst_surviving_normal_change(source: &PolyMesh, candidate: &PolyMesh) -> f64 {
    fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
        (0..3).map(|i| a[i] * b[i]).sum()
    }

    fn normal(mesh: &PolyMesh, face: &PolyFace) -> [f64; 3] {
        let [p, q, r] = [0, 1, 2].map(|i| mesh.vertices[&face.vertices[i]].map(f64::from));
        let a: [f64; 3] = std::array::from_fn(|i| q[i] - p[i]);
        let b: [f64; 3] = std::array::from_fn(|i| r[i] - p[i]);
        std::array::from_fn(|i| {
            let j = (i + 1) % 3;
            let k = (i + 2) % 3;
            a[j] * b[k] - a[k] * b[j]
        })
    }

    candidate.faces.iter().fold(0., |worst, (id, face)| {
        let a = normal(source, &source.faces[id]);
        let b = normal(candidate, face);
        let cosine = dot(a, b) / (dot(a, a) * dot(b, b)).sqrt();
        worst.max(cosine.clamp(-1., 1.).acos().to_degrees())
    })
}

#[test]
fn normal_limit_bounds_accumulated_change_of_surviving_triangles() {
    let source = create(Surface::Icosphere {
        radius: 1.,
        subdivisions: 1,
    });
    let target = 60;
    let baseline = derived::simplify_with_options(&source, target, 0.5, &qem()).unwrap();
    assert!(baseline.lod.target_reached);
    assert!(baseline.lod.collapsed_edges > 1);
    let baseline_peak = worst_surviving_normal_change(&source, &baseline.lod.mesh);
    assert!(baseline_peak > 0.);
    let limit = baseline_peak * 0.95;
    let options = LodOptions {
        max_normal_deviation_degrees: Some(limit),
        ..qem()
    };
    let guarded = derived::simplify_with_options(&source, target, 0.5, &options).unwrap();
    assert!(guarded.lod.collapsed_edges > 1);
    let guarded_peak = worst_surviving_normal_change(&source, &guarded.lod.mesh);
    assert!(guarded_peak <= limit + 1e-8);
    let reported_peak = guarded.fidelity.unwrap().max_normal_deviation_degrees;
    assert!((reported_peak - guarded_peak).abs() <= 1e-8);
}

#[test]
fn unit_limit_accepts_an_unchanged_affine_chart() {
    let source = create(Surface::Grid {
        size: [4.; 2],
        divisions: [4; 2],
    });
    let options = LodOptions {
        max_uv_stretch: Some(1.),
        ..qem()
    };
    let lod = derived::simplify_with_options(&source, 30, 1., &options).unwrap();
    assert!(lod.lod.target_reached);
    let fidelity = lod.fidelity.unwrap();
    assert_eq!(fidelity.finite_uv_charts, 30);
    assert_eq!(fidelity.unbounded_uv_charts, 0);
    assert_eq!(fidelity.rank_deficient_source_uv_charts, 0);
    assert_eq!(fidelity.max_uv_stretch, Some(1.));
}

#[test]
fn weighted_reduction_is_deterministic_and_chain_levels_are_independent() {
    let source = create(Surface::Icosphere {
        radius: 1.,
        subdivisions: 1,
    });
    let before = source.clone();
    let options = LodOptions {
        normal_weight: 100.,
        uv_weight: 1.,
        ..qem()
    };
    let first = derived::simplify_with_options(&source, 72, 0.5, &options).unwrap();
    let second = derived::simplify_with_options(&source, 72, 0.5, &options).unwrap();
    let chain = derived::lod_chain_with_options(&source, &[76, 72], 0.5, &options).unwrap();
    assert!(first.lod.collapsed_edges > 1);
    assert!(first.fidelity.is_some());
    assert_eq!(first, second);
    assert_eq!(first, chain[1]);
    assert_eq!(source, before);
}
