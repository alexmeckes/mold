use mesh_model::{quality::*, *};

fn plane(size: [f32; 2]) -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn triangle(points: [[f32; 3]; 3]) -> PolyMesh {
    let mut mesh = PolyMesh::default();
    let vertices = [VertexId(1), VertexId(2), VertexId(3)];
    mesh.vertices = vertices.into_iter().zip(points).collect();
    mesh.faces.insert(
        FaceId(4),
        PolyFace {
            vertices: vertices.to_vec(),
            corner_uvs: vec![[0.; 2]; 3],
            material: 0,
            quad_diagonal: None,
            shading: Default::default(),
            hole_starts: vec![],
            hole_names: vec![],
        },
    );
    for (i, ends) in [
        [vertices[0], vertices[1]],
        [vertices[1], vertices[2]],
        [vertices[2], vertices[0]],
    ]
    .into_iter()
    .enumerate()
    {
        mesh.edges.insert(
            EdgeId(5 + i as u64),
            PolyEdge {
                vertices: ends,
                seam: false,
                crease: 0.,
            },
        );
    }
    mesh.next_id = 8;
    mesh
}

#[test]
fn complete_shape_and_polygon_edge_statistics_have_independent_expectations() {
    let mesh = plane([2., 2.]);
    let before = mesh.clone();
    let report = inspect(&mesh, None, &Options::default()).unwrap();
    assert_eq!(mesh, before);
    assert_eq!(report.represented_triangles, 2);
    assert_eq!(report.polygon_edges, 4);
    let edge = report.polygon_edge_length.unwrap();
    assert_eq!(
        (edge.count, edge.min, edge.max, edge.mean, edge.rms),
        (4, 2., 2., 2., 2.)
    );
    let angles = report.triangle_minimum_angle_degrees.unwrap();
    assert!((angles.min - 45.).abs() < 1e-12);
    let shape = report.triangle_shape.unwrap();
    assert!((shape.min - 3f64.sqrt() / 2.).abs() < 1e-12);
    assert!((report.triangle_edge_ratio.unwrap().max - 2f64.sqrt()).abs() < 1e-12);
    assert!(report.reference.is_none());
    assert_eq!(
        report.shape_hotspots[0].source.face,
        *mesh.faces.keys().next().unwrap()
    );
    let rectangle = inspect(&plane([1., 3.]), None, &Options::default())
        .unwrap()
        .polygon_edge_length
        .unwrap();
    assert_eq!(
        (
            rectangle.min,
            rectangle.max,
            rectangle.mean,
            rectangle.p05,
            rectangle.median,
            rectangle.p95
        ),
        (1., 3., 2., 1., 1., 3.)
    );
    assert!((rectangle.rms - 5f64.sqrt()).abs() < 1e-12);
}

#[test]
fn thin_triangle_reports_worse_shape_and_angle_with_bounded_hotspots() {
    let mesh = triangle([[0., 0., 0.], [10., 0., 0.], [0., 0.01, 0.]]);
    let options = Options {
        hotspot_limit: 1,
        ..Default::default()
    };
    let report = inspect(&mesh, None, &options).unwrap();
    assert!(report.triangle_shape.unwrap().max < 0.002);
    assert!(report.triangle_minimum_angle_degrees.unwrap().max < 0.06);
    assert!(report.triangle_edge_ratio.unwrap().min > 999.);
    assert_eq!(report.shortest_edges.len(), 1);
    assert!((report.shortest_edges[0].length - 0.01).abs() < 1e-9);
    assert_eq!(report.longest_edges.len(), 1);
    assert_eq!(report.angle_hotspots.len(), 1);
    assert_eq!(report.shape_hotspots.len(), 1);
}

#[test]
fn reference_comparison_is_bidirectional_oriented_and_does_not_register() {
    let source = plane([2., 2.]);
    let mut target = source.clone();
    for p in target.vertices.values_mut() {
        p[2] += 0.25;
    }
    let before = (source.clone(), target.clone());
    let options = Options {
        hotspot_limit: 1,
        ..Default::default()
    };
    let report = inspect(&source, Some(&target), &options)
        .unwrap()
        .reference
        .unwrap();
    assert_eq!(
        report,
        inspect(&source, Some(&target), &options)
            .unwrap()
            .reference
            .unwrap()
    );
    assert_eq!((source.clone(), target.clone()), before);
    assert_eq!(report.scope, ReferenceScope::SampledNotCertified);
    assert!((report.maximum_sampled_distance - 0.25).abs() < 1e-12);
    assert_eq!(report.maximum_sampled_normal_deviation_degrees, 0.);
    assert_eq!(report.triangle_tests, 32);
    for direction in [
        &report.candidate_to_reference,
        &report.reference_to_candidate,
    ] {
        assert_eq!(direction.samples, 8);
        assert_eq!(direction.sampled_source_triangles, 2);
        assert_eq!(direction.distance_hotspots.len(), 1);
        assert_eq!(direction.normal_hotspots.len(), 1);
        assert!((direction.distance.min - 0.25).abs() < 1e-12);
        assert!((direction.distance.rms - 0.25).abs() < 1e-12);
        assert_eq!(direction.boundary_fallback_tests, 0);
    }
    // Reversal preserves surface distance while exposing opposite orientation.
    for face in target.faces.values_mut() {
        face.vertices.reverse();
        face.corner_uvs.reverse();
    }
    let reversed = inspect(&source, Some(&target), &options)
        .unwrap()
        .reference
        .unwrap();
    assert!((reversed.maximum_sampled_distance - 0.25).abs() < 1e-12);
    assert_eq!(reversed.maximum_sampled_normal_deviation_degrees, 180.);
}

#[test]
fn reverse_direction_observes_reference_surface_missing_from_candidate() {
    let source = plane([2., 2.]);
    let target = plane([8., 8.]);
    let report = inspect(&source, Some(&target), &Options::default())
        .unwrap()
        .reference
        .unwrap();
    assert!(report.candidate_to_reference.distance.max < 1e-12);
    assert!(report.reference_to_candidate.distance.max > 1.);
    assert_eq!(
        report.maximum_sampled_distance,
        report.reference_to_candidate.distance.max
    );
}

#[test]
fn empty_stats_are_absent_and_invalid_references_or_budgets_reject() {
    let empty = PolyMesh::default();
    let report = inspect(&empty, None, &Options::default()).unwrap();
    assert!(report.triangle_shape.is_none());
    assert!(report.polygon_edge_length.is_none());
    assert!(report.angle_hotspots.is_empty());
    let mesh = plane([2., 2.]);
    assert!(inspect(&mesh, Some(&empty), &Options::default()).is_err());
    assert!(inspect(&empty, Some(&mesh), &Options::default()).is_err());
    for options in [
        Options {
            max_samples_per_direction: 0,
            ..Default::default()
        },
        Options {
            max_samples_per_direction: MAX_SAMPLES + 1,
            ..Default::default()
        },
        Options {
            max_triangle_tests: 0,
            ..Default::default()
        },
        Options {
            max_triangle_tests: MAX_TRIANGLE_TESTS + 1,
            ..Default::default()
        },
        Options {
            hotspot_limit: 0,
            ..Default::default()
        },
        Options {
            hotspot_limit: MAX_HOTSPOTS + 1,
            ..Default::default()
        },
    ] {
        assert!(inspect(&mesh, None, &options).is_err());
    }
    let options = Options {
        max_triangle_tests: 31,
        ..Default::default()
    };
    assert!(
        inspect(&mesh, Some(&mesh), &options)
            .unwrap_err()
            .to_string()
            .contains("work budget")
    );
    let options = Options {
        max_samples_per_direction: 1,
        max_triangle_tests: 4,
        ..Default::default()
    };
    let report = inspect(&mesh, Some(&mesh), &options)
        .unwrap()
        .reference
        .unwrap();
    assert_eq!(report.triangle_tests, 4);
    assert_eq!(report.candidate_to_reference.sampled_source_triangles, 1);
    assert_eq!(report.candidate_to_reference.samples, 1);
}

#[test]
fn malformed_and_nonfinite_inputs_return_errors() {
    let mesh = plane([2., 2.]);
    let mut broken = mesh.clone();
    broken.vertices.values_mut().next().unwrap()[0] = f32::NAN;
    assert!(inspect(&broken, None, &Options::default()).is_err());
    assert!(inspect(&mesh, Some(&broken), &Options::default()).is_err());
    broken = mesh.clone();
    broken.faces.values_mut().next().unwrap().vertices[0] = VertexId(u64::MAX);
    assert!(inspect(&broken, None, &Options::default()).is_err());
    broken = mesh.clone();
    broken.edges.values_mut().next().unwrap().vertices[0] = VertexId(u64::MAX);
    assert!(inspect(&broken, None, &Options::default()).is_err());
    let mut over_budget = PolyMesh::default();
    // Reject entity budget before resolving fake references or allocating triangles.
    for i in 1..=MAX_VERTICES + 1 {
        over_budget.vertices.insert(VertexId(i as u64), [0.; 3]);
    }
    assert!(
        inspect(&over_budget, None, &Options::default())
            .unwrap_err()
            .to_string()
            .contains("entity budget")
    );
}
