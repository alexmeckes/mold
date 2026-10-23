use mesh_model::{solved_partial_quad_strip_remove::*, *};
fn source() -> PolyMesh {
    obj::import_obj(
        include_str!("../../../docs/examples/partial-strip-source.obj"),
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh
}
fn params() -> Params {
    Params {
        boundary_anchor: [0., 0., 0.],
        anchor_tolerance: 0.0001,
        row: (1..5).map(|x| [x as f32, 2., 0.]).collect(),
        iterations: 512,
        tolerance: 0.00001,
        max_distance: 0.1,
    }
}
#[test]
fn generated_removal_preserves_boundary_and_core() {
    let source = source();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let plan = build(&source, &faces, &params()).unwrap();
    assert_eq!(plan.topology.faces.len(), 18);
    assert_eq!(plan.output_roles["core"].len(), 1);
    for id in &plan.vertex_roles["boundary"] {
        assert_eq!(source.vertices[id], plan.topology.vertices[id]);
    }
    let f = &plan.topology.faces[&plan.output_roles["core"][0]];
    let points = f
        .vertices
        .iter()
        .map(|v| plan.topology.vertices[v])
        .collect::<Vec<_>>();
    for p in [[2., 1., 0.], [3., 1., 0.], [2., 3., 0.], [3., 3., 0.]] {
        assert!(points.contains(&p));
    }
    assert!(plan.topology.vertices.values().all(|p| p[2] == 0.));
}
#[test]
fn solver_and_template_reject_unmatched_requests() {
    let source = source();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let mut p = params();
    p.iterations = 1;
    assert!(build(&source, &faces, &p).is_err());
    p = params();
    p.row.reverse();
    assert!(build(&source, &faces, &p).is_err());
    p = params();
    p.boundary_anchor = [5., 0., 0.];
    assert!(build(&source, &faces, &p).is_err());
    assert!(build(&source, &faces[..19], &params()).is_err());
}
#[test]
fn topology_order_and_rigid_placement_do_not_change_template() {
    let mut source = source();
    let transform = |p: [f32; 3]| [p[0] + 10., -p[2] + 20., p[1] - 7.];
    for p in source.vertices.values_mut() {
        *p = transform(*p);
    }
    let mut p = params();
    p.boundary_anchor = transform(p.boundary_anchor);
    p.row = p.row.into_iter().map(transform).collect();
    let mut faces = source.faces.keys().copied().collect::<Vec<_>>();
    faces.reverse();
    let plan = build(&source, &faces, &p).unwrap();
    assert_eq!(plan.topology.faces.len(), 18);
    // Independent solution for vertex18 from the template's graph equations.
    let expected = transform([55. / 53., 62. / 53., 0.]);
    assert!(
        plan.vertex_roles["interior"]
            .iter()
            .any(|v| (0..3).all(|k| (plan.topology.vertices[v][k] - expected[k]).abs() < 0.00001))
    );
}
