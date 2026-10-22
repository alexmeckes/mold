use mesh_model::*;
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
fn slide(
    mesh: &PolyMesh,
    rails: Vec<[VertexId; 2]>,
    factor: f32,
) -> Result<OperationPlan, ModelError> {
    plan(
        mesh,
        &Operation::VertexSlide {
            vertices: rails.iter().map(|r| r[0]).collect(),
            rails,
            factor,
        },
    )
}
fn area(mesh: &PolyMesh) -> f64 {
    mesh.faces
        .values()
        .flat_map(|face| {
            face_triangles(mesh, face)
                .unwrap()
                .into_iter()
                .map(move |t| t.map(|i| mesh.vertices[&face.vertices[i]].map(f64::from)))
        })
        .map(|[a, b, c]| {
            let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
            let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
            let n = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            n.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.
        })
        .sum()
}
fn attributed(mesh: &mut PolyMesh) {
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|uv| uv.map(|v| v * 0.5))
                .collect(),
        );
        mesh.game_attributes.colors.insert(
            id,
            (0..face.vertices.len())
                .map(|i| [i as f32 / 8., 0.25, 0.75, 1.])
                .collect(),
        );
    }
    for edge in mesh.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.375;
    }
}
#[test]
fn ordinary_quad_slide_has_analytic_geometry_and_attached_fields() {
    let mut mesh = plane();
    attributed(&mut mesh);
    let before = mesh.clone();
    let from = vertex(&mesh, [-1., -1., 0.]);
    let to = vertex(&mesh, [1., -1., 0.]);
    let p = slide(&mesh, vec![[from, to]], 0.25).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.vertices[&from], [-0.5, -1., 0.]);
    assert!((area(&out) - 3.5).abs() < 1e-12);
    assert_eq!(out.faces, before.faces);
    assert_eq!(out.edges, before.edges);
    assert_eq!(out.game_attributes, before.game_attributes);
    assert_eq!(out.next_id, before.next_id);
    assert_eq!(mesh, before);
    assert_eq!(p.vertex_roles["moved"], vec![from]);
    assert_eq!(
        p.output_roles["faces"],
        mesh.faces.keys().copied().collect::<Vec<_>>()
    );
    assert_eq!(p.edge_roles["rails"].len(), 1);
    for (&id, position) in &mesh.vertices {
        if id != from {
            assert_eq!(out.vertices[&id], *position);
        }
    }
}
#[test]
fn all_incident_triangles_move_together_even_across_nonplanar_fold() {
    let mesh = import("v 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nf 1 2 3\nf 2 1 4\n");
    let from = vertex(&mesh, [0., 0., 0.]);
    let to = vertex(&mesh, [2., 0., 0.]);
    let p = slide(&mesh, vec![[from, to]], 0.25).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.vertices[&from], [0.5, 0., 0.]);
    assert_eq!(p.output_roles["faces"].len(), 2);
    assert!((area(&out) - 3.).abs() < 1e-12);
}
#[test]
fn multiple_vertices_resolve_original_rails_simultaneously_and_order_independently() {
    let mesh = plane();
    let a = vertex(&mesh, [-1., -1., 0.]);
    let b = vertex(&mesh, [1., -1., 0.]);
    let c = vertex(&mesh, [1., 1., 0.]);
    let d = vertex(&mesh, [-1., 1., 0.]);
    let p = slide(&mesh, vec![[a, b], [d, c]], 0.5).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((area(&out) - 2.).abs() < 1e-12);
    assert_eq!(out.vertices[&a], [0., -1., 0.]);
    assert_eq!(out.vertices[&d], [0., 1., 0.]);
    assert_eq!(
        out,
        evaluate_reference(&slide(&mesh, vec![[d, c], [a, b]], 0.5).unwrap()).unwrap()
    );
}
#[test]
fn explicit_quad_diagonal_is_retained_for_planar_and_warped_slides() {
    for warped in [false, true] {
        let mut mesh = plane();
        let id = *mesh.faces.keys().next().unwrap();
        mesh.faces.get_mut(&id).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        if warped {
            let corner = vertex(&mesh, [1., 1., 0.]);
            mesh.vertices.get_mut(&corner).unwrap()[2] = 0.25;
        }
        attributed(&mut mesh);
        validate(&mesh).unwrap();
        let from = vertex(&mesh, [-1., -1., 0.]);
        let to = vertex(&mesh, [1., -1., 0.]);
        let out = evaluate_reference(&slide(&mesh, vec![[from, to]], 0.25).unwrap()).unwrap();
        assert_eq!(out.faces, mesh.faces);
        assert_eq!(out.game_attributes, mesh.game_attributes);
        assert_eq!(out.edges, mesh.edges);
        assert_eq!(out.faces[&id].quad_diagonal, Some(QuadDiagonal::ZeroTwo));
    }
}
#[test]
fn ordinary_polygon_warping_and_invalid_rails_fail_atomically() {
    let mesh = evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    let a = vertex(&mesh, [-1., -1., -1.]);
    let b = vertex(&mesh, [1., -1., -1.]);
    let before = mesh.clone();
    assert!(
        slide(&mesh, vec![[a, b]], 0.25)
            .unwrap_err()
            .to_string()
            .contains("planar")
    );
    assert_eq!(mesh, before);
    let mesh = plane();
    let a = vertex(&mesh, [-1., -1., 0.]);
    let b = vertex(&mesh, [1., -1., 0.]);
    let c = vertex(&mesh, [1., 1., 0.]);
    for op in [
        Operation::VertexSlide {
            vertices: vec![a],
            rails: vec![[a, c]],
            factor: 0.5,
        },
        Operation::VertexSlide {
            vertices: vec![a, b],
            rails: vec![[a, b], [b, a]],
            factor: 0.5,
        },
        Operation::VertexSlide {
            vertices: vec![a],
            rails: vec![[b, a]],
            factor: 0.5,
        },
        Operation::VertexSlide {
            vertices: vec![a],
            rails: vec![],
            factor: 0.5,
        },
        Operation::VertexSlide {
            vertices: vec![a, a],
            rails: vec![[a, b], [a, b]],
            factor: 0.5,
        },
    ] {
        assert!(plan(&mesh, &op).is_err());
    }
    for factor in [0., 1., -0.5, f32::NAN, f32::INFINITY] {
        assert!(slide(&mesh, vec![[a, b]], factor).is_err());
    }
}
#[test]
fn source_triangle_budget_is_checked_before_geometry_validation() {
    let mut mesh = PolyMesh::default();
    mesh.vertices.insert(VertexId(1), [0.; 3]);
    mesh.vertices.insert(VertexId(2), [1., 0., 0.]);
    mesh.edges.insert(
        EdgeId(50000),
        PolyEdge {
            vertices: [VertexId(1), VertexId(2)],
            seam: false,
            crease: 0.,
        },
    );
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
    let error = slide(&mesh, vec![[VertexId(1), VertexId(2)]], 0.5).unwrap_err();
    assert!(error.to_string().contains("16384 triangles"), "{error}");
}
#[test]
fn unresolved_small_movement_at_large_coordinates_is_rejected() {
    let mesh = plane();
    let mesh = evaluate(
        &mesh,
        Operation::Transform {
            vertices: mesh.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [1_000_000., 0., 0.],
        },
    );
    let from = vertex(&mesh, [999_999., -1., 0.]);
    let to = vertex(&mesh, [1_000_001., -1., 0.]);
    assert!(
        slide(&mesh, vec![[from, to]], 0.01)
            .unwrap_err()
            .to_string()
            .contains("dimension-relative")
    );
}
#[test]
fn whole_mesh_intersection_with_remote_surface_is_rejected() {
    let mesh = import(
        "v 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nv .4 .4 .5\nv .6 .4 .5\nv .5 .6 .5\nf 1 2 3\nf 2 1 4\nf 5 6 7\n",
    );
    let from = vertex(&mesh, [0., 0., 0.]);
    let to = vertex(&mesh, [0., 0., 2.]);
    let before = mesh.clone();
    assert!(slide(&mesh, vec![[from, to]], 0.5).is_err());
    assert_eq!(mesh, before);
}
#[test]
fn simple_concave_polygon_can_slide_while_affected_holes_reject_explicitly() {
    let mesh = evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Polygon {
                    points: vec![[0., 0.], [3., 0.], [3., 1.], [1., 1.], [1., 3.], [0., 3.]],
                },
                holes: vec![],
            },
        }),
    );
    let from = vertex(&mesh, [0., 0., 0.]);
    let to = vertex(&mesh, [3., 0., 0.]);
    let out = evaluate_reference(&slide(&mesh, vec![[from, to]], 0.125).unwrap()).unwrap();
    assert!((area(&out) - 4.4375).abs() < 1e-12);
    let ring = evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0., 0.],
                    size: [4., 4.],
                },
                holes: vec![ProfileHole {
                    name: "bore".into(),
                    shape: ProfileShape::Rectangle {
                        center: [0., 0.],
                        size: [1., 1.],
                    },
                }],
            },
        }),
    );
    let from = vertex(&ring, [-2., -2., 0.]);
    let to = vertex(&ring, [2., -2., 0.]);
    assert!(
        slide(&ring, vec![[from, to]], 0.25)
            .unwrap_err()
            .to_string()
            .contains("no holes")
    );
}

#[test]
fn authored_nonaffine_fields_survive_explicit_diagonal_choices_and_warped_clear_rejects() {
    let mut mesh = plane();
    let face = *mesh.faces.keys().next().unwrap();
    let uv = vec![[0., 0.], [0., 0.], [1., 1.], [0., 0.]];
    mesh.faces.get_mut(&face).unwrap().corner_uvs = uv.clone();
    mesh.game_attributes.uv1.insert(face, uv);
    mesh.game_attributes.colors.insert(
        face,
        vec![
            [0., 0., 0., 1.],
            [0., 0., 0., 1.],
            [1., 1., 1., 1.],
            [0., 0., 0., 1.],
        ],
    );
    for diagonal in [
        Some(QuadDiagonal::ZeroTwo),
        Some(QuadDiagonal::OneThree),
        None,
    ] {
        let out = evaluate(
            &mesh,
            Operation::SetQuadDiagonal {
                faces: vec![face],
                diagonal,
            },
        );
        assert_eq!(out.faces[&face].corner_uvs, mesh.faces[&face].corner_uvs);
        assert_eq!(out.game_attributes, mesh.game_attributes);
        assert_eq!(out.edges, mesh.edges);
        assert_eq!(out.vertices, mesh.vertices);
        mesh = out;
    }
    let mut warped = mesh.clone();
    warped.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    let corner = vertex(&warped, [1., 1., 0.]);
    warped.vertices.get_mut(&corner).unwrap()[2] = 0.25;
    validate(&warped).unwrap();
    let before = warped.clone();
    assert!(
        plan(
            &warped,
            &Operation::SetQuadDiagonal {
                faces: vec![face],
                diagonal: None
            }
        )
        .is_err()
    );
    assert_eq!(warped, before);
}
