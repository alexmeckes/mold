use mesh_model::*;
fn solid(p: Primitive, offset: [f32; 3]) -> PolyMesh {
    let m =
        evaluate_reference(&plan(&PolyMesh::default(), &Operation::Primitive(p)).unwrap()).unwrap();
    evaluate_reference(
        &plan(
            &m,
            &Operation::Transform {
                vertices: m.vertices.keys().copied().collect(),
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset,
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn cube(size: f32, offset: [f32; 3]) -> PolyMesh {
    solid(Primitive::Box { size: [size; 3] }, offset)
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let p = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                / 6.
        })
        .sum()
}
#[test]
fn exact_boolean_crossing_coplanar_identical_disjoint_and_cavity() {
    for (offset, size, volumes) in [
        ([1., 0., 0.], 2., [12., 4., 4.]),
        ([2., 0., 0.], 2., [16., 8., 0.]),
        ([0.; 3], 2., [8., 0., 8.]),
        ([4., 0., 0.], 2., [16., 8., 0.]),
        ([0.; 3], 1., [8., 7., 1.]),
    ] {
        let source = cube(2., [0.; 3]);
        let mut operand = cube(size, offset);
        for f in operand.faces.values_mut() {
            f.material = 7;
            f.shading = FaceShading::Smooth;
        }
        for (kind, expected) in [
            BooleanKind::Union,
            BooleanKind::Difference,
            BooleanKind::Intersection,
        ]
        .into_iter()
        .zip(volumes)
        {
            let p = plan(
                &source,
                &Operation::Boolean {
                    kind,
                    operand: Box::new(operand.clone()),
                },
            )
            .unwrap();
            let actual = evaluate_reference(&p).unwrap();
            validate(&actual).unwrap();
            assert!(
                (volume(&actual) - expected).abs() < 1e-8,
                "{kind:?} offset{offset:?} volume{}",
                volume(&actual)
            );
            assert!(
                p.provenance
                    .values()
                    .flatten()
                    .all(|id| source.faces.contains_key(id))
            );
            for id in &p.output_roles["operand_surfaces"] {
                assert_eq!(actual.faces[id].material, 7);
                assert_eq!(actual.faces[id].shading, FaceShading::Smooth);
                assert!(p.provenance[id].is_empty());
            }
            if kind == BooleanKind::Difference && size == 1. {
                assert!(!p.output_roles["cut_surfaces"].is_empty());
                assert!(
                    plan(
                        &actual,
                        &Operation::Boolean {
                            kind,
                            operand: Box::new(operand.clone())
                        }
                    )
                    .is_err(),
                    "nonconvex cavity source explicitly unsupported"
                );
            }
        }
    }
}
#[test]
fn convex_nonbox_clipping_has_independent_prism_volume() {
    // Octagonal prisms translated vertically have identical cross sections;
    // overlapping height1 of2, unionheight3, differenceheight1.
    let source = solid(
        Primitive::Cylinder {
            radius: 1.,
            height: 2.,
            segments: 8,
        },
        [0.; 3],
    );
    let operand = solid(
        Primitive::Cylinder {
            radius: 1.,
            height: 2.,
            segments: 8,
        },
        [0., 0., 1.],
    );
    let area = 4. * std::f64::consts::FRAC_1_SQRT_2;
    for (kind, height) in [
        (BooleanKind::Union, 3.),
        (BooleanKind::Difference, 1.),
        (BooleanKind::Intersection, 1.),
    ] {
        let p = plan(
            &source,
            &Operation::Boolean {
                kind,
                operand: Box::new(operand.clone()),
            },
        )
        .unwrap();
        let m = evaluate_reference(&p).unwrap();
        assert!((volume(&m) - area * height).abs() < 1e-5);
    }
}
#[test]
fn boolean_tangent_edges_open_and_inward_inputs_reject() {
    let source = cube(2., [0.; 3]);
    let tangent = cube(2., [2., 2., 0.]);
    assert!(
        plan(
            &source,
            &Operation::Boolean {
                kind: BooleanKind::Union,
                operand: Box::new(tangent)
            }
        )
        .is_err()
    );
    let open = solid(Primitive::Plane { size: [2.; 2] }, [0.; 3]);
    assert!(
        plan(
            &source,
            &Operation::Boolean {
                kind: BooleanKind::Difference,
                operand: Box::new(open)
            }
        )
        .is_err()
    );
    let mut inward = source.clone();
    for f in inward.faces.values_mut() {
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    assert!(
        plan(
            &source,
            &Operation::Boolean {
                kind: BooleanKind::Intersection,
                operand: Box::new(inward)
            }
        )
        .is_err()
    );
}

#[test]
fn oblique_convex_clipping_preserves_volume_identities_and_edge_attributes() {
    let mut source = cube(2., [0.; 3]);
    for e in source.edges.values_mut() {
        e.seam = true;
        e.crease = 0.5;
    }
    let operand0 = cube(2., [0.; 3]);
    let operand = evaluate_reference(
        &plan(
            &operand0,
            &Operation::Transform {
                vertices: operand0.vertices.keys().copied().collect(),
                matrix: [[1., 0.5, 0.], [0., 1., 0.25], [0., 0., 1.]],
                offset: [0.25, 0.5, 0.25],
            },
        )
        .unwrap(),
    )
    .unwrap();
    let mut volumes = vec![];
    for kind in [
        BooleanKind::Union,
        BooleanKind::Difference,
        BooleanKind::Intersection,
    ] {
        let p = plan(
            &source,
            &Operation::Boolean {
                kind,
                operand: Box::new(operand.clone()),
            },
        )
        .unwrap();
        let m = evaluate_reference(&p).unwrap();
        validate(&m).unwrap();
        assert!(m.edges.values().any(|e| e.seam && e.crease == 0.5));
        volumes.push(volume(&m));
    }
    assert!((volumes[0] + volumes[2] - 16.).abs() < 2e-5);
    assert!((volumes[1] + volumes[2] - 8.).abs() < 2e-5);
}

#[test]
fn isolated_points_reject_and_operand_has_upfront_budget() {
    let source = cube(2., [0.; 3]);
    let mut invalid = source.clone();
    let id = VertexId(invalid.next_id);
    invalid.next_id += 1;
    invalid.vertices.insert(id, [1000.; 3]);
    assert!(
        plan(
            &invalid,
            &Operation::Boolean {
                kind: BooleanKind::Difference,
                operand: Box::new(cube(1., [0.; 3]))
            }
        )
        .is_err()
    );
    let mut operand = cube(1., [0.; 3]);
    while operand.vertices.len() <= 256 {
        let id = VertexId(operand.next_id);
        operand.next_id += 1;
        operand.vertices.insert(id, [1000.; 3]);
    }
    let error = plan(
        &source,
        &Operation::Boolean {
            kind: BooleanKind::Difference,
            operand: Box::new(operand),
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("256 input"));
}
