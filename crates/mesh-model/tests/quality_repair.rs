use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{self, LodMethod, LodOptions, LodQualityLimits, QualityRepairOptions},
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

fn options(shape: f64) -> QualityRepairOptions {
    QualityRepairOptions {
        minimum_triangles: 72,
        max_error: 0.5,
        lod: LodOptions {
            method: LodMethod::Qem,
            ..Default::default()
        },
        limits: LodQualityLimits {
            minimum_triangle_shape: Some(shape),
            maximum_sampled_distance: Some(1.),
            max_evaluations: 4,
            ..Default::default()
        },
    }
}

#[test]
fn passing_source_is_an_exact_idempotent_noop() {
    let source = sphere();
    let before = source.clone();
    let settings = options(0.2);
    let first = derived::repair_mesh_quality(&source, &settings).unwrap();
    assert!(first.success);
    assert!(!first.changed);
    assert_eq!(first.lod.lod.collapsed_edges, 0);
    assert_eq!(first.lod.lod.mesh, source);
    assert_eq!(first.initial_quality, first.final_quality);
    assert_eq!(
        first,
        derived::repair_mesh_quality(&first.lod.lod.mesh, &settings).unwrap()
    );
    assert_eq!(source, before);
}

#[test]
fn failing_shape_is_bounded_deterministic_and_reports_frozen_source() {
    let source = sphere();
    let before = source.clone();
    let settings = options(0.99);
    let result = derived::repair_mesh_quality(&source, &settings).unwrap();
    assert_eq!(
        result,
        derived::repair_mesh_quality(&source, &settings).unwrap()
    );
    assert_eq!(source, before);
    assert!(!result.success);
    let candidate = &result.lod.lod.mesh;
    validate(candidate).unwrap();
    assert!(triangulate(candidate).unwrap().mesh.triangles.len() >= settings.minimum_triangles);
    assert_eq!(
        result.initial_quality,
        quality::inspect(&source, Some(&source), &settings.limits.quality).unwrap()
    );
    assert_eq!(
        result.final_quality,
        quality::inspect(candidate, Some(&source), &settings.limits.quality).unwrap()
    );
    for (initial, final_value) in [
        (
            result.initial_violation.triangle_shape,
            result.final_violation.triangle_shape,
        ),
        (
            result.initial_violation.triangle_angle,
            result.final_violation.triangle_angle,
        ),
        (
            result.initial_violation.triangle_edge_ratio,
            result.final_violation.triangle_edge_ratio,
        ),
    ] {
        assert!(final_value <= initial);
    }
    assert!(
        result
            .final_quality
            .reference
            .unwrap()
            .maximum_sampled_distance
            <= 1.
    );
    assert!(result.lod.diagnostics.unwrap().quality_evaluations <= 4);
}

#[test]
fn floor_and_single_evaluation_budget_never_overrun() {
    let source = sphere();
    let mut settings = options(0.99);
    settings.minimum_triangles = 80;
    let floor = derived::repair_mesh_quality(&source, &settings).unwrap();
    assert!(!floor.success);
    assert!(!floor.changed);
    assert_eq!(floor.lod.lod.mesh, source);
    settings.minimum_triangles = 4;
    settings.limits.max_evaluations = 1;
    let bounded = derived::repair_mesh_quality(&source, &settings).unwrap();
    assert!(bounded.lod.diagnostics.unwrap().quality_evaluations <= 1);
    assert!(bounded.lod.lod.collapsed_edges <= 1);
}

#[test]
fn protected_edge_endpoints_and_authored_fields_remain_exact() {
    let mut source = sphere();
    let edge_id = *source.edges.keys().next().unwrap();
    let edge = source.edges.get_mut(&edge_id).unwrap();
    edge.seam = true;
    edge.crease = 0.75;
    let protected = edge.clone();
    let result = derived::repair_mesh_quality(&source, &options(0.99)).unwrap();
    let candidate = result.lod.lod.mesh;
    assert_eq!(candidate.edges[&edge_id], protected);
    for vertex in protected.vertices {
        assert_eq!(candidate.vertices[&vertex], source.vertices[&vertex]);
    }
    for (&id, face) in &candidate.faces {
        for (corner, vertex) in face.vertices.iter().enumerate() {
            if protected.vertices.contains(vertex) {
                let original = &source.faces[&id];
                let original_corner = original.vertices.iter().position(|v| v == vertex).unwrap();
                assert_eq!(
                    face.corner_uvs[corner],
                    original.corner_uvs[original_corner]
                );
                assert_eq!(face.material, original.material);
            }
        }
    }
}

#[test]
fn invalid_controls_reject_without_mutating_the_source() {
    let source = sphere();
    let before = source.clone();
    let mut cases = vec![];
    let mut add = |edit: fn(&mut QualityRepairOptions)| {
        let mut settings = options(0.99);
        edit(&mut settings);
        cases.push(settings);
    };
    add(|s| s.minimum_triangles = 0);
    add(|s| s.minimum_triangles = 81);
    add(|s| s.max_error = f32::NAN);
    add(|s| s.limits.minimum_triangle_shape = Some(f64::NAN));
    add(|s| s.limits.max_evaluations = 0);
    add(|s| s.limits.max_evaluations = 4097);
    add(|s| s.limits.quality.max_triangle_tests = 1);
    add(|s| s.lod.method = LodMethod::Midpoint);
    add(|s| s.lod.quality_limits = Some(s.limits.clone()));
    for settings in cases {
        assert!(derived::repair_mesh_quality(&source, &settings).is_err());
        assert_eq!(source, before);
    }
}

#[test]
fn passing_authored_quad_keeps_topology_and_diagonal_exact() {
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut settings = options(0.2);
    settings.minimum_triangles = 2;
    let result = derived::repair_mesh_quality(&source, &settings).unwrap();
    assert!(result.success);
    assert!(!result.changed);
    assert_eq!(result.lod.lod.mesh, source);
    assert_eq!(result.lod.lod.mesh.faces.len(), 1);
    assert_eq!(result.lod.candidate_attempts, 0);
}

#[allow(dead_code)]
#[path = "../examples/deep_lod_assets/fixtures.rs"]
mod frozen_fixtures;

#[test]
fn frozen_housing_repairs_with_unchanged_original_surface_limits() {
    let fixture = frozen_fixtures::fixtures()
        .into_iter()
        .find(|fixture| fixture.name == "hard_surface_housing")
        .unwrap();
    let source = fixture.mesh;
    let before = source.clone();
    let settings = QualityRepairOptions {
        minimum_triangles: 324,
        max_error: fixture.max_error,
        lod: LodOptions {
            method: fixture.method,
            normal_weight: 1.,
            uv_weight: 0.01,
            max_normal_deviation_degrees: Some(45.),
            max_uv_stretch: Some(2.),
            report_fidelity: true,
            ..Default::default()
        },
        limits: LodQualityLimits {
            minimum_triangle_shape: Some(0.2),
            minimum_triangle_angle_degrees: Some(7.),
            maximum_triangle_edge_ratio: Some(8.),
            maximum_sampled_distance: Some(0.05),
            maximum_sampled_normal_deviation_degrees: Some(45.),
            quality: quality::Options {
                max_samples_per_direction: 4096,
                max_triangle_tests: 2_000_000,
                hotspot_limit: 16,
            },
            max_evaluations: 128,
        },
    };
    let result = derived::repair_mesh_quality(&source, &settings).unwrap();
    assert!(
        result.success,
        "repair failed: termination={}, triangles={}, violation={:?}, diagnostics={:?}",
        result.lod.lod.termination,
        result.final_quality.represented_triangles,
        result.final_violation,
        result.lod.diagnostics
    );
    assert!(result.changed);
    assert_eq!(source, before);
    let candidate = &result.lod.lod.mesh;
    validate(candidate).unwrap();
    let independent = quality::inspect(candidate, Some(&source), &settings.limits.quality).unwrap();
    assert_eq!(result.final_quality, independent);
    assert!(independent.triangle_shape.unwrap().min >= 0.2);
    assert!(independent.triangle_minimum_angle_degrees.unwrap().min >= 7.);
    assert!(independent.triangle_edge_ratio.unwrap().max <= 8.);
    assert!(independent.represented_triangles >= 324);
    assert!(independent.represented_triangles < 432);
    let reference = independent.reference.unwrap();
    assert_eq!(reference.reference_to_candidate.source_triangles, 432);
    assert!(reference.maximum_sampled_distance <= 0.05);
    assert!(reference.maximum_sampled_normal_deviation_degrees <= 45.);
    let diagnostics = result.lod.diagnostics.as_ref().unwrap();
    assert!(diagnostics.quality_evaluations <= 128);
    assert!(diagnostics.repair_batches > 0);
    assert!((2..=4).contains(&diagnostics.largest_repair_batch));
    assert_eq!(
        result.lod.candidate_attempts,
        result.lod.lod.collapsed_edges + diagnostics.rejections.total()
    );
}
