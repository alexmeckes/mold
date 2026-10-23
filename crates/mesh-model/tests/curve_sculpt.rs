use mesh_model::*;
#[path = "support/surface_fixture.rs"]
mod support;
fn params(brush: curve_sculpt::Brush) -> curve_sculpt::Params {
    curve_sculpt::Params {
        path: support::local(),
        samples: vec![
            curve_sculpt::Sample {
                width: 2.,
                depth: 0.2
            };
            2
        ],
        brush,
        falloff: character_shape::Falloff::Constant,
        symmetry: None,
    }
}
#[test]
fn clay_has_independent_mask_and_pin_displacements_and_preserves_fields() {
    let mesh = support::fixture(false);
    let before = mesh.clone();
    let p = curve_sculpt::build(
        &mesh,
        &[FaceId(5)],
        &[VertexId(1)],
        &[character_shape::VertexMaskGroup {
            vertices: vec![VertexId(2)],
            weight: 0.5,
        }],
        &params(curve_sculpt::Brush::Clay),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.vertices[&VertexId(1)], mesh.vertices[&VertexId(1)]);
    assert!((out.vertices[&VertexId(2)][2] - 0.1).abs() < 1e-6);
    assert!((out.vertices[&VertexId(3)][2] - 0.2).abs() < 1e-6);
    assert_eq!(out.vertices[&VertexId(4)], mesh.vertices[&VertexId(4)]);
    assert_eq!(out.faces, mesh.faces);
    assert_eq!(out.edges, mesh.edges);
    assert_eq!(out.game_attributes, mesh.game_attributes);
    assert_eq!(mesh, before);
    assert_eq!(p.vertex_roles["moved"], vec![VertexId(2), VertexId(3)]);
}
#[test]
fn variable_depth_and_pinch_and_flatten_have_distinct_independent_effects() {
    let mesh = support::fixture(false);
    let mut controls = params(curve_sculpt::Brush::Clay);
    controls.samples[0].depth = 0.1;
    controls.samples[1].depth = 0.3;
    let out =
        evaluate_reference(&curve_sculpt::build(&mesh, &[FaceId(5)], &[], &[], &controls).unwrap())
            .unwrap();
    assert!((out.vertices[&VertexId(1)][2] - 0.1).abs() < 1e-6);
    assert!((out.vertices[&VertexId(3)][2] - 0.3).abs() < 1e-6);
    let mut pinch = params(curve_sculpt::Brush::Pinch);
    pinch.samples.iter_mut().for_each(|s| s.depth = 0.5);
    let out =
        evaluate_reference(&curve_sculpt::build(&mesh, &[FaceId(5)], &[], &[], &pinch).unwrap())
            .unwrap();
    assert!((out.vertices[&VertexId(1)][0] + 0.9).abs() < 1e-6);
    assert!((out.vertices[&VertexId(1)][1] - 0.025).abs() < 1e-6);
    assert_eq!(out.vertices[&VertexId(1)][2], 0.);
    let out = evaluate_reference(
        &curve_sculpt::build(
            &mesh,
            &[FaceId(5)],
            &[],
            &[],
            &params(curve_sculpt::Brush::Flatten),
        )
        .unwrap(),
    )
    .unwrap();
    assert!((out.vertices[&VertexId(1)][2] - 0.2).abs() < 1e-6);
}
#[test]
fn graph_field_does_not_jump_to_a_nearby_disconnected_surface() {
    let mut mesh = support::fixture(false);
    let vertices = mesh.vertices.clone();
    for (id, mut p) in vertices {
        p[2] += 0.02;
        mesh.vertices.insert(VertexId(id.0 + 100), p);
    }
    for id in [FaceId(5), FaceId(6)] {
        let mut f = mesh.faces[&id].clone();
        f.vertices.iter_mut().for_each(|v| v.0 += 100);
        mesh.faces.insert(FaceId(id.0 + 100), f);
        mesh.game_attributes
            .uv1
            .insert(FaceId(id.0 + 100), mesh.game_attributes.uv1[&id].clone());
        mesh.game_attributes
            .colors
            .insert(FaceId(id.0 + 100), mesh.game_attributes.colors[&id].clone());
    }
    let edges = mesh.edges.values().cloned().collect::<Vec<_>>();
    for mut e in edges {
        e.vertices.iter_mut().for_each(|v| v.0 += 100);
        mesh.edges.insert(EdgeId(mesh.next_id + 200), e);
        mesh.next_id += 1;
    }
    mesh.next_id += 300;
    validate(&mesh).unwrap();
    let mut c = params(curve_sculpt::Brush::Clay);
    c.samples.iter_mut().for_each(|s| s.depth = -0.1);
    let out = evaluate_reference(
        &curve_sculpt::build(
            &mesh,
            &[FaceId(5), FaceId(6), FaceId(105), FaceId(106)],
            &[],
            &[],
            &c,
        )
        .unwrap(),
    )
    .unwrap();
    for (id, p) in &mesh.vertices {
        if id.0 > 100 {
            assert_eq!(out.vertices[id], *p);
        }
    }
}
#[test]
fn explicit_symmetry_mirrors_stronger_path_influence_and_requires_matching_weights() {
    let mut mesh = support::fixture(false);
    mesh.vertices.insert(VertexId(4), [1., 0., 0.]);
    validate(&mesh).unwrap();
    let mut c = params(curve_sculpt::Brush::Clay);
    c.samples.iter_mut().for_each(|s| s.width = 0.5);
    c.symmetry = Some(character_shape::SymmetryConstraint {
        plane: character_shape::SymmetryPlane {
            origin: [0.; 3],
            normal: [1., 0., 0.],
        },
        tolerance: 1e-6,
    });
    let p = curve_sculpt::build(&mesh, &[FaceId(5), FaceId(6)], &[], &[], &c).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert!(out.vertices[&VertexId(1)][2] > 0.);
    assert_eq!(out.vertices[&VertexId(1)][2], out.vertices[&VertexId(4)][2]);
    assert!(curve_sculpt::build(&mesh, &[FaceId(5), FaceId(6)], &[VertexId(1)], &[], &c).is_err());
}
#[test]
fn failures_are_atomic_and_unknown_fields_reject() {
    let mesh = support::fixture(false);
    let before = mesh.clone();
    let mut c = params(curve_sculpt::Brush::Clay);
    c.samples[0].depth = 2.;
    assert!(curve_sculpt::build(&mesh, &[FaceId(5)], &[], &[], &c).is_err());
    let c = params(curve_sculpt::Brush::Clay);
    let mask = character_shape::VertexMaskGroup {
        vertices: vec![VertexId(1)],
        weight: 0.5,
    };
    assert!(curve_sculpt::build(&mesh, &[FaceId(5)], &[], &[mask.clone(), mask], &c).is_err());
    assert!(curve_sculpt::build(&mesh, &[FaceId(5)], &[VertexId(4)], &[], &c).is_err());
    let mut json = serde_json::to_value(&c).unwrap();
    json["unrecognized"] = serde_json::json!(true);
    assert!(serde_json::from_value::<curve_sculpt::Params>(json).is_err());
    assert_eq!(mesh, before);
}

#[test]
fn width_varies_along_path_and_flatten_uses_curve_plane_on_folded_graph() {
    let mesh = support::fixture(false);
    let mut varying = params(curve_sculpt::Brush::Clay);
    varying.samples = vec![
        curve_sculpt::Sample {
            width: 0.1,
            depth: 0.01,
        },
        curve_sculpt::Sample {
            width: 2.,
            depth: 0.02,
        },
    ];
    let out =
        evaluate_reference(&curve_sculpt::build(&mesh, &[FaceId(5)], &[], &[], &varying).unwrap())
            .unwrap();
    assert_eq!(out.vertices[&VertexId(1)], mesh.vertices[&VertexId(1)]);
    assert!((out.vertices[&VertexId(3)][2] - 0.02).abs() < 1e-6);
    let flat = evaluate_reference(
        &curve_sculpt::build(
            &mesh,
            &[FaceId(5), FaceId(6)],
            &[],
            &[],
            &params(curve_sculpt::Brush::Flatten),
        )
        .unwrap(),
    )
    .unwrap();
    let clay = evaluate_reference(
        &curve_sculpt::build(
            &mesh,
            &[FaceId(5), FaceId(6)],
            &[],
            &[],
            &params(curve_sculpt::Brush::Clay),
        )
        .unwrap(),
    )
    .unwrap();
    assert!((flat.vertices[&VertexId(4)][2] - 0.2).abs() < 1e-6);
    assert!((clay.vertices[&VertexId(4)][2] - 1.2).abs() < 1e-6);
}
