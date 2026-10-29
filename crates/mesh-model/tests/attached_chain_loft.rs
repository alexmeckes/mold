use mesh_model::*;

fn source() -> PolyMesh {
    obj::import_obj("v -1 -1 0\nv 1 -1 0\nv 1 0 0\nv -1 0 0\nv -1 2 0\nv 1 2 0\nv 1 3 0\nv -1 3 0\nf 1 2 3 4\nf 5 6 7 8\n", &obj::ImportOptions::default(), 1).unwrap().mesh
}
fn boundary(m: &PolyMesh, y: f32) -> Vec<EdgeId> {
    m.edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][1] == y)
                .then_some(id)
        })
        .collect()
}
fn params() -> AttachedChainLoftParams {
    AttachedChainLoftParams {
        sections: vec![],
        segments_per_span: 2,
    }
}
fn operation(m: &PolyMesh, params: AttachedChainLoftParams) -> Operation {
    Operation::AttachedChainLoft {
        first: boundary(m, 0.),
        second: boundary(m, 2.),
        params,
    }
}
#[test]
fn exact_welded_strip_has_analytic_area_and_open_ends() {
    let source = source();
    let p = plan(&source, &operation(&source, params())).unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    assert_eq!(p.output_roles["side_faces"].len(), 2);
    assert_eq!(p.vertex_roles["inserted"].len(), 2);
    let mut area = 0.;
    for id in &p.output_roles["faces"] {
        let f = &mesh.faces[id];
        assert_eq!(f.quad_diagonal, Some(QuadDiagonal::ZeroTwo));
        let a = mesh.vertices[&f.vertices[0]];
        let b = mesh.vertices[&f.vertices[1]];
        let c = mesh.vertices[&f.vertices[2]];
        let d = mesh.vertices[&f.vertices[3]];
        area += ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.;
        area += ((c[0] - a[0]) * (d[1] - a[1]) - (c[1] - a[1]) * (d[0] - a[0])).abs() / 2.;
    }
    assert!((area - 4.).abs() < 1e-6);
    for role in ["first", "second"] {
        assert_eq!(p.edge_roles[role].len(), 1);
        let edge = &mesh.edges[&p.edge_roles[role][0]];
        assert_eq!(
            mesh.faces
                .values()
                .filter(|f| f.vertices.contains(&edge.vertices[0])
                    && f.vertices.contains(&edge.vertices[1]))
                .count(),
            2
        );
    }
    assert_eq!(p.edge_roles["start"].len(), 2);
    assert_eq!(p.edge_roles["end"].len(), 2);
    for (id, v) in &source.vertices {
        assert_eq!(mesh.vertices[id], *v);
    }
    for (id, f) in &source.faces {
        assert_eq!(mesh.faces[id], *f);
    }
    for (id, e) in &source.edges {
        assert_eq!(mesh.edges[id], *e);
    }
    validate(&mesh).unwrap();
}
#[test]
fn multiple_guides_are_linear_and_preserve_attributes() {
    let mut source = source();
    for (&id, f) in &source.faces {
        source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        source
            .game_attributes
            .colors
            .insert(id, vec![[0.25, 0.5, 0.75, 1.]; 4]);
    }
    for e in source.edges.values_mut() {
        e.crease = 0.7;
        e.seam = false;
    }
    let before = source.clone();
    let mut params = params();
    params.sections = vec![
        OpenChainLoftSection {
            points: vec![[1., 0.5, 0.25], [-1., 0.5, 0.25]],
        },
        OpenChainLoftSection {
            points: vec![[1., 1.5, 0.5], [-1., 1.5, 0.5]],
        },
    ];
    let p = plan(&source, &operation(&source, params)).unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    assert_eq!(mesh.vertices[&p.vertex_roles["ring_3"][0]], [1., 1., 0.375]);
    assert_eq!(
        mesh.vertices[&p.vertex_roles["guide_0"][0]],
        [1., 0.5, 0.25]
    );
    for id in &p.output_roles["faces"] {
        assert_eq!(mesh.game_attributes.uv1[id], mesh.faces[id].corner_uvs);
        assert_eq!(
            mesh.game_attributes.colors[id],
            vec![[0.25, 0.5, 0.75, 1.]; 4]
        );
        assert_eq!(p.provenance[id].len(), 1);
    }
    for (id, e) in &before.edges {
        assert_eq!(mesh.edges[id], *e);
    }
    for (id, f) in &before.faces {
        assert_eq!(mesh.faces[id], *f);
    }
    assert_eq!(source, before);
}
#[test]
fn malformed_crossing_precision_and_bounds_reject_atomically() {
    let source = source();
    let before = source.clone();
    let mut cases = vec![];
    let mut p = params();
    p.segments_per_span = 0;
    cases.push(p);
    let mut p = params();
    p.sections = vec![OpenChainLoftSection {
        points: vec![[0.; 3]],
    }];
    cases.push(p);
    let mut p = params();
    p.sections = vec![OpenChainLoftSection {
        points: vec![[-1., 1., 0.], [1., 1., 0.]],
    }];
    cases.push(p);
    let mut p = params();
    p.sections = vec![OpenChainLoftSection {
        points: vec![[1e20, 1., 0.], [-1., 1., 0.]],
    }];
    cases.push(p);
    let mut p = params();
    p.sections = vec![
        OpenChainLoftSection {
            points: vec![[1., 1., 0.], [-1., 1., 0.]]
        };
        17
    ];
    cases.push(p);
    for p in cases {
        assert!(plan(&source, &operation(&source, p)).is_err());
        assert_eq!(source, before);
    }
    let first = boundary(&source, 0.);
    let second = boundary(&source, 2.);
    for bad in [
        vec![],
        vec![first[0], first[0]],
        source.edges.keys().copied().collect(),
    ] {
        assert!(
            plan(
                &source,
                &Operation::AttachedChainLoft {
                    first: bad,
                    second: second.clone(),
                    params: params()
                }
            )
            .is_err()
        );
    }
    let mut large = source.clone();
    let f = source.faces.values().next().unwrap().clone();
    for i in 0..4097 {
        large.faces.insert(FaceId(1_000_000 + i), f.clone());
    }
    assert!(plan(&large, &operation(&source, params())).is_err());
}

#[test]
fn two_edge_chains_share_internal_rows_without_cracks_and_ignore_input_order() {
    let source=obj::import_obj("v -1 -1 0\nv 0 -1 0\nv 1 -1 0\nv -1 0 0\nv 0 0 0\nv 1 0 0\nv -1 2 0\nv 0 2 0\nv 1 2 0\nv -1 3 0\nv 0 3 0\nv 1 3 0\nf 1 2 5 4\nf 2 3 6 5\nf 7 8 11 10\nf 8 9 12 11\n",&obj::ImportOptions::default(),1).unwrap().mesh;
    let first = boundary(&source, 0.);
    let second = boundary(&source, 2.);
    let p = plan(
        &source,
        &Operation::AttachedChainLoft {
            first: first.clone(),
            second: second.clone(),
            params: params(),
        },
    )
    .unwrap();
    let mut reverse = first;
    reverse.reverse();
    let q = plan(
        &source,
        &Operation::AttachedChainLoft {
            first: reverse,
            second,
            params: params(),
        },
    )
    .unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    assert_eq!(mesh, evaluate_reference(&q).unwrap());
    assert_eq!(p.vertex_roles["inserted"].len(), 3);
    assert_eq!(p.output_roles["faces"].len(), 4);
    for e in mesh.edges.values() {
        let points = e.vertices.map(|v| mesh.vertices[&v]);
        if points.iter().all(|p| p[0] == 0.) && points.iter().any(|p| p[1] > 0. && p[1] < 2.) {
            assert_eq!(
                mesh.faces
                    .values()
                    .filter(|f| f.vertices.contains(&e.vertices[0])
                        && f.vertices.contains(&e.vertices[1]))
                    .count(),
                2
            );
        }
    }
}

#[test]
fn closed_loops_and_shared_chain_vertices_are_rejected() {
    let source = source();
    let loops = source
        .faces
        .values()
        .map(|f| {
            source
                .edges
                .iter()
                .filter_map(|(&id, e)| {
                    e.vertices
                        .iter()
                        .all(|v| f.vertices.contains(v))
                        .then_some(id)
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    assert_eq!(loops[0].len(), 4);
    assert!(
        plan(
            &source,
            &Operation::AttachedChainLoft {
                first: loops[0].clone(),
                second: loops[1].clone(),
                params: params()
            }
        )
        .is_err()
    );
    let first = boundary(&source, 0.);
    assert!(
        plan(
            &source,
            &Operation::AttachedChainLoft {
                first: first.clone(),
                second: first,
                params: params()
            }
        )
        .is_err()
    );
}

#[test]
fn nonzero_authored_guide_underflow_rejects_without_mutation() {
    let source = source();
    let before = source.clone();
    let mut p = params();
    p.sections = vec![OpenChainLoftSection {
        points: vec![[1., 1., 1e-46], [-1., 1., 1e-46]],
    }];
    assert!(plan(&source, &operation(&source, p)).is_err());
    assert_eq!(source, before);
}
