use mesh_model::*;
use std::collections::BTreeSet;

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
fn offset(mesh: &PolyMesh, distance: f32, miter_limit: f32) -> Operation {
    Operation::OffsetEdgeLoop {
        edges: mesh.edges.keys().copied().collect(),
        distance,
        miter_limit,
    }
}
fn area(mesh: &PolyMesh) -> f64 {
    mesh.faces
        .values()
        .flat_map(|face| {
            face_triangles(mesh, face)
                .unwrap()
                .into_iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| mesh.vertices[&face.vertices[i]].map(f64::from));
                    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.
                })
                .collect::<Vec<_>>()
        })
        .sum()
}
#[test]
fn square_offset_has_physical_distance_attached_strip_and_reusable_frontier() {
    let mesh = plane();
    let before = mesh.clone();
    let p = plan(&mesh, &offset(&mesh, 0.25, 4.)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.vertices.len(), 8);
    assert_eq!(out.faces.len(), 5);
    assert_eq!(out.edges.len(), 12);
    assert_eq!(p.output_roles["sides"].len(), 4);
    assert_eq!(p.edge_roles["root"].len(), 4);
    assert_eq!(p.edge_roles["frontier"].len(), 4);
    for v in &p.vertex_roles["frontier"] {
        let q = out.vertices[v];
        assert_eq!(q[0].abs(), 1.25);
        assert_eq!(q[1].abs(), 1.25);
        assert_eq!(q[2], 0.);
    }
    assert!((area(&out) - 6.25).abs() < 1e-10);
    for (&id, face) in &mesh.faces {
        assert_eq!(out.faces[&id], *face);
    }
    for (&id, pos) in &mesh.vertices {
        assert_eq!(out.vertices[&id], *pos);
    }
    for edge in &p.edge_roles["root"] {
        let pair = out.edges[edge].vertices;
        assert_eq!(
            out.faces
                .values()
                .filter(|f| pair.iter().all(|v| f.vertices.contains(v)))
                .count(),
            2
        );
    }
    let next = evaluate(
        &out,
        Operation::OffsetEdgeLoop {
            edges: p.edge_roles["frontier"].clone(),
            distance: 0.25,
            miter_limit: 4.,
        },
    );
    assert!((area(&next) - 9.).abs() < 1e-10);
    assert_eq!(mesh, before);
}
#[test]
fn offset_is_selection_order_independent_and_works_in_an_oblique_plane() {
    let mesh = plane();
    let mesh = evaluate(
        &mesh,
        Operation::Transform {
            vertices: mesh.vertices.keys().copied().collect(),
            matrix: [[1., 0., 0.], [0., 0.6, -0.8], [0., 0.8, 0.6]],
            offset: [0., 0., 0.],
        },
    );
    let mut op = offset(&mesh, 0.25, 4.);
    let out = evaluate(&mesh, op.clone());
    if let Operation::OffsetEdgeLoop { edges, .. } = &mut op {
        edges.reverse();
    }
    assert_eq!(out, evaluate(&mesh, op));
    for p in out.vertices.values().filter(|p| p[0].abs() > 1.) {
        assert!((p[0].abs() - 1.25).abs() < 1e-6);
        assert!((p[1].abs() - 0.75).abs() < 1e-6);
        assert!((p[2].abs() - 1.).abs() < 1e-6);
    }
}
#[test]
fn outward_tracks_incident_winding_even_when_normals_are_reversed() {
    let mesh = import("v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nf 4 3 2 1\n");
    let p = plan(&mesh, &offset(&mesh, 0.25, 4.)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((area(&out) + 6.25).abs() < 1e-10);
    for v in &p.vertex_roles["frontier"] {
        assert_eq!(out.vertices[v][0].abs(), 1.25);
    }
}
#[test]
fn concave_boundary_keeps_parallel_physical_edge_distance() {
    let mesh = import("v 0 0 0\nv 3 0 0\nv 3 1 0\nv 1 1 0\nv 1 3 0\nv 0 3 0\nf 1 2 3 4 5 6\n");
    let p = plan(&mesh, &offset(&mesh, 0.25, 4.)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((area(&out) - 8.25).abs() < 1e-10);
    let points = p.vertex_roles["frontier"]
        .iter()
        .map(|v| out.vertices[v])
        .collect::<Vec<_>>();
    for p in [
        [-0.25, -0.25, 0.],
        [3.25, -0.25, 0.],
        [3.25, 1.25, 0.],
        [1.25, 1.25, 0.],
        [1.25, 3.25, 0.],
        [-0.25, 3.25, 0.],
    ] {
        assert!(points.contains(&p));
    }
}
#[test]
fn generated_charts_and_fields_preserve_authored_source_data() {
    let mut mesh = plane();
    for (&id, f) in &mut mesh.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            id,
            vec![
                [0.1, 0.2, 0.3, 1.],
                [0.2, 0.3, 0.4, 1.],
                [0.3, 0.4, 0.5, 1.],
                [0.4, 0.5, 0.6, 1.],
            ],
        );
    }
    for e in mesh.edges.values_mut() {
        e.crease = 0.375;
        e.seam = false;
    }
    let p = plan(&mesh, &offset(&mesh, 0.25, 4.)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    for (&id, f) in &mesh.faces {
        assert_eq!(out.faces[&id], *f);
        assert_eq!(out.game_attributes.uv1[&id], mesh.game_attributes.uv1[&id]);
        assert_eq!(
            out.game_attributes.colors[&id],
            mesh.game_attributes.colors[&id]
        );
    }
    for (&id, e) in &mesh.edges {
        assert_eq!(out.edges[&id], *e);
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
        assert_eq!(
            p.provenance[id],
            mesh.faces.keys().copied().collect::<Vec<_>>()
        );
    }
    for id in &p.edge_roles["frontier"] {
        assert_eq!(out.edges[id].crease, 0.375);
        assert!(out.edges[id].seam);
    }
}
#[test]
fn aperture_boundary_offsets_toward_hole_and_rejects_overrun() {
    let mesh = import(
        "v -2 -2 0\nv 2 -2 0\nv 2 2 0\nv -2 2 0\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n",
    );
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| {
            e.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0].abs() == 1. && p[1].abs() == 1.
            })
        })
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 4);
    let p = plan(
        &mesh,
        &Operation::OffsetEdgeLoop {
            edges: edges.clone(),
            distance: 0.25,
            miter_limit: 4.,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!((area(&out) - 13.75).abs() < 1e-10);
    for v in &p.vertex_roles["frontier"] {
        let p = out.vertices[v];
        assert_eq!(p[0].abs(), 0.75);
        assert_eq!(p[1].abs(), 0.75);
    }
    let before = mesh.clone();
    assert!(
        plan(
            &mesh,
            &Operation::OffsetEdgeLoop {
                edges,
                distance: 2.,
                miter_limit: 4.
            }
        )
        .is_err()
    );
    assert_eq!(mesh, before);
}
#[test]
fn invalid_parameters_and_selection_reject_atomically() {
    let mesh = plane();
    let before = mesh.clone();
    for d in [0., -1., f32::NAN, f32::INFINITY] {
        assert!(plan(&mesh, &offset(&mesh, d, 4.)).is_err());
    }
    for m in [0.99, 65., f32::NAN, f32::INFINITY] {
        assert!(plan(&mesh, &offset(&mesh, 0.25, m)).is_err());
    }
    assert!(
        plan(&mesh, &offset(&mesh, 0.25, 1.))
            .unwrap_err()
            .to_string()
            .contains("miter limit")
    );
    let all = mesh.edges.keys().copied().collect::<Vec<_>>();
    for edges in [
        vec![],
        vec![all[0]; 3],
        all[..3].to_vec(),
        vec![EdgeId(u64::MAX); 3],
        vec![all[0]; 257],
    ] {
        assert!(
            plan(
                &mesh,
                &Operation::OffsetEdgeLoop {
                    edges,
                    distance: 0.25,
                    miter_limit: 4.
                }
            )
            .is_err()
        );
    }
    assert_eq!(mesh, before);
}
#[test]
fn interior_disconnected_and_noncoplanar_boundary_reject() {
    let mesh = import("v 0 0 0\nv 1 0 0\nv 0 1 0\nv 3 0 0\nv 4 0 0\nv 3 1 0\nf 1 2 3\nf 4 5 6\n");
    assert!(
        plan(&mesh, &offset(&mesh, 0.1, 4.))
            .unwrap_err()
            .to_string()
            .contains("connected")
    );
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
            &Operation::OffsetEdgeLoop {
                edges,
                distance: 0.1,
                miter_limit: 4.
            }
        )
        .unwrap_err()
        .to_string()
        .contains("boundary")
    );
    let mut mesh = plane();
    let f = mesh.faces.values_mut().next().unwrap();
    f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    let id = f.vertices[0];
    mesh.vertices.get_mut(&id).unwrap()[2] = 0.25;
    validate(&mesh).unwrap();
    assert!(
        plan(&mesh, &offset(&mesh, 0.1, 4.))
            .unwrap_err()
            .to_string()
            .contains("coplanar")
    );
}
#[test]
fn precision_loss_and_triangle_budget_reject_before_invalid_geometry() {
    let mesh = plane();
    assert!(
        plan(&mesh, &offset(&mesh, f32::MIN_POSITIVE, 4.))
            .unwrap_err()
            .to_string()
            .contains("conditioning")
    );
    let mut large = mesh.clone();
    for p in large.vertices.values_mut() {
        p[0] += 1_000_000.;
    }
    assert!(
        plan(&large, &offset(&large, 0.1, 4.))
            .unwrap_err()
            .to_string()
            .contains("f32")
    );
    let mut mesh = mesh;
    let f = mesh.faces.values().next().unwrap().clone();
    for i in 0..300 {
        let mut f = f.clone();
        f.vertices = (1..=64).map(VertexId).collect();
        f.corner_uvs = vec![[0.; 2]; 64];
        mesh.faces.insert(FaceId(1000 + i), f);
    }
    assert!(
        plan(&mesh, &offset(&mesh, 0.1, 4.))
            .unwrap_err()
            .to_string()
            .contains("16384 triangles")
    );
}
#[test]
fn offset_does_not_create_detached_geometry() {
    let mesh = plane();
    let p = plan(&mesh, &offset(&mesh, 0.1, 4.)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let root = mesh.vertices.keys().copied().collect::<BTreeSet<_>>();
    for id in &p.output_roles["sides"] {
        assert_eq!(
            out.faces[id]
                .vertices
                .iter()
                .filter(|v| root.contains(v))
                .count(),
            2
        );
    }
}

#[test]
fn very_wide_warped_source_cannot_hide_nonplanarity_in_overall_extent() {
    let mut mesh = evaluate(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane {
            size: [1_048_576., 2.],
        }),
    );
    let face = mesh.faces.values_mut().next().unwrap();
    face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    let id = face.vertices[0];
    mesh.vertices.get_mut(&id).unwrap()[2] = 0.0001;
    validate(&mesh).unwrap();
    let before = mesh.clone();
    let error = plan(&mesh, &offset(&mesh, 0.125, 4.)).unwrap_err();
    assert!(error.to_string().contains("coplanar"), "{error}");
    assert_eq!(mesh, before);
}

#[test]
fn near_closing_aperture_retains_valid_shrink_and_rejects_final_feature_loss() {
    let original = import(
        "v -2 -2 0\nv 2 -2 0\nv 2 2 0\nv -2 2 0\nv -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n",
    );
    let edges = original
        .edges
        .iter()
        .filter(|(_, e)| {
            e.vertices.iter().all(|v| {
                let p = original.vertices[v];
                p[0].abs() == 1. && p[1].abs() == 1.
            })
        })
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    let distance = 1. - 1. / 1024.;
    let p = plan(
        &original,
        &Operation::OffsetEdgeLoop {
            edges: edges.clone(),
            distance,
            miter_limit: 4.,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    for v in &p.vertex_roles["frontier"] {
        let p = out.vertices[v];
        assert_eq!(p[0].abs(), 1. / 1024.);
        assert_eq!(p[1].abs(), 1. / 1024.);
    }
    let mut translated = original.clone();
    for p in translated.vertices.values_mut() {
        p[0] += 1000.;
    }
    let before = translated.clone();
    let err = plan(
        &translated,
        &Operation::OffsetEdgeLoop {
            edges: edges.clone(),
            distance: 1. - 1. / 262_144.,
            miter_limit: 4.,
        },
    )
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("final frontier dimension-relative conditioning"),
        "{err}"
    );
    assert_eq!(translated, before);
    // A larger remaining opening still resolves at the same translation.
    let p = plan(
        &translated,
        &Operation::OffsetEdgeLoop {
            edges,
            distance: 0.5,
            miter_limit: 4.,
        },
    )
    .unwrap();
    validate(&evaluate_reference(&p).unwrap()).unwrap();
}
