use mesh_model::{
    game::{
        GameOperation, Surface,
        derived::{self, LodFeasibilityStatus, LodImpossibilityProof, LodMethod, LodOptions},
    },
    *,
};

fn apply(mesh: &PolyMesh, operation: Operation) -> PolyMesh {
    evaluate_reference(&plan(mesh, &operation).unwrap()).unwrap()
}
fn sphere() -> PolyMesh {
    let mut source = apply(
        &PolyMesh::default(),
        Operation::Game(GameOperation::Create {
            surface: Surface::Icosphere {
                radius: 1.,
                subdivisions: 1,
            },
            origin: [0.; 3],
            material: 0,
        }),
    );
    for face in source.faces.values_mut() {
        face.corner_uvs.fill([0.; 2]);
    }
    source
}
fn leg() -> PolyMesh {
    apply(
        &PolyMesh::default(),
        Operation::MultiSweep {
            params: multi_sweep::Params {
                side_v_policy: multi_sweep::SideVPolicy::ChordDistance,
                profile: vec![
                    [-1., -0.6],
                    [0.4, -0.6],
                    [0.4, -0.2],
                    [1., -0.2],
                    [1., 0.6],
                    [-1., 0.6],
                ],
                holes: vec![],
                spans: vec![multi_sweep::Span {
                    control_points: [
                        [0., 0., 0.],
                        [0.1, 0., 0.65],
                        [0.3, 0., 1.35],
                        [0.6, 0., 2.],
                    ],
                    segments: 24,
                    scale: [[0.18, 0.12], [0.162, 0.105], [0.117, 0.075], [0.063, 0.045]],
                    twist: [0., 0.15, 0.3, 0.45],
                }],
                up: [0., 1., 0.],
                capped: true,
                material: 2,
            },
        },
    )
}

#[test]
fn displacement_packing_omission_preserves_legacy_serialization_and_source() {
    let source = sphere();
    let before = source.clone();
    let old = derived::inspect_lod_feasibility(&source, &[80, 78], LodMethod::Qem).unwrap();
    let wrapper =
        derived::inspect_lod_feasibility_with_max_error(&source, &[80, 78], LodMethod::Qem, None)
            .unwrap();
    assert_eq!(old, wrapper);
    let value = serde_json::to_value(&wrapper).unwrap();
    assert!(value.get("displacement_packing").is_none());
    assert_eq!(serde_json::to_value(old).unwrap(), value);
    assert_eq!(source, before);
}

#[test]
fn displacement_packing_zero_has_a_cutoff_but_above_floor_is_not_reachability() {
    let source = sphere();
    for method in [LodMethod::Qem, LodMethod::QuadAware] {
        let report =
            derived::inspect_lod_feasibility_with_max_error(&source, &[80, 79], method, Some(0.))
                .unwrap();
        let proof = report.displacement_packing.unwrap();
        assert!(proof.applicable);
        assert_eq!(proof.effective_radius, 0.);
        assert_eq!(proof.witness_vertices.len(), 42);
        assert!(proof.witness_vertices.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(proof.necessary_vertex_floor, Some(42));
        assert_eq!(report.necessary_triangle_floor, Some(80));
        assert_eq!(
            report.targets[0].status,
            LodFeasibilityStatus::NotProvenImpossible
        );
        assert_eq!(
            report.targets[1].proof,
            Some(LodImpossibilityProof::BelowDisplacementPackingFloor)
        );
        assert!(!proof.work_limited);
        assert!(proof.pair_tests <= proof.pair_test_limit);
    }
    let report =
        derived::inspect_lod_feasibility_with_max_error(&source, &[78], LodMethod::Qem, Some(0.5))
            .unwrap();
    assert_eq!(
        report.targets[0].status,
        LodFeasibilityStatus::NotProvenImpossible
    );
    let actual = derived::simplify_with_options(
        &source,
        78,
        0.5,
        &LodOptions {
            method: LodMethod::Qem,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(actual.lod.target_reached);
    assert_eq!(actual.lod.actual_triangles, 78);
    assert!(actual.max_cluster_error <= 0.5);
}

#[test]
fn displacement_packing_keyed_leg_supplies_a_verified_necessary_floor() {
    let source = leg();
    assert_eq!(source.vertices.len(), 150);
    let before = source.clone();
    let report = derived::inspect_lod_feasibility_with_max_error(
        &source,
        &[196, 186, 156],
        LodMethod::Qem,
        Some(0.04),
    )
    .unwrap();
    assert_eq!(report.source_triangles, 296);
    assert!(
        report.topology.closed
            && report.topology.connected
            && report.topology.one_cycle_vertex_links
            && report.topology.euler_characteristic_two
    );
    let proof = report.displacement_packing.unwrap();
    assert!(proof.applicable);
    assert_eq!(proof.witness_vertices.len(), 95);
    assert_eq!(proof.necessary_triangle_floor, Some(186));
    assert_eq!(report.necessary_triangle_floor, Some(186));
    assert_eq!(
        report.targets[0].status,
        LodFeasibilityStatus::NotProvenImpossible
    );
    assert_eq!(
        report.targets[1].status,
        LodFeasibilityStatus::NotProvenImpossible
    );
    assert_eq!(
        report.targets[2].proof,
        Some(LodImpossibilityProof::BelowDisplacementPackingFloor)
    );
    // Independently verify each witness pair using an axis gap. The fixture is
    // far from roundoff boundaries; numerical boundary tests are internal.
    for (i, a) in proof.witness_vertices.iter().enumerate() {
        for b in &proof.witness_vertices[..i] {
            assert!((0..3).any(|k| {
                (f64::from(source.vertices[a][k]) - f64::from(source.vertices[b][k])).abs()
                    > 2. * proof.effective_radius
            }));
        }
    }
    assert_eq!(source, before);
}

#[test]
fn displacement_packing_does_not_add_pin_and_cover_floors_or_accept_invalid_radii() {
    let mut source = sphere();
    for edge in source.edges.values_mut() {
        edge.crease = 1.;
    }
    let report = derived::inspect_lod_feasibility_with_max_error(
        &source,
        &[79],
        LodMethod::Qem,
        Some(f32::MAX),
    )
    .unwrap();
    let proof = report.displacement_packing.unwrap();
    assert_eq!(proof.witness_vertices.len(), 1);
    assert_eq!(proof.necessary_triangle_floor, Some(0));
    assert_eq!(report.necessary_triangle_floor, Some(80));
    assert_eq!(
        report.targets[0].proof,
        Some(LodImpossibilityProof::BelowPersistentProtectedVertexFloor)
    );
    for radius in [-1., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(
            derived::inspect_lod_feasibility_with_max_error(
                &source,
                &[79],
                LodMethod::Qem,
                Some(radius)
            )
            .is_err()
        );
    }
}

#[test]
fn displacement_packing_declines_open_genus_multiple_components_and_legacy_method() {
    let sheet = apply(
        &PolyMesh::default(),
        Operation::Game(GameOperation::Create {
            surface: Surface::Grid {
                size: [2.; 2],
                divisions: [2; 2],
            },
            origin: [0.; 3],
            material: 0,
        }),
    );
    let torus = apply(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Torus {
            major_radius: 2.,
            minor_radius: 0.5,
            segments: 8,
            minor_segments: 6,
        }),
    );
    let two = apply(
        &sphere(),
        Operation::Game(GameOperation::Create {
            surface: Surface::Icosphere {
                radius: 1.,
                subdivisions: 0,
            },
            origin: [4., 0., 0.],
            material: 0,
        }),
    );
    for source in [sheet, torus, two, PolyMesh::default()] {
        let report = derived::inspect_lod_feasibility_with_max_error(
            &source,
            &[1],
            LodMethod::Qem,
            Some(0.),
        )
        .unwrap();
        let proof = report.displacement_packing.unwrap();
        assert!(!proof.applicable);
        assert!(!proof.unavailable_reasons.is_empty());
        assert!(proof.witness_vertices.is_empty());
        assert_eq!(proof.necessary_triangle_floor, None);
        assert_eq!(proof.pair_tests, 0);
    }
    let report = derived::inspect_lod_feasibility_with_max_error(
        &sphere(),
        &[79],
        LodMethod::Midpoint,
        Some(0.),
    )
    .unwrap();
    assert!(!report.displacement_packing.unwrap().applicable);
    let mut invalid = sphere();
    invalid.vertices.insert(VertexId(invalid.next_id), [5.; 3]);
    invalid.next_id += 1;
    assert!(
        derived::inspect_lod_feasibility_with_max_error(&invalid, &[79], LodMethod::Qem, Some(0.))
            .is_err()
    );
    let mut invalid = sphere();
    let ids = invalid.vertices.keys().copied().take(2).collect::<Vec<_>>();
    invalid.vertices.insert(ids[1], invalid.vertices[&ids[0]]);
    assert!(
        derived::inspect_lod_feasibility_with_max_error(&invalid, &[79], LodMethod::Qem, Some(0.))
            .is_err()
    );
}
