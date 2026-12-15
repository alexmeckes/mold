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
fn operation(updates: Vec<VertexPositionUpdate>) -> Operation {
    Operation::SetVertexPositions {
        updates,
        coordinate_bound: 10.,
        max_rounding_error: 1e-6,
    }
}
fn update(vertex: VertexId, position: [f64; 3]) -> VertexPositionUpdate {
    VertexPositionUpdate { vertex, position }
}

#[test]
fn batch_targets_are_constants_and_preserve_topology_and_authored_fields() {
    let mut source = plane();
    for face in source.faces.values_mut() {
        face.material = 9;
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        face.shading = FaceShading::Smooth;
    }
    for edge in source.edges.values_mut() {
        edge.seam = true;
        edge.crease = 0.75;
    }
    let face = *source.faces.keys().next().unwrap();
    source
        .game_attributes
        .uv1
        .insert(face, vec![[0.25, 0.75]; 4]);
    source
        .game_attributes
        .colors
        .insert(face, vec![[0.1, 0.2, 0.3, 1.]; 4]);
    let updates = source
        .vertices
        .iter()
        .map(|(&vertex, &p)| update(vertex, [f64::from(p[0]) + 0.25, f64::from(p[1]), 0.5]))
        .collect();
    let planned = plan(&source, &operation(updates)).unwrap();
    assert!(
        planned
            .positions
            .iter()
            .all(|recipe| recipe.terms.is_empty())
    );
    let actual = evaluate_reference(&planned).unwrap();
    let mut expected = source.clone();
    for p in expected.vertices.values_mut() {
        p[0] += 0.25;
        p[2] = 0.5;
    }
    assert_eq!(actual, expected);
}

#[test]
fn small_components_and_tail_targets_round_within_explicit_error_budget() {
    let source = plane();
    let mut updates: Vec<_> = source
        .vertices
        .iter()
        .map(|(&vertex, &p)| update(vertex, p.map(f64::from)))
        .collect();
    // One target has represented motion; another has only an authorized tiny
    // residual. Neither its component nor its whole target must reject.
    updates[0].position[0] += 0.25;
    updates[0].position[1] += 1e-9;
    updates[1].position[0] += 1e-9;
    let actual = evaluate_reference(&plan(&source, &operation(updates.clone())).unwrap()).unwrap();
    assert_eq!(
        actual.vertices[&updates[0].vertex][0],
        updates[0].position[0] as f32
    );
    assert_eq!(
        actual.vertices[&updates[0].vertex][1],
        source.vertices[&updates[0].vertex][1]
    );
    assert_eq!(
        actual.vertices[&updates[1].vertex],
        source.vertices[&updates[1].vertex]
    );
    let vertex = updates[1].vertex;
    assert!(
        plan(
            &source,
            &operation(vec![update(vertex, updates[1].position)])
        )
        .unwrap_err()
        .to_string()
        .contains("entirely erased")
    );
    // An exact no-op remains a valid native batch.
    assert_eq!(
        evaluate_reference(
            &plan(
                &source,
                &operation(vec![update(
                    vertex,
                    source.vertices[&vertex].map(f64::from)
                )])
            )
            .unwrap()
        )
        .unwrap(),
        source
    );
}

#[test]
fn explicit_physical_quad_diagonal_is_retained_for_bounded_warped_results() {
    let mut source = plane();
    source.faces.values_mut().next().unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    let (&vertex, &p) = source.vertices.iter().next().unwrap();
    let actual = evaluate_reference(
        &plan(
            &source,
            &operation(vec![update(
                vertex,
                [f64::from(p[0]), f64::from(p[1]), 0.125],
            )]),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(actual.faces, source.faces);
    assert_eq!(actual.edges, source.edges);
    assert_eq!(actual.vertices[&vertex], [p[0], p[1], 0.125]);
    validate(&actual).unwrap();
}

#[test]
fn invalid_targets_precision_bounds_and_invalid_results_reject() {
    let source = plane();
    let (&vertex, &p) = source.vertices.iter().next().unwrap();
    let target = update(vertex, [0., f64::from(p[1]), 0.]);
    for updates in [
        vec![],
        vec![target.clone(); 100001],
        vec![target.clone(), target.clone()],
        vec![update(VertexId(u64::MAX), [0.; 3])],
        vec![update(vertex, [f64::NAN, 0., 0.])],
        vec![update(vertex, [11., 0., 0.])],
        vec![update(vertex, [f64::INFINITY, 0., 0.])],
    ] {
        assert!(plan(&source, &operation(updates)).is_err());
    }
    for (coordinate_bound, max_rounding_error, position) in [
        (10., 0., [1. / 3., f64::from(p[1]), 0.]),
        (-1., 1e-6, [0., 0., 0.]),
        (f64::INFINITY, 1e-6, [0., 0., 0.]),
        (10., -1., [0., 0., 0.]),
        (10., f64::NAN, [0., 0., 0.]),
        // Authored coordinate fits; represented coordinate crosses the bound.
        (1.00000007, 1e-6, [1.00000006, 0., 0.]),
    ] {
        assert!(
            plan(
                &source,
                &Operation::SetVertexPositions {
                    updates: vec![update(vertex, position)],
                    coordinate_bound,
                    max_rounding_error
                }
            )
            .is_err()
        );
    }
    // Preserve ordinary planarity/degeneracy validation, rather than assigning
    // implicit triangle diagonals or publishing a malformed polygon.
    assert!(
        plan(
            &source,
            &operation(vec![update(
                vertex,
                [f64::from(p[0]), f64::from(p[1]), 0.5]
            )])
        )
        .is_err()
    );
    let (&other, &other_p) = source.vertices.iter().nth(1).unwrap();
    assert_ne!(vertex, other);
    assert!(
        plan(
            &source,
            &operation(vec![update(vertex, other_p.map(f64::from))])
        )
        .is_err()
    );
    assert_eq!(source, plane());
}
