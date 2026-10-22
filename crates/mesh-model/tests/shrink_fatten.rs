use mesh_model::{shrink_fatten::NormalMode, *};

fn evaluate(mesh: &PolyMesh, operation: Operation) -> PolyMesh {
    evaluate_reference(&plan(mesh, &operation).unwrap()).unwrap()
}
fn plane() -> PolyMesh {
    evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
    )
}
fn import(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn vertex(mesh: &PolyMesh, p: [f32; 3]) -> VertexId {
    *mesh.vertices.iter().find(|(_, q)| **q == p).unwrap().0
}
fn shape(
    mesh: &PolyMesh,
    vertices: Vec<VertexId>,
    distance: f32,
    normal_mode: NormalMode,
) -> Result<OperationPlan, ModelError> {
    plan(
        mesh,
        &Operation::ShrinkFatten {
            vertices,
            distance,
            normal_mode,
        },
    )
}
fn close(a: [f32; 3], b: [f64; 3]) {
    for k in 0..3 {
        assert!((f64::from(a[k]) - b[k]).abs() < 2e-7, "{a:?} != {b:?}");
    }
}

#[test]
fn signed_planar_offsets_preserve_ids_topology_and_all_attached_fields() {
    let mut mesh = plane();
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(id, face.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.8, 1.]; face.vertices.len()]);
    }
    for edge in mesh.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.375;
    }
    let before = mesh.clone();
    for normal_mode in [NormalMode::AreaWeighted, NormalMode::AngleWeighted] {
        for distance in [-0.25, 0.25] {
            let ids = mesh.vertices.keys().copied().collect::<Vec<_>>();
            let p = shape(&mesh, ids.clone(), distance, normal_mode).unwrap();
            let out = evaluate_reference(&p).unwrap();
            for (&id, &point) in &mesh.vertices {
                assert_eq!(out.vertices[&id], [point[0], point[1], distance]);
            }
            assert_eq!(out.faces, mesh.faces);
            assert_eq!(out.edges, mesh.edges);
            assert_eq!(out.game_attributes, mesh.game_attributes);
            assert_eq!(out.next_id, mesh.next_id);
            assert_eq!(p.vertex_roles["moved"], ids);
            assert_eq!(
                p.output_roles["faces"],
                mesh.faces.keys().copied().collect::<Vec<_>>()
            );
            for &id in mesh.faces.keys() {
                assert_eq!(p.provenance[&id], vec![id]);
            }
        }
    }
    assert_eq!(mesh, before);
}

#[test]
fn weighting_uses_all_incident_source_triangles_with_independent_expected_normals() {
    let mesh = import("v 0 0 0\nv 4 0 0\nv 0 2 0\nv 0 0 1\nf 1 2 3\nf 2 1 4\n");
    let a = vertex(&mesh, [0.; 3]);
    for (mode, expected) in [
        (
            NormalMode::AreaWeighted,
            [0., 0.25 / 5_f64.sqrt(), 0.5 / 5_f64.sqrt()],
        ),
        (
            NormalMode::AngleWeighted,
            [0., 0.25 / 2_f64.sqrt(), 0.25 / 2_f64.sqrt()],
        ),
    ] {
        let p = shape(&mesh, vec![a], 0.25, mode).unwrap();
        let out = evaluate_reference(&p).unwrap();
        close(out.vertices[&a], expected);
        assert_eq!(p.output_roles["faces"].len(), 2);
        for (&id, &point) in &mesh.vertices {
            if id != a {
                assert_eq!(out.vertices[&id], point);
            }
        }
    }
}

#[test]
fn simultaneous_normals_are_from_source_and_selection_order_is_irrelevant() {
    let mesh = import("v 0 0 0\nv 4 0 0\nv 0 2 0\nv 0 0 1\nf 1 2 3\nf 2 1 4\n");
    let a = vertex(&mesh, [0.; 3]);
    let b = vertex(&mesh, [4., 0., 0.]);
    for mode in [NormalMode::AreaWeighted, NormalMode::AngleWeighted] {
        let out = evaluate_reference(&shape(&mesh, vec![a, b], 0.1, mode).unwrap()).unwrap();
        let reversed = evaluate_reference(&shape(&mesh, vec![b, a], 0.1, mode).unwrap()).unwrap();
        assert_eq!(out, reversed);
        for id in [a, b] {
            let independent =
                evaluate_reference(&shape(&mesh, vec![id], 0.1, mode).unwrap()).unwrap();
            assert_eq!(out.vertices[&id], independent.vertices[&id]);
        }
    }
}

#[test]
fn angle_weighted_box_offset_has_analytic_corner_positions_and_stays_planar() {
    let mesh = evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    for distance in [-0.25, 0.25] {
        let out = evaluate_reference(
            &shape(
                &mesh,
                mesh.vertices.keys().copied().collect(),
                distance,
                NormalMode::AngleWeighted,
            )
            .unwrap(),
        )
        .unwrap();
        let scale = 1. + f64::from(distance) / 3_f64.sqrt();
        for (&id, point) in &mesh.vertices {
            close(out.vertices[&id], point.map(|v| f64::from(v) * scale));
        }
        assert_eq!(out.faces, mesh.faces);
        assert_eq!(out.edges, mesh.edges);
    }
}

#[test]
fn ordinary_polygons_reject_warping_while_explicit_diagonals_are_preserved() {
    let mut mesh = plane();
    let a = vertex(&mesh, [-1., -1., 0.]);
    let before = mesh.clone();
    assert!(
        shape(&mesh, vec![a], 0.1, NormalMode::AreaWeighted)
            .unwrap_err()
            .to_string()
            .contains("planar")
    );
    assert_eq!(mesh, before);
    let face = *mesh.faces.keys().next().unwrap();
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        mesh.faces.get_mut(&face).unwrap().quad_diagonal = Some(diagonal);
        let out =
            evaluate_reference(&shape(&mesh, vec![a], 0.1, NormalMode::AreaWeighted).unwrap())
                .unwrap();
        assert_eq!(out.vertices[&a], [-1., -1., 0.1]);
        assert_eq!(out.faces, mesh.faces);
        assert_eq!(out.edges, mesh.edges);
    }
}

#[test]
fn invalid_parameters_and_unknown_or_duplicate_vertices_are_rejected() {
    let mesh = plane();
    let a = *mesh.vertices.keys().next().unwrap();
    for distance in [0., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert!(shape(&mesh, vec![a], distance, NormalMode::AreaWeighted).is_err());
    }
    for ids in [vec![], vec![a, a], vec![VertexId(u64::MAX)], vec![a; 257]] {
        assert!(shape(&mesh, ids, 0.1, NormalMode::AreaWeighted).is_err());
    }
}

#[test]
fn source_triangle_budget_precedes_source_geometry_validation() {
    let mut mesh = PolyMesh::default();
    mesh.vertices.insert(VertexId(1), [0.; 3]);
    for i in 0..300 {
        mesh.faces.insert(
            FaceId(i + 100),
            PolyFace {
                vertices: (1..=64).map(VertexId).collect(),
                corner_uvs: vec![[0.; 2]; 64],
                material: 0,
                hole_starts: vec![],
                hole_names: vec![],
                quad_diagonal: None,
                shading: Default::default(),
            },
        );
    }
    let error = shape(&mesh, vec![VertexId(1)], 0.1, NormalMode::AreaWeighted).unwrap_err();
    assert!(error.to_string().contains("16384 triangles"), "{error}");
}

#[test]
fn full_candidate_validation_rejects_remote_surface_intersection_atomically() {
    let mesh =
        import("v 0 0 0\nv 2 0 0\nv 0 2 0\nv .4 .4 .5\nv .7 .4 .5\nv .4 .7 .5\nf 1 2 3\nf 4 5 6\n");
    let before = mesh.clone();
    let a = vertex(&mesh, [0.; 3]);
    assert!(shape(&mesh, vec![a], 1., NormalMode::AreaWeighted).is_err());
    assert_eq!(mesh, before);
}

#[test]
fn unresolved_small_normal_motion_at_large_coordinates_is_rejected() {
    let mesh = import("v 0 0 1000000\nv 2 0 1000000\nv 0 2 1000000\nf 1 2 3\n");
    let error = shape(
        &mesh,
        vec![vertex(&mesh, [0., 0., 1_000_000.])],
        0.01,
        NormalMode::AreaWeighted,
    )
    .unwrap_err();
    assert!(error.to_string().contains("dimension-relative"), "{error}");
}

#[test]
fn vertices_without_incident_triangles_reject_instead_of_choosing_an_arbitrary_direction() {
    let mut mesh = PolyMesh::default();
    let a = VertexId(mesh.next_id);
    mesh.next_id += 1;
    mesh.vertices.insert(a, [0.; 3]);
    for mode in [NormalMode::AreaWeighted, NormalMode::AngleWeighted] {
        let error = shape(&mesh, vec![a], 0.1, mode).unwrap_err();
        assert!(error.to_string().contains("affected faces"), "{error}");
    }
}

#[test]
fn affected_holes_are_explicitly_rejected() {
    let mesh = evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [4.; 2],
                },
                holes: vec![ProfileHole {
                    name: "bore".into(),
                    shape: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [1.; 2],
                    },
                }],
            },
        }),
    );
    let error = shape(
        &mesh,
        vec![vertex(&mesh, [-2., -2., 0.])],
        0.1,
        NormalMode::AreaWeighted,
    )
    .unwrap_err();
    assert!(error.to_string().contains("no holes"), "{error}");
}

#[test]
fn valid_near_cancelling_fan_rejects_normal_roundoff_amplification_atomically() {
    // The exact area-vector sum is (b-a) cross (c-d), with zero Z. Before
    // conditioning rejection, a 2.22e-16 cross/sum residual produced a spurious
    // -1.20e-5 Z displacement, although final f64-to-f32 rounding passed.
    let mesh = import(concat!(
        "v 8.444218623152706e-16 7.579544097189466e-16 0\n",
        "v 1.1308573484420776 -0.24108324944972992 0\n",
        "v 0.011274721473455429 1.1074012517929077 0\n",
        "v 0.011274721473455429 1.1074012517929077 3.999999984016789e-12\n",
        "f 1 2 3\nf 2 1 4\n",
    ));
    validate(&mesh).unwrap();
    let before = mesh.clone();
    let a = *mesh
        .vertices
        .iter()
        .find(|(_, p)| p[0].abs() < 1e-12 && p[1].abs() < 1e-12)
        .unwrap()
        .0;
    for mode in [NormalMode::AreaWeighted, NormalMode::AngleWeighted] {
        let error = shape(&mesh, vec![a], 0.25, mode).unwrap_err();
        assert!(
            error.to_string().contains("normal conditioning bound"),
            "{error}"
        );
        assert_eq!(mesh, before);
    }
}
