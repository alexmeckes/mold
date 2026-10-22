use mesh_model::*;

fn evaluate(mesh: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(mesh, &op).unwrap()).unwrap()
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
fn shape(mesh: &PolyMesh, center: [f32; 3], radii: [f32; 3], strength: f32) -> Operation {
    Operation::Spherize {
        vertices: mesh.vertices.keys().copied().collect(),
        center,
        radii,
        strength,
    }
}
fn attributed(mesh: &mut PolyMesh) {
    for (&id, f) in &mut mesh.faces {
        f.material = 8;
        f.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            id,
            (0..f.vertices.len())
                .map(|i| [i as f32 / 8., 0.5, 1., 1.])
                .collect(),
        );
    }
    for e in mesh.edges.values_mut() {
        e.seam = true;
        e.crease = 0.375;
    }
}
fn assert_fields(a: &PolyMesh, b: &PolyMesh) {
    assert_eq!(a.faces, b.faces);
    assert_eq!(a.edges, b.edges);
    assert_eq!(a.game_attributes, b.game_attributes);
    assert_eq!(a.next_id, b.next_id);
}
#[test]
fn sphere_has_independent_radial_positions_and_preserves_all_attached_fields() {
    let mut mesh = plane();
    attributed(&mut mesh);
    let before = mesh.clone();
    let p = plan(&mesh, &shape(&mesh, [0.; 3], [2.; 3], 1.)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (&id, q) in &out.vertices {
        let old = mesh.vertices[&id];
        assert!((q[0] - old[0] * 2f32.sqrt()).abs() < 1e-7);
        assert!((q[1] - old[1] * 2f32.sqrt()).abs() < 1e-7);
        assert_eq!(q[2], 0.);
        assert!((q.iter().map(|v| v * v).sum::<f32>() - 4.).abs() < 1e-6);
    }
    assert_fields(&mesh, &out);
    assert_eq!(mesh, before);
    assert_eq!(p.vertex_roles["moved"].len(), 4);
    assert_eq!(p.vertex_roles["selected"].len(), 4);
    assert_eq!(p.output_roles["faces"].len(), 1);
    let face = *mesh.faces.keys().next().unwrap();
    assert_eq!(p.provenance[&face], vec![face]);
}
#[test]
fn ellipsoid_uses_world_axes_and_preserves_rays_in_three_dimensions() {
    let mesh = import("v 1 0 0\nv 0 1 0\nv 0 0 1\nf 1 2 3\n");
    let out = evaluate(&mesh, shape(&mesh, [0.; 3], [2., 3., 4.], 1.));
    for (&id, old) in &mesh.vertices {
        let q = out.vertices[&id];
        let k = old.iter().position(|&x| x == 1.).unwrap();
        assert_eq!(q[k], [2., 3., 4.][k]);
        for (j, &component) in q.iter().enumerate() {
            if j != k {
                assert_eq!(component, 0.);
            }
        }
    }
    let mesh = import("v 1 1 1\nv -1 1 1\nv 1 -1 1\nf 1 2 3\n");
    let out = evaluate(&mesh, shape(&mesh, [0.; 3], [2., 3., 4.], 1.));
    let scale = 1. / (0.25f64 + 1. / 9. + 1. / 16.).sqrt();
    for (&id, q) in &out.vertices {
        for (k, &component) in q.iter().enumerate() {
            assert!((f64::from(component) - f64::from(mesh.vertices[&id][k]) * scale).abs() < 1e-7);
        }
        assert!((q[0] * q[0] / 4. + q[1] * q[1] / 9. + q[2] * q[2] / 16. - 1.).abs() < 1e-6);
    }
}
#[test]
fn strength_blends_from_original_position_and_selection_order_is_stable() {
    let mesh = plane();
    let mut op = shape(&mesh, [0.; 3], [2.; 3], 0.25);
    let out = evaluate(&mesh, op.clone());
    let factor = 0.75 + 0.25 * 2f32.sqrt();
    for (&id, q) in &out.vertices {
        for (k, &component) in q.iter().enumerate() {
            assert!((component - mesh.vertices[&id][k] * factor).abs() < 1e-7);
        }
    }
    if let Operation::Spherize { vertices, .. } = &mut op {
        vertices.reverse();
    }
    assert_eq!(out, evaluate(&mesh, op));
}
#[test]
fn explicit_center_translates_sphere_without_implicit_fitting() {
    let mesh = import("v 11 2 3\nv 10 3 3\nv 10 2 4\nf 1 2 3\n");
    let out = evaluate(&mesh, shape(&mesh, [10., 2., 3.], [2.; 3], 1.));
    for (&id, q) in &out.vertices {
        let old = mesh.vertices[&id];
        for k in 0..3 {
            assert_eq!(q[k], [10., 2., 3.][k] + 2. * (old[k] - [10., 2., 3.][k]));
        }
    }
}
#[test]
fn partial_selection_preserves_unselected_vertices_and_rejects_ordinary_warp() {
    let mesh = plane();
    let id = *mesh.vertices.keys().next().unwrap();
    let before = mesh.clone();
    let op = Operation::Spherize {
        vertices: vec![id],
        center: [0., 0., 1.],
        radii: [2.; 3],
        strength: 0.25,
    };
    assert!(plan(&mesh, &op).unwrap_err().to_string().contains("planar"));
    assert_eq!(mesh, before);
    let mut mesh = mesh;
    mesh.faces.values_mut().next().unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    let out = evaluate(&mesh, op);
    for (&v, p) in &mesh.vertices {
        if v != id {
            assert_eq!(out.vertices[&v], *p);
        }
    }
    assert_fields(&mesh, &out);
}
#[test]
fn already_spherical_input_is_an_exact_noop_with_named_selection() {
    let mesh = import("v 1 0 0\nv 0 1 0\nv 0 0 1\nf 1 2 3\n");
    let p = plan(&mesh, &shape(&mesh, [0.; 3], [1.; 3], 1.)).unwrap();
    assert!(p.vertex_roles["moved"].is_empty());
    assert_eq!(p.vertex_roles["selected"].len(), 3);
    assert_eq!(evaluate_reference(&p).unwrap(), mesh);
}
#[test]
fn invalid_parameters_and_selection_reject_atomically() {
    let mesh = plane();
    let before = mesh.clone();
    for strength in [0., -1., 1.01, f32::NAN, f32::INFINITY] {
        assert!(plan(&mesh, &shape(&mesh, [0.; 3], [2.; 3], strength)).is_err());
    }
    for radii in [
        [0., 1., 1.],
        [-1., 1., 1.],
        [f32::NAN, 1., 1.],
        [f32::INFINITY, 1., 1.],
    ] {
        assert!(plan(&mesh, &shape(&mesh, [0.; 3], radii, 1.)).is_err());
    }
    assert!(plan(&mesh, &shape(&mesh, [f32::NAN, 0., 0.], [1.; 3], 1.)).is_err());
    let id = *mesh.vertices.keys().next().unwrap();
    for vertices in [
        vec![],
        vec![id, id],
        vec![VertexId(u64::MAX)],
        vec![id; 4097],
    ] {
        assert!(
            plan(
                &mesh,
                &Operation::Spherize {
                    vertices,
                    center: [0.; 3],
                    radii: [1.; 3],
                    strength: 1.
                }
            )
            .is_err()
        );
    }
    assert_eq!(mesh, before);
}
#[test]
fn center_and_near_center_reject_even_when_projection_would_be_finite() {
    for tiny in [0., 1e-10] {
        let mesh = import(&format!("v {tiny} 0 0\nv 1 1 0\nv -1 1 0\nf 1 2 3\n"));
        let before = mesh.clone();
        assert!(
            plan(&mesh, &shape(&mesh, [0.; 3], [1.; 3], 1.))
                .unwrap_err()
                .to_string()
                .contains("center")
        );
        assert_eq!(mesh, before);
    }
}
#[test]
fn projection_cannot_collapse_an_incident_edge_or_invert_triangle() {
    let mesh = import("v 1 0 0\nv 2 0 0\nv 1 1 0\nf 1 2 3\n");
    assert!(plan(&mesh, &shape(&mesh, [0.; 3], [1.; 3], 1.)).is_err());
    let mesh = import("v 1 0 0\nv 2 0 0\nv 1 1 0\nf 1 2 3\n");
    let id = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [2., 0., 0.])
        .unwrap()
        .0;
    assert!(
        plan(
            &mesh,
            &Operation::Spherize {
                vertices: vec![id],
                center: [0.; 3],
                radii: [0.5; 3],
                strength: 1.
            }
        )
        .unwrap_err()
        .to_string()
        .contains("invert")
    );
}
#[test]
fn distant_frames_tiny_motion_and_extreme_anisotropy_reject() {
    let mesh = plane();
    let before = mesh.clone();
    for (center, radii, strength) in [
        (
            [3_298_534_883_328., 4_398_046_511_104., 0.],
            [5_497_558_138_880.; 3],
            0.5,
        ),
        (
            [3_298_534_883_328., 4_398_046_511_104., 0.],
            [5_497_558_138_880.; 3],
            f32::MIN_POSITIVE,
        ),
    ] {
        let error = plan(&mesh, &shape(&mesh, center, radii, strength)).unwrap_err();
        assert!(error.to_string().contains("conditioning"), "{error}");
    }
    assert_eq!(mesh, before);
    // A direction with no component on the tiny-radius axis amplifies radial
    // direction uncertainty; reject rather than inventing an ellipsoid ray.
    let mesh = import("v 1 0 1\nv -1 0 1\nv 1 0 -1\nf 1 2 3\n");
    let err = plan(&mesh, &shape(&mesh, [0.; 3], [1., 1e-16, 1.], 0.5)).unwrap_err();
    assert!(err.to_string().contains("conditioning"), "{err}");
}
#[test]
fn small_motion_at_large_coordinates_rejects_f32_loss() {
    let mut mesh = plane();
    for p in mesh.vertices.values_mut() {
        p[0] += 1_000_000.;
    }
    let err = plan(&mesh, &shape(&mesh, [1_000_000., 0., 0.], [2.; 3], 1.)).unwrap_err();
    assert!(err.to_string().contains("f32"), "{err}");
}
#[test]
fn source_triangle_budget_precedes_invalid_geometry() {
    let mut mesh = plane();
    let f = mesh.faces.values().next().unwrap().clone();
    for i in 0..300 {
        let mut f = f.clone();
        f.vertices = (1..=64).map(VertexId).collect();
        f.corner_uvs = vec![[0.; 2]; 64];
        mesh.faces.insert(FaceId(1000 + i), f);
    }
    assert!(
        plan(&mesh, &shape(&mesh, [0.; 3], [2.; 3], 1.))
            .unwrap_err()
            .to_string()
            .contains("16384 triangles")
    );
}
