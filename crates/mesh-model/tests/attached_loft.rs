use mesh_model::*;

fn source() -> PolyMesh {
    obj::import_obj("v -1 -1 0\nv -1 1 0\nv 1 1 0\nv 1 -1 0\nv -1 -1 4\nv -1 1 4\nv 1 1 4\nv 1 -1 4\nf 1 2 3 4\nf 8 7 6 5\n", &obj::ImportOptions::default(), 1).unwrap().mesh
}
fn boundary(mesh: &PolyMesh, z: f32) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| mesh.vertices[v][2] == z)
                .then_some(id)
        })
        .collect()
}
fn parameters() -> AttachedLoftParameters {
    let ring = |shift: f32, z: f32| AttachedLoftSection {
        points: vec![
            [-1. + shift, -1., z],
            [-1. + shift, 1., z],
            [1. + shift, 1., z],
            [1. + shift, -1., z],
        ],
    };
    AttachedLoftParameters {
        first_anchor: [-1., -1., 0.],
        second_anchor: [-1., -1., 4.],
        anchor_tolerance: 0.001,
        sections: vec![ring(0.3, 1.), ring(0.6, 3.)],
        segments_per_span: 2,
    }
}
fn operation(mesh: &PolyMesh, params: AttachedLoftParameters) -> Operation {
    Operation::AttachedLoft {
        first: boundary(mesh, 0.),
        second: boundary(mesh, 4.),
        params,
    }
}
#[test]
fn interpolated_guides_attach_to_exact_endpoints_with_analytic_midspan() {
    let source = source();
    let p = plan(&source, &operation(&source, parameters())).unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["loft"].len(), 24);
    assert_eq!(p.vertex_roles["inserted"].len(), 20);
    assert_eq!(mesh.vertices.len(), 28);
    for (id, v) in &source.vertices {
        assert_eq!(mesh.vertices[id], *v);
    }
    for (id, f) in &source.faces {
        assert_eq!(mesh.faces[id], *f);
    }
    for (id, e) in &source.edges {
        assert_eq!(mesh.edges[id], *e);
    }
    // This Catmull-Rom midpoint differs from the linear midpoint shift 0.45.
    let v = mesh.vertices[&p.vertex_roles["ring_3"][0]];
    assert!((v[0] - (-1. + 0.50625)).abs() < 1e-6);
    assert!((v[2] - 2.).abs() < 1e-6);
    let first_guide = mesh.vertices[&p.vertex_roles["ring_2"][0]];
    assert!((first_guide[0] + 0.7).abs() < 1e-6);
    assert_eq!(first_guide[2], 1.);
    for edge in mesh.edges.values() {
        let count = mesh
            .faces
            .values()
            .filter(|f| {
                f.boundary_corner_pairs()
                    .unwrap()
                    .into_iter()
                    .any(|(i, j)| {
                        let pair = [f.vertices[i], f.vertices[j]];
                        pair.contains(&edge.vertices[0]) && pair.contains(&edge.vertices[1])
                    })
            })
            .count();
        assert_eq!(count, 2);
    }
    validate(&mesh).unwrap();
}
#[test]
fn generated_fields_and_source_ancestry_are_explicit() {
    let mut source = source();
    for (&id, f) in &source.faces {
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        let color = if source.vertices[&f.vertices[0]][2] == 0. {
            [0., 0., 0., 1.]
        } else {
            [1., 1., 1., 1.]
        };
        source.game_attributes.colors.insert(id, vec![color; 4]);
    }
    let p = plan(&source, &operation(&source, parameters())).unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    for id in &p.output_roles["loft"] {
        assert_eq!(mesh.faces[id].corner_uvs, mesh.game_attributes.uv1[id]);
        assert_eq!(p.provenance[id].len(), 2);
        for (i, v) in mesh.faces[id].vertices.iter().enumerate() {
            let ring = p
                .vertex_roles
                .iter()
                .find_map(|(role, ids)| {
                    role.strip_prefix("ring_")
                        .and_then(|n| ids.contains(v).then(|| n.parse::<f32>().unwrap()))
                })
                .unwrap_or_else(|| if source.vertices[v][2] == 0. { 0. } else { 6. });
            assert!((mesh.game_attributes.colors[id][i][0] - ring / 6.).abs() < 1e-6);
        }
    }
    for (id, uv) in &source.game_attributes.uv1 {
        assert_eq!(mesh.game_attributes.uv1[id], *uv);
    }
    for (id, c) in &source.game_attributes.colors {
        assert_eq!(mesh.game_attributes.colors[id], *c);
    }
}
#[test]
fn malformed_controls_folded_profiles_precision_and_budget_reject_without_mutation() {
    let source = source();
    let before = source.clone();
    let mut cases = vec![];
    let mut p = parameters();
    p.sections.pop();
    cases.push(p);
    let mut p = parameters();
    p.sections[0].points.pop();
    cases.push(p);
    let mut p = parameters();
    p.sections[0].points.swap(1, 3);
    cases.push(p);
    let mut p = parameters();
    p.sections[0].points[0][0] = 1e20;
    cases.push(p);
    let mut p = parameters();
    p.segments_per_span = 0;
    cases.push(p);
    let mut p = parameters();
    p.anchor_tolerance = 3.;
    p.first_anchor = [0., 0., 0.];
    cases.push(p);
    for p in cases {
        assert!(plan(&source, &operation(&source, p)).is_err());
        assert_eq!(source, before);
    }
    let mut oversized = source.clone();
    let f = source.faces.values().next().unwrap();
    for i in 0..4097 {
        oversized.faces.insert(FaceId(1_000_000 + i), f.clone());
    }
    let err = plan(&oversized, &operation(&source, parameters())).unwrap_err();
    assert!(err.to_string().contains("source exceeds"));
}
