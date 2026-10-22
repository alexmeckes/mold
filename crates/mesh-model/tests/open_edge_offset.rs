use mesh_model::open_edge_offset::EndpointTreatment;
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
fn chain(mesh: &PolyMesh) -> Vec<EdgeId> {
    mesh.edges
        .iter()
        .filter_map(|(&id, e)| {
            let p = e.vertices.map(|v| mesh.vertices[&v]);
            (p.iter().all(|v| v[1] == -1.) || p.iter().all(|v| v[0] == 1.)).then_some(id)
        })
        .collect()
}
fn operation(mesh: &PolyMesh, endpoints: EndpointTreatment) -> Operation {
    Operation::OffsetEdgeChain {
        edges: chain(mesh),
        distance: 0.25,
        miter_limit: 4.,
        endpoints,
    }
}
#[test]
fn butt_chain_has_exact_physical_miters_reused_roots_and_continuation() {
    let source = plane();
    let before = source.clone();
    let p = plan(&source, &operation(&source, EndpointTreatment::Butt)).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.vertices.len(), 7);
    assert_eq!(out.faces.len(), 3);
    assert_eq!(p.edge_roles["root"].len(), 2);
    assert_eq!(p.edge_roles["frontier"].len(), 2);
    assert_eq!(p.edge_roles["ends"].len(), 2);
    assert_eq!(p.vertex_roles["endpoints"].len(), 2);
    let points = p.vertex_roles["frontier"]
        .iter()
        .map(|v| out.vertices[v])
        .collect::<Vec<_>>();
    for q in [[-1., -1.25, 0.], [1.25, -1.25, 0.], [1.25, 1., 0.]] {
        assert!(points.contains(&q));
    }
    for (id, v) in &source.vertices {
        assert_eq!(out.vertices[id], *v);
    }
    for (id, f) in &source.faces {
        assert_eq!(out.faces[id], *f);
    }
    for id in &p.edge_roles["root"] {
        let pair = out.edges[id].vertices;
        assert_eq!(
            out.faces
                .values()
                .filter(|f| pair.iter().all(|v| f.vertices.contains(v)))
                .count(),
            2
        );
    }
    let next = Operation::OffsetEdgeChain {
        edges: p.edge_roles["frontier"].clone(),
        distance: 0.125,
        miter_limit: 4.,
        endpoints: EndpointTreatment::Butt,
    };
    let continued = evaluate_reference(&plan(&out, &next).unwrap()).unwrap();
    assert_eq!(continued.faces.len(), 5);
    assert_eq!(source, before);
}
#[test]
fn endpoint_extension_is_tangential_and_fields_are_explicit() {
    let mut source = plane();
    let f = *source.faces.keys().next().unwrap();
    source.faces.get_mut(&f).unwrap().material = 7;
    source
        .game_attributes
        .uv1
        .insert(f, source.faces[&f].corner_uvs.clone());
    let colors = vec![
        [1., 0., 0., 1.],
        [0., 1., 0., 1.],
        [0., 0., 1., 1.],
        [1., 1., 0., 1.],
    ];
    source.game_attributes.colors.insert(f, colors.clone());
    for e in source.edges.values_mut() {
        e.seam = false;
        e.crease = 0.625;
    }
    let p = plan(
        &source,
        &operation(
            &source,
            EndpointTreatment::TangentExtension {
                start: 0.5,
                end: 0.75,
            },
        ),
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    let points = p.vertex_roles["frontier"]
        .iter()
        .map(|v| out.vertices[v])
        .collect::<Vec<_>>();
    assert!(points.contains(&[-1.5, -1.25, 0.]));
    assert!(points.contains(&[1.25, 1.75, 0.]));
    for id in &p.output_roles["sides"] {
        assert_eq!(out.faces[id].material, 7);
        assert_eq!(out.game_attributes.uv1[id], out.faces[id].corner_uvs);
        let c = &out.game_attributes.colors[id];
        assert_eq!(c[0], c[3]);
        assert_eq!(c[1], c[2]);
        assert!(c.iter().all(|v| colors.contains(v)));
    }
    for (id, e) in &source.edges {
        assert_eq!(out.edges[id], *e);
    }
    for id in &p.edge_roles["frontier"] {
        assert_eq!(out.edges[id].crease, 0.625);
        assert!(out.edges[id].seam);
    }
}
#[test]
fn malformed_closed_disconnected_and_unrepresentable_inputs_reject_atomically() {
    let source = plane();
    let before = source.clone();
    let all = source.edges.keys().copied().collect::<Vec<_>>();
    for op in [
        Operation::OffsetEdgeChain {
            edges: all,
            distance: 0.25,
            miter_limit: 4.,
            endpoints: EndpointTreatment::Butt,
        },
        operation(
            &source,
            EndpointTreatment::TangentExtension {
                start: -1.,
                end: 0.,
            },
        ),
        operation(
            &source,
            EndpointTreatment::TangentExtension {
                start: f32::MAX,
                end: 0.,
            },
        ),
        Operation::OffsetEdgeChain {
            edges: chain(&source),
            distance: 0.25,
            miter_limit: 1.,
            endpoints: EndpointTreatment::Butt,
        },
        Operation::OffsetEdgeChain {
            edges: chain(&source),
            distance: 1e-20,
            miter_limit: 4.,
            endpoints: EndpointTreatment::Butt,
        },
    ] {
        assert!(plan(&source, &op).is_err());
        assert_eq!(source, before);
    }
    let opposite = source
        .edges
        .iter()
        .filter_map(|(&id, e)| {
            e.vertices
                .iter()
                .all(|v| source.vertices[v][1].abs() == 1.)
                .then_some(id)
        })
        .filter(|id| {
            let p = source.edges[id].vertices.map(|v| source.vertices[&v]);
            p[0][1] == p[1][1]
        })
        .collect();
    assert!(
        plan(
            &source,
            &Operation::OffsetEdgeChain {
                edges: opposite,
                distance: 0.25,
                miter_limit: 4.,
                endpoints: EndpointTreatment::Butt
            }
        )
        .is_err()
    );
}
#[test]
fn single_edge_butt_strip_has_independent_area() {
    let source = plane();
    let edge = source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| source.vertices[v][1] == -1.))
        .map(|(&id, _)| id)
        .unwrap();
    let p = plan(
        &source,
        &Operation::OffsetEdgeChain {
            edges: vec![edge],
            distance: 0.5,
            miter_limit: 1.,
            endpoints: EndpointTreatment::Butt,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    let f = &out.faces[&p.output_roles["sides"][0]];
    let area = face_triangles(&out, f)
        .unwrap()
        .into_iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| out.vertices[&f.vertices[i]]);
            f64::from((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.
        })
        .sum::<f64>();
    assert!((area - 1.).abs() < 1e-10);
}
#[test]
fn planar_chain_offset_is_covariant_under_an_oblique_rigid_rotation() {
    let mut source = plane();
    let edges = chain(&source);
    for p in source.vertices.values_mut() {
        // A rational orthogonal rotation keeps this expectation independent of
        // normalization and the operation's own miter calculation.
        *p = [p[0], 0.6 * p[1], 0.8 * p[1]];
    }
    let p = plan(
        &source,
        &Operation::OffsetEdgeChain {
            edges,
            distance: 0.25,
            miter_limit: 4.,
            endpoints: EndpointTreatment::Butt,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    for expected in [[-1., -0.75, -1.], [1.25, -0.75, -1.], [1.25, 0.6, 0.8]] {
        assert!(p.vertex_roles["frontier"].iter().any(|v| {
            out.vertices[v]
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        }));
    }
}
