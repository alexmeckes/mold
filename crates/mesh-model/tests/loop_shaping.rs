use mesh_model::*;

fn evaluate(mesh: &PolyMesh, operation: Operation) -> PolyMesh {
    evaluate_reference(&plan(mesh, &operation).unwrap()).unwrap()
}
fn import(text: &str) -> PolyMesh {
    obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn plane() -> PolyMesh {
    evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
    )
}
fn vertex(mesh: &PolyMesh, p: [f32; 3]) -> VertexId {
    *mesh.vertices.iter().find(|(_, q)| **q == p).unwrap().0
}
fn edge(mesh: &PolyMesh, a: VertexId, b: VertexId) -> EdgeId {
    *mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0
}
fn circularize(mesh: &PolyMesh, radii: [f32; 2], strength: f32) -> Operation {
    Operation::CircularizeLoop {
        edges: mesh.edges.keys().copied().collect(),
        center: [0.; 3],
        normal: [0., 0., 1.],
        axis: [1., 0., 0.],
        radii,
        strength,
    }
}
fn attributed(mesh: &mut PolyMesh) {
    for (&id, face) in &mut mesh.faces {
        face.material = 9;
        face.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(id, face.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            id,
            (0..face.vertices.len())
                .map(|i| [i as f32 / 8., 0.5, 1., 1.])
                .collect(),
        );
    }
    for e in mesh.edges.values_mut() {
        e.seam = true;
        e.crease = 0.375;
    }
}
fn assert_attached(before: &PolyMesh, after: &PolyMesh) {
    assert_eq!(before.faces, after.faces);
    assert_eq!(before.edges, after.edges);
    assert_eq!(before.game_attributes, after.game_attributes);
    assert_eq!(before.next_id, after.next_id);
}
#[test]
fn circularize_has_analytic_ellipse_positions_and_preserves_attached_fields() {
    let mut mesh = plane();
    attributed(&mut mesh);
    let before = mesh.clone();
    let p = plan(&mesh, &circularize(&mesh, [2., 1.], 1.)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let expected = (0.8f64).sqrt();
    for (&id, q) in &out.vertices {
        let old = mesh.vertices[&id];
        assert!((f64::from(q[0]) - f64::from(old[0]) * expected).abs() < 1e-7);
        assert!((f64::from(q[1]) - f64::from(old[1]) * expected).abs() < 1e-7);
        assert!((q[0] * q[0] / 4. + q[1] * q[1] - 1.).abs() < 1e-6);
        assert_eq!(q[2], 0.);
    }
    assert_attached(&mesh, &out);
    assert_eq!(mesh, before);
    assert_eq!(p.vertex_roles["moved"].len(), 4);
    assert_eq!(p.edge_roles["loop"].len(), 4);
    assert_eq!(p.output_roles["faces"].len(), 1);
    let face = *mesh.faces.keys().next().unwrap();
    assert_eq!(p.provenance[&face], vec![face]);
}
#[test]
fn circularize_blends_from_original_positions_and_preserves_angular_distribution() {
    let mesh = import("v 2 0 0\nv 1 1 0\nv 0 1 0\nv -1 0 0\nv 0 -2 0\nf 1 2 3 4 5\n");
    let out = evaluate(&mesh, circularize(&mesh, [1., 1.], 0.5));
    let id = vertex(&mesh, [1., 1., 0.]);
    let expected = 0.5 + 0.5 / 2f32.sqrt();
    assert!((out.vertices[&id][0] - expected).abs() < 1e-7);
    assert_eq!(out.vertices[&vertex(&mesh, [2., 0., 0.])], [1.5, 0., 0.]);
    assert_eq!(out.vertices[&vertex(&mesh, [0., 1., 0.])], [0., 1., 0.]);
    let mut operation = circularize(&mesh, [1., 1.], 0.5);
    if let Operation::CircularizeLoop { edges, .. } = &mut operation {
        edges.reverse();
    }
    assert_eq!(out, evaluate(&mesh, operation));
}
#[test]
fn spacing_chain_uses_source_arc_length_and_implicit_endpoint_pins() {
    let mut mesh = import("v 0 0 0\nv .5 0 0\nv 2 0 0\nv 4 0 0\nv 4 2 0\nv 0 2 0\nf 1 2 3 4 5 6\n");
    attributed(&mut mesh);
    let vertices =
        [[0., 0., 0.], [0.5, 0., 0.], [2., 0., 0.], [4., 0., 0.]].map(|p| vertex(&mesh, p));
    let edges = vertices
        .windows(2)
        .map(|v| edge(&mesh, v[0], v[1]))
        .collect::<Vec<_>>();
    let operation = Operation::SpaceLoop {
        edges: edges.clone(),
        pins: vec![],
        strength: 1.,
    };
    let p = plan(&mesh, &operation).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((out.vertices[&vertices[1]][0] - 4. / 3.).abs() < 1e-7);
    assert!((out.vertices[&vertices[2]][0] - 8. / 3.).abs() < 1e-7);
    assert_eq!(out.vertices[&vertices[0]], mesh.vertices[&vertices[0]]);
    assert_eq!(out.vertices[&vertices[3]], mesh.vertices[&vertices[3]]);
    assert_eq!(p.vertex_roles["pins"].len(), 2);
    assert_eq!(p.vertex_roles["moved"].len(), 2);
    assert_attached(&mesh, &out);
    let pinned = evaluate(
        &mesh,
        Operation::SpaceLoop {
            edges: edges.clone(),
            pins: vec![vertices[2]],
            strength: 0.5,
        },
    );
    assert_eq!(pinned.vertices[&vertices[1]], [0.75, 0., 0.]);
    assert_eq!(pinned.vertices[&vertices[2]], [2., 0., 0.]);
    let mut reverse = edges;
    reverse.reverse();
    assert_eq!(
        out,
        evaluate(
            &mesh,
            Operation::SpaceLoop {
                edges: reverse,
                pins: vec![],
                strength: 1.
            }
        )
    );
}
#[test]
fn spacing_bent_chain_samples_original_polyline_instead_of_chord() {
    let mesh = import("v 0 0 0\nv 1 0 0\nv 1 3 0\nv -2 3 0\nv -2 0 0\nf 1 2 3 4 5\n");
    let a = vertex(&mesh, [0., 0., 0.]);
    let b = vertex(&mesh, [1., 0., 0.]);
    let c = vertex(&mesh, [1., 3., 0.]);
    let out = evaluate(
        &mesh,
        Operation::SpaceLoop {
            edges: vec![edge(&mesh, a, b), edge(&mesh, b, c)],
            pins: vec![],
            strength: 1.,
        },
    );
    assert_eq!(out.vertices[&b], [1., 1., 0.]);
    assert_eq!(out.vertices[&a], [0., 0., 0.]);
    assert_eq!(out.vertices[&c], [1., 3., 0.]);
}
#[test]
fn spacing_closed_loop_requires_pin_and_supports_multiple_intervals() {
    let mesh = import("v 0 0 0\nv .5 0 0\nv 2 0 0\nv 4 0 0\nv 4 2 0\nv 0 2 0\nf 1 2 3 4 5 6\n");
    let edges = mesh.edges.keys().copied().collect::<Vec<_>>();
    let a = vertex(&mesh, [0., 0., 0.]);
    let b = vertex(&mesh, [4., 0., 0.]);
    let c = vertex(&mesh, [4., 2., 0.]);
    let d = vertex(&mesh, [0., 2., 0.]);
    assert!(
        plan(
            &mesh,
            &Operation::SpaceLoop {
                edges: edges.clone(),
                pins: vec![],
                strength: 1.
            }
        )
        .unwrap_err()
        .to_string()
        .contains("explicit pin")
    );
    let out = evaluate(
        &mesh,
        Operation::SpaceLoop {
            edges: edges.clone(),
            pins: vec![a, b, c, d],
            strength: 1.,
        },
    );
    assert!((out.vertices[&vertex(&mesh, [0.5, 0., 0.])][0] - 4. / 3.).abs() < 1e-7);
    for v in [a, b, c, d] {
        assert_eq!(out.vertices[&v], mesh.vertices[&v]);
    }
    // One pin is sufficient; a regular loop already has equal arc spacing.
    let square = plane();
    let p = *square.vertices.keys().next().unwrap();
    let plan = plan(
        &square,
        &Operation::SpaceLoop {
            edges: square.edges.keys().copied().collect(),
            pins: vec![p],
            strength: 1.,
        },
    )
    .unwrap();
    assert_eq!(evaluate_reference(&plan).unwrap(), square);
    assert!(plan.vertex_roles["moved"].is_empty());
}
#[test]
fn selected_topology_and_parameters_reject_atomically() {
    let mesh = plane();
    let before = mesh.clone();
    let edges = mesh.edges.keys().copied().collect::<Vec<_>>();
    let pin = *mesh.vertices.keys().next().unwrap();
    for selected in [
        vec![],
        vec![edges[0]; 3],
        edges[..3].to_vec(),
        vec![EdgeId(u64::MAX); 3],
    ] {
        let mut op = circularize(&mesh, [1.; 2], 1.);
        if let Operation::CircularizeLoop { edges, .. } = &mut op {
            *edges = selected;
        }
        assert!(plan(&mesh, &op).is_err());
    }
    for pins in [vec![pin, pin], vec![VertexId(u64::MAX)]] {
        assert!(
            plan(
                &mesh,
                &Operation::SpaceLoop {
                    edges: edges.clone(),
                    pins,
                    strength: 1.
                }
            )
            .is_err()
        );
    }
    for strength in [0., -1., 1.01, f32::INFINITY, f32::NAN] {
        assert!(plan(&mesh, &circularize(&mesh, [1.; 2], strength)).is_err());
    }
    for radii in [[0., 1.], [-1., 1.], [f32::NAN, 1.]] {
        assert!(plan(&mesh, &circularize(&mesh, radii, 1.)).is_err());
    }
    for (normal, axis) in [
        ([0.; 3], [1., 0., 0.]),
        ([0., 0., 1.], [0., 0., 1.]),
        ([0., 0., 1.], [f32::NAN, 0., 0.]),
    ] {
        let mut op = circularize(&mesh, [1.; 2], 1.);
        if let Operation::CircularizeLoop {
            normal: n, axis: a, ..
        } = &mut op
        {
            *n = normal;
            *a = axis;
        }
        assert!(plan(&mesh, &op).is_err());
    }
    assert_eq!(mesh, before);
}
#[test]
fn disconnected_and_branched_edges_reject() {
    let mesh = import(
        "v 0 0 0\nv 1 0 0\nv 0 1 0\nv -1 0 0\nv 0 -1 0\nf 1 2 3\nf 1 3 4\nf 1 4 5\nf 1 5 2\n",
    );
    let center = vertex(&mesh, [0.; 3]);
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&center))
        .map(|(&id, _)| id)
        .take(3)
        .collect();
    assert!(
        plan(
            &mesh,
            &Operation::SpaceLoop {
                edges,
                pins: vec![],
                strength: 1.
            }
        )
        .unwrap_err()
        .to_string()
        .contains("unbranched")
    );
    let mesh = import("v 0 0 0\nv 1 0 0\nv 0 1 0\nv 3 0 0\nv 4 0 0\nv 3 1 0\nf 1 2 3\nf 4 5 6\n");
    assert!(
        plan(&mesh, &circularize(&mesh, [1.; 2], 1.))
            .unwrap_err()
            .to_string()
            .contains("connected")
    );
}
#[test]
fn explicit_diagonal_and_warped_quad_are_retained_but_ordinary_warp_rejects() {
    let mut mesh = plane();
    let face = *mesh.faces.keys().next().unwrap();
    mesh.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::OneThree);
    let corner = vertex(&mesh, [1., 1., 0.]);
    mesh.vertices.get_mut(&corner).unwrap()[2] = 0.25;
    attributed(&mut mesh);
    validate(&mesh).unwrap();
    let out = evaluate(&mesh, circularize(&mesh, [1.; 2], 1.));
    assert_attached(&mesh, &out);
    assert!(out.vertices.values().all(|p| p[2] == 0.));
    let mesh = evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| mesh.vertices[v][2] == 1.))
        .map(|(&id, _)| id)
        .collect();
    assert!(
        plan(
            &mesh,
            &Operation::CircularizeLoop {
                edges,
                center: [0., 0., 1.],
                normal: [0., 1., 1.],
                axis: [1., 0., 0.],
                radii: [1.; 2],
                strength: 0.25
            }
        )
        .unwrap_err()
        .to_string()
        .contains("planar")
    );
}
#[test]
fn small_motion_at_large_coordinates_rejects_precision_loss() {
    let mesh = plane();
    let mesh = evaluate(
        &mesh,
        Operation::Transform {
            vertices: mesh.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [1_000_000., 0., 0.],
        },
    );
    let mut op = circularize(&mesh, [1.; 2], 1.);
    if let Operation::CircularizeLoop { center, .. } = &mut op {
        *center = [1_000_000., 0., 0.];
    }
    assert!(
        plan(&mesh, &op)
            .unwrap_err()
            .to_string()
            .contains("dimension-relative")
    );
}
#[test]
fn source_triangle_budget_precedes_geometry_validation() {
    let mut mesh = plane();
    let face = mesh.faces.values().next().unwrap().clone();
    for i in 0..300 {
        let mut f = face.clone();
        f.vertices = (1..=64).map(VertexId).collect();
        f.corner_uvs = vec![[0.; 2]; 64];
        mesh.faces.insert(FaceId(i + 1000), f);
    }
    assert!(
        plan(&mesh, &circularize(&mesh, [1.; 2], 1.))
            .unwrap_err()
            .to_string()
            .contains("16384 triangles")
    );
}

#[test]
fn circularize_rejects_ill_conditioned_remote_frame_even_when_output_or_motion_is_local() {
    let mesh = plane();
    let before = mesh.clone();
    for strength in [0.5, f32::MIN_POSITIVE] {
        let operation = Operation::CircularizeLoop {
            edges: mesh.edges.keys().copied().collect(),
            center: [3_298_534_883_328., 4_398_046_511_104., 0.],
            normal: [0., 0., 1.],
            axis: [3., 4., 0.],
            radii: [5_497_558_138_880.; 2],
            strength,
        };
        let error = plan(&mesh, &operation).unwrap_err();
        assert!(error.to_string().contains("conditioning bound"), "{error}");
        assert_eq!(mesh, before);
    }
}

#[test]
fn well_conditioned_already_circular_input_can_publish_no_movement() {
    let mesh = import("v 1 0 0\nv 0 1 0\nv -1 0 0\nv 0 -1 0\nf 1 2 3 4\n");
    let p = plan(&mesh, &circularize(&mesh, [1.; 2], 1.)).unwrap();
    assert_eq!(evaluate_reference(&p).unwrap(), mesh);
    assert!(p.vertex_roles["moved"].is_empty());
}

#[test]
fn circularize_rejects_numerically_manufactured_direction_on_normal_axis() {
    let mesh = import("v 3 4 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
    let operation = Operation::CircularizeLoop {
        edges: mesh.edges.keys().copied().collect(),
        center: [0.; 3],
        normal: [3., 4., 0.],
        axis: [-4., 3., 0.],
        radii: [1.; 2],
        strength: 0.5,
    };
    let before = mesh.clone();
    let error = plan(&mesh, &operation).unwrap_err();
    assert!(error.to_string().contains("conditioning bound"), "{error}");
    assert_eq!(mesh, before);
}

#[test]
fn circularize_rejects_direction_error_amplified_by_extreme_ellipse_aspect_ratio() {
    let mesh = import("v 3 4 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
    let operation = Operation::CircularizeLoop {
        edges: mesh.edges.keys().copied().collect(),
        center: [0.; 3],
        normal: [0., 0., 1.],
        axis: [3., 4., 0.],
        radii: [1., 1e-16],
        strength: 0.5,
    };
    let before = mesh.clone();
    let error = plan(&mesh, &operation).unwrap_err();
    assert!(error.to_string().contains("conditioning bound"), "{error}");
    assert_eq!(mesh, before);
}
