use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{self, LodDiagnostics, LodMethod, LodOptions, QualityLod},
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

fn sphere(subdivisions: u32) -> PolyMesh {
    create(Surface::Icosphere {
        radius: 1.,
        subdivisions,
    })
}

fn options(method: LodMethod) -> LodOptions {
    LodOptions {
        method,
        ..Default::default()
    }
}

fn accounting(lod: &QualityLod) -> &LodDiagnostics {
    let d = lod.diagnostics.as_ref().unwrap();
    assert_eq!(
        lod.candidate_attempts,
        lod.lod.collapsed_edges + d.rejections.total()
    );
    assert_eq!(
        d.last_pass_attempts,
        d.last_pass_collapsed_edges + d.last_pass_rejections.total()
    );
    assert!(d.last_pass_collapsed_edges <= 1);
    assert_eq!(d.budget_exhausted, lod.lod.termination == "work_budget");
    d
}

#[test]
fn displacement_and_undershoot_are_distinct_first_failures() {
    let source = sphere(1);
    let before = source.clone();
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        let frozen = derived::simplify_with_options(&source, 60, 0., &options(method)).unwrap();
        let d = accounting(&frozen);
        assert!(frozen.candidate_attempts > 0);
        assert_eq!(d.rejections.displacement, frozen.candidate_attempts);
        assert_eq!(d.passes, 1);
        assert_eq!(d.last_pass_rejections, d.rejections);
        assert_eq!(frozen.lod.mesh, before);

        // A closed sphere collapse removes two triangles; retaining the odd
        // requested count must reject feasible placements without modifying it.
        let odd = derived::simplify_with_options(&source, 79, 0.5, &options(method)).unwrap();
        let d = accounting(&odd);
        assert!(d.rejections.target_undershoot > 0);
        assert_eq!(odd.lod.actual_triangles, 80);
        assert_eq!(odd.lod.collapsed_edges, 0);
        assert_eq!(odd.lod.mesh, before);
    }
    assert_eq!(source, before);
}

#[test]
fn tetrahedron_first_failure_is_the_link_guard() {
    let mut source =
        collision::hull(&[[0., 0., 0.], [2., 0., 0.], [0., 2., 0.], [0., 0., 2.]]).unwrap();
    for face in source.faces.values_mut() {
        face.corner_uvs.fill([0.; 2]);
    }
    let before = source.clone();
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        let lod = derived::simplify_with_options(&source, 2, 10., &options(method)).unwrap();
        let d = accounting(&lod);
        assert!(lod.candidate_attempts > 0);
        assert_eq!(d.rejections.topology_link, lod.candidate_attempts);
        assert_eq!(d.protected_edge_skips, 0);
        assert_eq!(lod.lod.mesh, before);
    }
}

#[test]
fn protected_generation_skips_are_separate_and_repeat_per_pass() {
    let source = create(Surface::Grid {
        size: [4.; 2],
        divisions: [6; 2],
    });
    let before = source.clone();
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        let settings = options(method);
        let lod = derived::simplify_with_options(&source, 60, 1., &settings).unwrap();
        let d = accounting(&lod);
        assert!(lod.lod.target_reached);
        assert!(lod.lod.collapsed_edges > 1);
        assert_eq!(lod.lod.actual_triangles, 60);
        assert_eq!(d.passes, lod.lod.collapsed_edges);
        assert!(d.last_pass_protected_edge_skips > 0);
        assert!(d.protected_edge_skips > d.last_pass_protected_edge_skips);
        assert!(d.protected_edge_skips > source.edges.len());
        assert_eq!(d.last_pass_collapsed_edges, 1);
        validate(&lod.lod.mesh).unwrap();
        assert_eq!(
            lod,
            derived::simplify_with_options(&source, 60, 1., &settings).unwrap()
        );
        // Independent source-derived levels retain the same geometry, cost,
        // ordering, work and diagnostics as the corresponding single call.
        assert_eq!(
            derived::lod_chain_with_options(&source, &[70, 60], 1., &settings).unwrap()[1],
            lod
        );
    }
    assert_eq!(source, before);

    let single = create(Surface::Grid {
        size: [1.; 2],
        divisions: [1; 2],
    });
    let lod =
        derived::simplify_with_options(&single, 1, 10., &options(LodMethod::QuadAware)).unwrap();
    let d = accounting(&lod);
    assert_eq!(lod.candidate_attempts, 0);
    assert_eq!(d.protected_edge_skips, single.edges.len());
    assert_eq!(d.last_pass_protected_edge_skips, single.edges.len());
    assert_eq!(d.passes, 1);
    assert_eq!(lod.lod.mesh, single);
}

#[test]
fn target_already_satisfied_has_zero_reduction_work() {
    let source = sphere(1);
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        for target in [80, 81] {
            let lod =
                derived::simplify_with_options(&source, target, 0., &options(method)).unwrap();
            assert_eq!(accounting(&lod), &LodDiagnostics::default());
            assert_eq!(lod.candidate_attempts, 0);
            assert_eq!(lod.lod.collapsed_edges, 0);
            assert!(lod.lod.target_reached);
            assert_eq!(lod.lod.mesh, source);
        }
    }
}

#[test]
fn budget_exhaustion_remains_distinct_from_exhausting_eligible_placements() {
    let source = sphere(3);
    let lod = derived::simplify_with_options(&source, 1, 0., &options(LodMethod::Qem)).unwrap();
    let d = accounting(&lod);
    assert_eq!(lod.candidate_attempts, 4096);
    assert_eq!(d.rejections.displacement, 4096);
    assert_eq!(d.last_pass_attempts, 4096);
    assert_eq!(d.passes, 1);
    assert!(d.budget_exhausted);
    assert!(!lod.lod.target_reached);
    assert_eq!(lod.lod.mesh, source);
}

#[test]
fn optional_diagnostics_preserve_legacy_and_old_serialized_results() {
    let source = sphere(1);
    let lod = derived::simplify_with_options(&source, 80, 0., &LodOptions::default()).unwrap();
    assert!(lod.diagnostics.is_none());
    assert_eq!(lod.lod, derived::simplify(&source, 80, 0.).unwrap());
    let old = serde_json::to_value(&lod).unwrap();
    assert!(old.get("diagnostics").is_none());
    assert_eq!(serde_json::from_value::<QualityLod>(old).unwrap(), lod);

    let qem = derived::simplify_with_options(&source, 78, 0.5, &options(LodMethod::Qem)).unwrap();
    let value = serde_json::to_value(&qem).unwrap();
    assert_eq!(
        serde_json::from_value::<QualityLod>(value.clone()).unwrap(),
        qem
    );
    let mut old_qem = value;
    old_qem.as_object_mut().unwrap().remove("diagnostics");
    let restored = serde_json::from_value::<QualityLod>(old_qem).unwrap();
    assert!(restored.diagnostics.is_none());
    assert_eq!(restored.lod, qem.lod);
    assert_eq!(restored.candidate_attempts, qem.candidate_attempts);
}
