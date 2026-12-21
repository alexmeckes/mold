use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{self, *},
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
fn sphere() -> PolyMesh {
    let mut mesh = create(Surface::Icosphere {
        radius: 1.,
        subdivisions: 1,
    });
    for face in mesh.faces.values_mut() {
        face.corner_uvs.fill([0.; 2]);
    }
    mesh
}
fn grid(divisions: u32) -> PolyMesh {
    create(Surface::Grid {
        size: [2.; 2],
        divisions: [divisions; 2],
    })
}
fn qem(source: &PolyMesh, target: usize) -> QualityLod {
    derived::simplify_with_options(
        source,
        target,
        0.,
        &LodOptions {
            method: LodMethod::Qem,
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn persistent_pin_floor_is_only_a_necessary_condition_and_preserves_source() {
    let mut source = sphere();
    for edge in source.edges.values_mut() {
        edge.crease = 1.;
    }
    let before = source.clone();
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        let report = derived::inspect_lod_feasibility(&source, &[80, 79], method).unwrap();
        assert_eq!(report.source_triangles, 80);
        assert_eq!(report.protected_vertices, 42);
        assert_eq!(report.persistent_protected_vertices, 42);
        assert_eq!(report.excluded_uncertain_protected_vertices, 0);
        assert_eq!(report.necessary_triangle_floor, Some(80));
        assert!(report.topology.closed);
        assert!(report.topology.connected);
        assert!(report.topology.oriented);
        assert!(report.topology.one_cycle_vertex_links);
        assert!(report.topology.no_isolated_vertices);
        assert!(report.topology.distinct_triangles);
        assert!(report.topology.euler_characteristic_two);
        assert!(report.floor_unavailable_reasons.is_empty());
        assert_eq!(
            report.targets[0].status,
            LodFeasibilityStatus::NotProvenImpossible
        );
        assert_eq!(report.targets[1].status, LodFeasibilityStatus::Impossible);
        assert_eq!(
            report.targets[1].proof,
            Some(LodImpossibilityProof::BelowPersistentProtectedVertexFloor)
        );
    }
    let midpoint = derived::inspect_lod_feasibility(&source, &[79], LodMethod::Midpoint).unwrap();
    assert_eq!(midpoint.necessary_triangle_floor, None);
    assert_eq!(
        midpoint.targets[0].proof,
        Some(LodImpossibilityProof::NoInitiallyEligibleEdges)
    );
    assert_eq!(source, before);

    let unpinned = sphere();
    let report = derived::inspect_lod_feasibility(&unpinned, &[78], LodMethod::Qem).unwrap();
    assert_eq!(report.necessary_triangle_floor, Some(0));
    assert_eq!(
        report.targets[0].status,
        LodFeasibilityStatus::NotProvenImpossible
    );
    // A displacement policy can prevent a target above the necessary floor.
    assert!(!qem(&unpinned, 78).lod.target_reached);
}

#[test]
fn attribute_only_pins_are_reported_but_excluded_from_the_persistent_floor() {
    let mut source = sphere();
    source.faces.values_mut().next().unwrap().corner_uvs[0] = [1.; 2];
    let report = derived::inspect_lod_feasibility(&source, &[78], LodMethod::Qem).unwrap();
    assert_eq!(report.protected_vertices, 1);
    assert_eq!(report.persistent_protected_vertices, 0);
    assert_eq!(report.excluded_uncertain_protected_vertices, 1);
    assert_eq!(report.necessary_triangle_floor, Some(0));
    assert_eq!(
        report.targets[0].status,
        LodFeasibilityStatus::NotProvenImpossible
    );
}

#[test]
fn open_isolated_empty_and_genus_one_inputs_do_not_get_a_sphere_floor() {
    let sheet = grid(1);
    let report = derived::inspect_lod_feasibility(&sheet, &[2, 1], LodMethod::Qem).unwrap();
    assert!(!report.topology.closed);
    assert_eq!(report.necessary_triangle_floor, None);
    assert_eq!(
        report.targets[0].status,
        LodFeasibilityStatus::NotProvenImpossible
    );
    assert_eq!(
        report.targets[1].proof,
        Some(LodImpossibilityProof::NoInitiallyEligibleEdges)
    );

    let mut isolated = sphere();
    isolated
        .vertices
        .insert(VertexId(isolated.next_id), [3.; 3]);
    isolated.next_id += 1;
    // The full validator rejects isolated vertices before any feasibility proof.
    assert!(validate(&isolated).is_err());
    assert!(derived::inspect_lod_feasibility(&isolated, &[78], LodMethod::Qem).is_err());

    let report =
        derived::inspect_lod_feasibility(&PolyMesh::default(), &[1], LodMethod::Qem).unwrap();
    assert!(!report.topology.nonempty);
    assert_eq!(report.necessary_triangle_floor, None);
    assert_eq!(
        report.targets[0].status,
        LodFeasibilityStatus::NotProvenImpossible
    );

    let torus = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Torus {
                major_radius: 2.,
                minor_radius: 0.5,
                segments: 8,
                minor_segments: 6,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let report = derived::inspect_lod_feasibility(&torus, &[48], LodMethod::Qem).unwrap();
    assert!(report.topology.closed);
    assert!(report.topology.connected);
    assert!(report.topology.one_cycle_vertex_links);
    assert!(!report.topology.euler_characteristic_two);
    assert_eq!(report.necessary_triangle_floor, None);
}

#[test]
fn assessments_separate_valid_geometry_target_counts_and_explicit_quality_bounds() {
    let source = grid(2);
    let before = source.clone();
    let lod = qem(&source, 7);
    let lod_before = lod.clone();
    let unspecified =
        derived::assess_lods(&source, std::slice::from_ref(&lod), &Default::default()).unwrap();
    assert!(unspecified[0].geometry_valid);
    assert!(!unspecified[0].target_reached);
    assert_eq!(unspecified[0].actual_triangles, 8);
    assert_eq!(
        unspecified[0].sampled_quality,
        SampledQualityStatus::NotEvaluated
    );
    assert_eq!(
        unspecified[0].distance_status,
        SampledQualityStatus::NotEvaluated
    );
    let options = LodAssessmentOptions {
        maximum_sampled_distance: Some(1e-12),
        maximum_sampled_normal_deviation_degrees: Some(0.),
        ..Default::default()
    };
    let assessed = derived::assess_lods(&source, std::slice::from_ref(&lod), &options).unwrap();
    assert_eq!(assessed[0].sampled_quality, SampledQualityStatus::Pass);
    assert!(!assessed[0].target_reached);
    assert_eq!(source, before);
    assert_eq!(lod, lod_before);

    let plane = grid(1);
    let mut shifted = qem(&plane, 2);
    for p in shifted.lod.mesh.vertices.values_mut() {
        p[2] += 1.;
    }
    let assessed = derived::assess_lods(&plane, &[shifted], &options).unwrap();
    assert!(assessed[0].geometry_valid);
    assert!(assessed[0].target_reached);
    assert_eq!(assessed[0].sampled_quality, SampledQualityStatus::Fail);
    assert_eq!(assessed[0].distance_status, SampledQualityStatus::Fail);
    assert_eq!(
        assessed[0].normal_deviation_status,
        SampledQualityStatus::Pass
    );
}

#[test]
fn every_assessment_uses_the_immutable_original_and_only_supplied_thresholds() {
    let source = grid(2);
    let mut lods = vec![qem(&source, 8), qem(&source, 7)];
    for (lod, offset) in lods.iter_mut().zip([1., 2.]) {
        for p in lod.lod.mesh.vertices.values_mut() {
            p[2] += offset;
        }
    }
    let options = LodAssessmentOptions {
        maximum_sampled_distance: Some(1.5),
        ..Default::default()
    };
    let assessments = derived::assess_lods(&source, &lods, &options).unwrap();
    for (assessment, distance) in assessments.iter().zip([1., 2.]) {
        let reference = assessment.quality.reference.as_ref().unwrap();
        assert!((reference.maximum_sampled_distance - distance).abs() < 1e-12);
        assert_eq!(
            reference.scope,
            quality::ReferenceScope::SampledNotCertified
        );
        assert_eq!(
            assessment.normal_deviation_status,
            SampledQualityStatus::NotEvaluated
        );
    }
    assert_eq!(assessments[0].sampled_quality, SampledQualityStatus::Pass);
    assert_eq!(assessments[1].sampled_quality, SampledQualityStatus::Fail);
}

#[test]
fn invalid_thresholds_budgets_targets_geometry_and_forged_metadata_reject() {
    let source = grid(1);
    let lod = qem(&source, 2);
    for threshold in [-1., f64::NAN, f64::INFINITY] {
        let options = LodAssessmentOptions {
            maximum_sampled_distance: Some(threshold),
            ..Default::default()
        };
        assert!(derived::assess_lods(&source, std::slice::from_ref(&lod), &options).is_err());
    }
    for threshold in [-1., 181., f64::NAN, f64::INFINITY] {
        let options = LodAssessmentOptions {
            maximum_sampled_normal_deviation_degrees: Some(threshold),
            ..Default::default()
        };
        assert!(derived::assess_lods(&source, std::slice::from_ref(&lod), &options).is_err());
    }
    let budget = LodAssessmentOptions {
        quality: quality::Options {
            max_triangle_tests: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(derived::assess_lods(&source, std::slice::from_ref(&lod), &budget).is_err());
    let mut forged = lod.clone();
    forged.lod.actual_triangles = 1;
    assert!(derived::assess_lods(&source, &[forged], &Default::default()).is_err());
    let mut forged = lod.clone();
    forged.lod.target_reached = false;
    assert!(derived::assess_lods(&source, &[forged], &Default::default()).is_err());
    let mut invalid = lod.clone();
    invalid.lod.mesh.vertices.values_mut().next().unwrap()[0] = f32::NAN;
    assert!(derived::assess_lods(&source, &[invalid], &Default::default()).is_err());
    for targets in [
        &[][..],
        &[0],
        &[2, 0],
        &[2, 2],
        &[1, 2],
        &[9, 8, 7, 6, 5, 4, 3, 2, 1],
    ] {
        assert!(derived::inspect_lod_feasibility(&source, targets, LodMethod::Qem).is_err());
    }
    let mut invalid_source = source;
    invalid_source.next_id = 0;
    assert!(derived::inspect_lod_feasibility(&invalid_source, &[1], LodMethod::Qem).is_err());
}
