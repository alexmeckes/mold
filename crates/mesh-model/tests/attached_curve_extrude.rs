use mesh_model::attached_curve_extrude::Params;
use mesh_model::multi_sweep::Span;
use mesh_model::*;

fn plane() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn span(points: [[f32; 3]; 4], segments: u32) -> Span {
    Span {
        control_points: points,
        segments,
        scale: [[1.; 2]; 4],
        twist: [0.; 4],
    }
}
fn straight() -> Params {
    Params {
        spans: vec![
            span([[0., 0., 0.], [0., 0., 1.], [0., 0., 2.], [0., 0., 3.]], 4),
            span([[0., 0., 3.], [0., 0., 4.], [0., 0., 5.], [0., 0., 6.]], 4),
        ],
        up: [1., 0., 0.],
    }
}
fn op(mesh: &PolyMesh, params: Params) -> Operation {
    Operation::ExtrudeAlongCurve {
        edges: mesh.edges.keys().copied().collect(),
        params,
    }
}
fn area(mesh: &PolyMesh, faces: &[FaceId]) -> f64 {
    faces
        .iter()
        .map(|id| {
            let f = &mesh.faces[id];
            face_triangles(mesh, f)
                .unwrap()
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| mesh.vertices[&f.vertices[i]].map(f64::from));
                    let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
                    let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
                    let cross = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    cross.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.
                })
                .sum::<f64>()
        })
        .sum()
}
#[test]
fn two_spans_reuse_root_have_independent_area_and_frontier_continuation() {
    let source = plane();
    let p = plan(&source, &op(&source, straight())).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.vertices.len(), 36);
    assert_eq!(out.faces.len(), 33);
    assert_eq!(p.output_roles["sides"].len(), 32);
    assert_eq!(p.output_roles["span_1"].len(), 16);
    assert_eq!(p.output_roles["span_2"].len(), 16);
    assert_eq!(p.edge_roles["frontier"].len(), 4);
    assert_eq!(p.edge_roles["frontier"], p.edge_roles["top"]);
    assert_eq!(p.vertex_roles["frontier"], p.vertex_roles["top"]);
    assert!((area(&out, &p.output_roles["sides"]) - 48.).abs() < 1e-10);
    for (&v, q) in &source.vertices {
        assert_eq!(&out.vertices[&v], q);
    }
    for v in &p.vertex_roles["top"] {
        assert_eq!(out.vertices[v][2], 6.);
    }
    for id in &p.edge_roles["root"] {
        let e = &out.edges[id];
        assert_eq!(
            out.faces
                .values()
                .filter(
                    |f| f.vertices.contains(&e.vertices[0]) && f.vertices.contains(&e.vertices[1])
                )
                .count(),
            2
        );
    }
    let next = plan(
        &out,
        &Operation::ExtrudeEdges {
            edges: p.edge_roles["frontier"].clone(),
            offset: [0., 0., 1.],
            segments: 1,
        },
    )
    .unwrap();
    validate(&evaluate_reference(&next).unwrap()).unwrap();
    let mut reversed = match op(&source, straight()) {
        Operation::ExtrudeAlongCurve { edges, params } => (edges, params),
        _ => unreachable!(),
    };
    reversed.0.reverse();
    assert_eq!(
        p.topology,
        plan(
            &source,
            &Operation::ExtrudeAlongCurve {
                edges: reversed.0,
                params: reversed.1
            }
        )
        .unwrap()
        .topology
    );
}
#[test]
fn planar_curve_transport_scale_twist_matches_independent_terminal_frame() {
    let source = plane();
    let mut params = straight();
    params.spans[1].control_points = [[0., 0., 3.], [0., 0., 4.], [0.5, 0., 5.], [1., 0., 6.]];
    params.spans[1].scale = [[1., 1.], [1., 1.], [0.9, 0.8], [0.8, 0.7]];
    params.spans[1].twist = [0., 0., 0.1, 0.2];
    let p = plan(&source, &op(&source, params)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    // In this XZ plane, minimal transport has N=(2,0,-1)/sqrt(5), B=(0,1,0).
    let (s, c) = 0.2f64.sin_cos();
    let expected = source
        .vertices
        .values()
        .map(|r| {
            let x = f64::from(r[0]) * 0.8 * c - f64::from(r[1]) * 0.7 * s;
            let y = f64::from(r[0]) * 0.8 * s + f64::from(r[1]) * 0.7 * c;
            [1. + 2. * x / 5f64.sqrt(), y, 6. - x / 5f64.sqrt()]
        })
        .collect::<Vec<_>>();
    for v in &p.vertex_roles["top"] {
        let q = out.vertices[v];
        assert!(
            expected
                .iter()
                .any(|p| (0..3).all(|k| (p[k] - f64::from(q[k])).abs() < 1e-6))
        );
    }
    validate(&out).unwrap();
}
#[test]
fn source_and_generated_attributes_have_explicit_policy() {
    let mut source = plane();
    let owner = *source.faces.keys().next().unwrap();
    let f = source.faces.get_mut(&owner).unwrap();
    f.material = 7;
    f.shading = FaceShading::Smooth;
    f.corner_uvs = vec![[2., 3.], [4., 5.], [6., 7.], [8., 9.]];
    source
        .game_attributes
        .uv1
        .insert(owner, f.corner_uvs.clone());
    source.game_attributes.colors.insert(
        owner,
        vec![
            [1., 0., 0., 1.],
            [0., 1., 0., 1.],
            [0., 0., 1., 1.],
            [1.; 4],
        ],
    );
    for e in source.edges.values_mut() {
        e.crease = 0.375;
        e.seam = false;
    }
    let before = source.clone();
    let p = plan(&source, &op(&source, straight())).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(source, before);
    assert_eq!(source.faces[&owner], out.faces[&owner]);
    assert_eq!(
        source.game_attributes.uv1[&owner],
        out.game_attributes.uv1[&owner]
    );
    assert_eq!(
        source.game_attributes.colors[&owner],
        out.game_attributes.colors[&owner]
    );
    for (&id, e) in &source.edges {
        assert_eq!(&out.edges[&id], e);
    }
    for id in &p.output_roles["sides"] {
        let f = &out.faces[id];
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        assert_eq!(f.corner_uvs, vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]]);
        assert_eq!(out.game_attributes.uv1[id], f.corner_uvs);
        let colors = &out.game_attributes.colors[id];
        assert_eq!(colors[0], colors[3]);
        assert_eq!(colors[1], colors[2]);
        assert!(source.game_attributes.colors[&owner].contains(&colors[0]));
        assert!(source.game_attributes.colors[&owner].contains(&colors[1]));
        assert_eq!(p.provenance[id], vec![owner]);
    }
    for id in &p.edge_roles["frontier"] {
        assert!(out.edges[id].seam);
        assert_eq!(out.edges[id].crease, 0.375);
    }
    let plain = plane();
    let p = plan(&plain, &op(&plain, straight())).unwrap();
    assert!(p.topology.game_attributes.uv1.is_empty());
    assert!(p.topology.game_attributes.colors.is_empty());
}
#[test]
fn rejects_invalid_boundaries_controls_precision_and_contacts_without_mutation() {
    let source = plane();
    let before = source.clone();
    let mut bad = vec![];
    let mut p = straight();
    p.up = [0., 0., 1.];
    bad.push(p);
    let mut p = straight();
    p.spans[1].control_points[0][0] = 0.1;
    bad.push(p);
    let mut p = straight();
    p.spans[0].scale[0] = [0.9, 1.];
    bad.push(p);
    let mut p = straight();
    p.spans[0].control_points[0][0] = 0.1;
    bad.push(p);
    let mut p = straight();
    p.spans[1].twist[3] = f32::NAN;
    bad.push(p);
    let mut p = straight();
    p.spans[0].control_points[1][2] = 1e-12;
    bad.push(p);
    // Last interval is much shorter than early intervals; f32 endpoint audit must use it.
    let mut p = straight();
    p.spans[1].control_points = [
        [0., 0., 3.],
        [0., 0., 4.],
        [0., 0., 4.],
        [0., 0., 4.0000005],
    ];
    p.spans[1].segments = 128;
    bad.push(p);
    // Collapse the final section into thin triangles with large coordinate rounding error.
    let mut p = straight();
    p.spans[1].scale[3] = [1e-7, 1.];
    bad.push(p);
    for p in bad {
        assert!(plan(&source, &op(&source, p)).is_err());
        assert_eq!(source, before);
    }
    let mut edges = source.edges.keys().copied().collect::<Vec<_>>();
    edges.pop();
    assert!(
        plan(
            &source,
            &Operation::ExtrudeAlongCurve {
                edges,
                params: straight()
            }
        )
        .is_err()
    );
    let mut malformed = source.clone();
    malformed.vertices.insert(VertexId(99999), [f32::NAN; 3]);
    let mut oversized = straight();
    oversized.spans[0].segments = u32::MAX;
    let error = plan(&malformed, &op(&source, oversized))
        .unwrap_err()
        .to_string();
    assert!(error.contains("budget"), "{error}");
    // A path that travels back through the root is rejected by turn/contact validation.
    let mut p = straight();
    p.spans[1].control_points = [[0., 0., 3.], [0., 0., 4.], [0., 0., -2.], [0., 0., -3.]];
    assert!(plan(&source, &op(&source, p)).is_err());
    assert_eq!(source, before);
}

#[test]
fn rejects_remote_surface_contact_and_interior_edges_atomically() {
    let mut source = plane();
    let edges = source.edges.keys().copied().collect::<Vec<_>>();
    // Independently author a larger parallel blocker, separated from the source.
    let blocker = plane();
    for (&id, &p) in &blocker.vertices {
        source
            .vertices
            .insert(VertexId(id.0 + 100), [p[0] * 2., p[1] * 2., 3.]);
    }
    for (&id, face) in &blocker.faces {
        let mut f = face.clone();
        f.vertices = f.vertices.iter().map(|v| VertexId(v.0 + 100)).collect();
        source.faces.insert(FaceId(id.0 + 100), f);
    }
    for (&id, edge) in &blocker.edges {
        let mut e = edge.clone();
        e.vertices = e.vertices.map(|v| VertexId(v.0 + 100));
        source.edges.insert(EdgeId(id.0 + 100), e);
    }
    source.next_id += 100;
    validate(&source).unwrap();
    let before = source.clone();
    let error = plan(
        &source,
        &Operation::ExtrudeAlongCurve {
            edges,
            params: straight(),
        },
    )
    .unwrap_err();
    assert!(matches!(error, ModelError::Intersection { .. }), "{error}");
    assert_eq!(source, before);

    let solid = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(
        plan(
            &solid,
            &Operation::ExtrudeAlongCurve {
                edges: solid.edges.keys().take(4).copied().collect(),
                params: straight()
            }
        )
        .is_err()
    );
}

#[test]
fn nonplanar_boundary_and_remote_rounding_are_rejected() {
    let mut warped = plane();
    warped.faces.values_mut().next().unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    warped.vertices.values_mut().next().unwrap()[2] = 0.25;
    validate(&warped).unwrap();
    assert!(plan(&warped, &op(&warped, straight())).is_err());
    let mut remote = plane();
    for v in remote.vertices.values_mut() {
        v[0] += 1_000_000.;
    }
    let mut p = straight();
    p.spans[1].control_points = [[0., 0., 3.], [0., 0., 4.], [0.5, 0., 5.], [1., 0., 6.]];
    for s in &mut p.spans {
        for q in &mut s.control_points {
            q[0] += 1_000_000.;
        }
    }
    validate(&remote).unwrap();
    assert!(plan(&remote, &op(&remote, p)).is_err());
}

#[test]
fn initial_plane_start_and_tangent_must_resolve_at_the_final_thin_section() {
    let source = plane();
    let mut p = straight();
    p.spans[1].scale[3] = [1. / 1024.; 2];
    assert!(plan(&source, &op(&source, p.clone())).is_ok());
    // This mismatch is allowed by the early root-edge tolerance, but exceeds
    // final-feature tolerance after shrinking the terminal section 1024-fold.
    for s in &mut p.spans {
        for q in &mut s.control_points {
            q[0] = 1e-6;
        }
    }
    let error = plan(&source, &op(&source, p)).unwrap_err().to_string();
    assert!(
        error.contains("root plane/start/tangent residual"),
        "{error}"
    );
    let mut p = straight();
    p.spans[1].scale[3] = [1. / 1024.; 2];
    p.spans[0].control_points[1][0] = 1e-6;
    let error = plan(&source, &op(&source, p)).unwrap_err().to_string();
    assert!(
        error.contains("root plane/start/tangent residual"),
        "{error}"
    );
}
