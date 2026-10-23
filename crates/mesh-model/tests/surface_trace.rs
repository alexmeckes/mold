use mesh_model::*;
#[path = "support/surface_fixture.rs"]
mod support;
#[test]
fn unfolds_folded_surface_and_preserves_face_owned_fields() {
    for oblique in [false, true] {
        let mesh = support::fixture(oblique);
        let before = mesh.clone();
        let path = support::across();
        let report = surface_trace::inspect(&mesh, &[FaceId(5), FaceId(6)], &path).unwrap();
        assert_eq!(report.pieces.len(), 2);
        assert!((report.length - (0.5 + 0.5 * 2f64.sqrt())).abs() < 2e-7);
        let expected = 0.5 / (0.5 + 0.5 * 2f64.sqrt());
        assert!((report.pieces[0].end_t - expected).abs() < 2e-7);
        let plan = surface_trace::build(&mesh, &[FaceId(5), FaceId(6)], &path).unwrap();
        let out = evaluate_reference(&plan).unwrap();
        validate(&out).unwrap();
        assert_eq!(mesh, before);
        assert_eq!(plan.edge_roles["cut"].len(), 2);
        assert_eq!(plan.vertex_roles["inserted"].len(), 3);
        assert!(plan.edge_roles["cut"].iter().all(|id| out.edges[id].seam));
        for (&id, f) in &out.faces {
            let parent = plan.provenance[&id][0];
            assert_eq!(f.material, mesh.faces[&parent].material);
            let offset = if parent.0 == 5 { 0. } else { 10. };
            for (i, v) in f.vertices.iter().enumerate() {
                let p = out.vertices[v];
                assert!((f.corner_uvs[i][0] - (p[0] + offset)).abs() < 3e-6);
                assert!((f.corner_uvs[i][1] - (p[1] - offset)).abs() < 3e-6);
                assert!((out.game_attributes.uv1[&id][i][0] - (p[0] + offset + 2.)).abs() < 4e-6);
                for (k, position) in p.iter().enumerate() {
                    assert!(
                        (out.game_attributes.colors[&id][i][k] - (0.5 + position * 0.1)).abs()
                            < 2e-6
                    );
                }
            }
        }
        for (id, p) in &mesh.vertices {
            assert_eq!(&out.vertices[id], p);
        }
        assert!(
            out.edges
                .values()
                .filter(|e| !e.seam)
                .all(|e| (e.crease - 0.25).abs() < 1e-6)
        );
    }
}
#[test]
fn routes_and_cut_endpoint_constraints_reject_atomically() {
    let mesh = support::fixture(true);
    let before = mesh.clone();
    let mut p = support::across();
    p.spans[0].route = vec![FaceId(5), FaceId(5)];
    assert!(surface_trace::inspect(&mesh, &[FaceId(5), FaceId(6)], &p).is_err());
    let mut p = support::across();
    p.spans[0].start = [1., 0., 0.];
    p.spans[0].end = [0., 1., 0.];
    assert!(surface_trace::build(&mesh, &[FaceId(5), FaceId(6)], &p).is_err());
    let p = support::local();
    assert!(surface_trace::inspect(&mesh, &[FaceId(5)], &p).is_ok());
    assert!(surface_trace::build(&mesh, &[FaceId(5)], &p).is_err());
    assert_eq!(mesh, before);
}
#[test]
fn closed_nonconvex_path_across_folded_triangles() {
    let mesh = support::fixture(false);
    // Coordinates are (signed hinge distance,y) in each flat half-sheet.
    let anchors = [
        (-0.2, 0.1),
        (0.3, 0.1),
        (0.3, 0.25),
        (0.1, 0.25),
        (0.1, 0.4),
        (-0.2, 0.4),
    ];
    let anchor = |(x, y): (f32, f32)| {
        if x < 0. {
            (FaceId(5), [-x, 1. + x - y, y])
        } else {
            (FaceId(6), [1. - x - y, x, y])
        }
    };
    let spans = (0..anchors.len())
        .map(|i| {
            let (a, wa) = anchor(anchors[i]);
            let (b, wb) = anchor(anchors[(i + 1) % anchors.len()]);
            surface_trace::Span {
                route: if a == b { vec![a] } else { vec![a, b] },
                start: wa,
                end: wb,
            }
        })
        .collect();
    let p = surface_trace::Params {
        spans,
        closed: true,
        mark_seam: true,
    };
    let report = surface_trace::inspect(&mesh, &[FaceId(5), FaceId(6)], &p).unwrap();
    assert_eq!(report.pieces.len(), 8);
    let plan = surface_trace::build(&mesh, &[FaceId(5), FaceId(6)], &p).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    assert_eq!(plan.edge_roles["cut"].len(), 8);
    let mut degree = std::collections::BTreeMap::new();
    for id in &plan.edge_roles["cut"] {
        for v in out.edges[id].vertices {
            *degree.entry(v).or_insert(0) += 1;
        }
    }
    assert!(degree.values().all(|d| *d == 2));
}

#[test]
fn span_joins_reject_close_disconnected_layers_and_unmatched_closure() {
    let mut mesh = support::fixture(false);
    // Duplicate the planar first triangle on a nearby independent layer. Its
    // distance is below the former selected-global continuity tolerance.
    let original = mesh.faces[&FaceId(5)].clone();
    for &v in &original.vertices {
        let mut p = mesh.vertices[&v];
        p[2] += 1e-7;
        mesh.vertices.insert(VertexId(v.0 + 100), p);
    }
    let mut layer = original;
    layer.vertices.iter_mut().for_each(|v| v.0 += 100);
    mesh.faces.insert(FaceId(105), layer);
    mesh.game_attributes
        .uv1
        .insert(FaceId(105), mesh.game_attributes.uv1[&FaceId(5)].clone());
    mesh.game_attributes
        .colors
        .insert(FaceId(105), mesh.game_attributes.colors[&FaceId(5)].clone());
    for pair in [[101, 102], [102, 103], [101, 103]] {
        let id = EdgeId(mesh.next_id + 200);
        mesh.next_id += 1;
        mesh.edges.insert(
            id,
            PolyEdge {
                vertices: pair.map(VertexId),
                seam: false,
                crease: 0.,
            },
        );
    }
    mesh.next_id += 300;
    validate(&mesh).unwrap();
    let faces = [FaceId(5), FaceId(105)];
    let a = [0.6, 0.3, 0.1];
    let b = [0.1, 0.3, 0.6];
    let p = surface_trace::Params {
        spans: vec![
            surface_trace::Span {
                route: vec![FaceId(5)],
                start: a,
                end: b,
            },
            surface_trace::Span {
                route: vec![FaceId(105)],
                start: b,
                end: a,
            },
        ],
        closed: false,
        mark_seam: false,
    };
    assert!(surface_trace::inspect(&mesh, &faces, &p).is_err());
    let mut closed = p;
    closed.closed = true;
    assert!(surface_trace::inspect(&mesh, &faces, &closed).is_err());
    // The final closure audit also rejects unmatched endpoints in one face.
    let mut p = support::local();
    p.closed = true;
    assert!(surface_trace::inspect(&mesh, &[FaceId(5)], &p).is_err());
}
