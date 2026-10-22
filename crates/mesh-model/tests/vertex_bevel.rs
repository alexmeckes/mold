use mesh_model::*;
use std::collections::BTreeMap;
fn cube() -> PolyMesh {
    evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap()
}
fn bevel(
    mesh: &PolyMesh,
    vertices: Vec<VertexId>,
    width: f32,
    segments: u32,
) -> Result<OperationPlan, ModelError> {
    let op = Operation::BevelVertices {
        vertices,
        width,
        segments,
    };
    plan(mesh, &op)
}
fn volume(m: &PolyMesh) -> f64 {
    m.faces
        .values()
        .flat_map(|f| {
            face_triangles(m, f)
                .unwrap()
                .into_iter()
                .map(move |t| t.map(|i| m.vertices[&f.vertices[i]].map(f64::from)))
        })
        .map(|[a, b, c]| {
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn closed(m: &PolyMesh) {
    validate(m).unwrap();
    assert!(spatial::check_intersections(m).unwrap().is_empty());
    let mut incidence = BTreeMap::new();
    for f in m.faces.values() {
        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut e = [f.vertices[i], f.vertices[j]];
            e.sort();
            *incidence.entry(e).or_insert(0usize) += 1;
        }
    }
    assert!(incidence.values().all(|n| *n == 2));
}
#[test]
fn physical_cut_volume_and_planar_refinement_are_independent_of_segments() {
    let m = cube();
    let v = *m.vertices.keys().next().unwrap();
    for width in [0.1, 0.4, 0.75] {
        for segments in [1, 2, 4, 8] {
            let p = bevel(&m, vec![v], width, segments).unwrap();
            let out = evaluate_reference(&p).unwrap();
            closed(&out);
            assert!((volume(&out) - (8. - f64::from(width).powi(3) / 6.)).abs() < 1e-6);
            let cap_area = p.output_roles["bevel_faces"]
                .iter()
                .flat_map(|id| {
                    let f = &out.faces[id];
                    face_triangles(&out, f)
                        .unwrap()
                        .into_iter()
                        .map(|t| t.map(|i| out.vertices[&f.vertices[i]].map(f64::from)))
                        .collect::<Vec<_>>()
                })
                .map(|[a, b, c]| {
                    let u: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
                    let v: [f64; 3] = std::array::from_fn(|k| c[k] - a[k]);
                    let n = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    n.iter().map(|x| x * x).sum::<f64>().sqrt() * 0.5
                })
                .sum::<f64>();
            assert!((cap_area - 3f64.sqrt() * f64::from(width).powi(2) * 0.5).abs() < 1e-6);
            assert_eq!(p.output_roles["modified_faces"].len(), 3);
            assert_eq!(
                p.output_roles["bevel_faces"].len(),
                3 * (segments as usize - 1) + 1
            );
            assert_eq!(p.vertex_roles["cut_vertices"].len(), 3 * segments as usize);
            assert_eq!(p.edge_roles["bevel_boundary"].len(), 3);
            assert_eq!(p.edge_roles["trimmed_edges"].len(), 3);
            for id in &p.output_roles["bevel_faces"] {
                assert_eq!(out.faces[id].shading, FaceShading::Flat);
            }
            assert!(!out.vertices.contains_key(&v));
        }
    }
}
#[test]
fn four_valent_pyramid_and_two_disjoint_cube_corners() {
    let m=obj::import_obj("v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv 0 0 2\nf 4 3 2 1\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\n",&Default::default(),1).unwrap().mesh;
    let v = *m.vertices.iter().find(|(_, p)| p[2] == 2.).unwrap().0;
    for segments in [1, 4] {
        let p = bevel(&m, vec![v], 0.3, segments).unwrap();
        let out = evaluate_reference(&p).unwrap();
        closed(&out);
        // Similar pyramid removal: height ratio = physical edge cut / sqrt(6).
        let ratio = 0.3f64 / 6f64.sqrt();
        let expected = 8. / 3. * (1. - ratio.powi(3));
        assert!((volume(&out) - expected).abs() < 1e-6);
        assert_eq!(p.edge_roles["bevel_boundary"].len(), 4);
    }
    let m = cube();
    let min = *m.vertices.iter().find(|(_, p)| **p == [-1.; 3]).unwrap().0;
    let max = *m.vertices.iter().find(|(_, p)| **p == [1.; 3]).unwrap().0;
    let p = bevel(&m, vec![min, max], 0.25, 2).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    assert!((volume(&out) - (8. - 2. * 0.25f64.powi(3) / 6.)).abs() < 1e-6);
    assert_eq!(p, bevel(&m, vec![max, min], 0.25, 2).unwrap());
}
#[test]
fn preserves_retained_nonconstant_fields_and_edge_policies() {
    let mut m = cube();
    for (&id, f) in &mut m.faces {
        f.material = id.0 as u32;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [m.vertices[v][0] + id.0 as f32, m.vertices[v][2]])
            .collect();
        m.game_attributes.uv1.insert(
            id,
            f.vertices
                .iter()
                .map(|v| [m.vertices[v][1], m.vertices[v][2] + id.0 as f32])
                .collect(),
        );
        m.game_attributes.colors.insert(
            id,
            f.vertices
                .iter()
                .map(|v| {
                    [
                        (m.vertices[v][0] + 1.) / 2.,
                        (m.vertices[v][1] + 1.) / 2.,
                        (m.vertices[v][2] + 1.) / 2.,
                        1.,
                    ]
                })
                .collect(),
        );
    }
    for (i, e) in m.edges.values_mut().enumerate() {
        e.seam = i % 2 == 0;
        e.crease = (i % 4) as f32 / 4.;
    }
    let v = *m.vertices.keys().next().unwrap();
    let p = bevel(&m, vec![v], 0.25, 4).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for (&id, old) in &m.faces {
        let new = &out.faces[&id];
        assert_eq!(new.material, old.material);
        assert_eq!(new.shading, old.shading);
        for (i, vertex) in old.vertices.iter().enumerate().filter(|(_, vv)| **vv != v) {
            let j = new.vertices.iter().position(|vv| vv == vertex).unwrap();
            assert_eq!(new.corner_uvs[j], old.corner_uvs[i]);
            assert_eq!(
                out.game_attributes.uv1[&id][j],
                m.game_attributes.uv1[&id][i]
            );
            assert_eq!(
                out.game_attributes.colors[&id][j],
                m.game_attributes.colors[&id][i]
            );
        }
        for (j, vertex) in new
            .vertices
            .iter()
            .enumerate()
            .filter(|(_, vv)| !m.vertices.contains_key(vv))
        {
            let pos = out.vertices[vertex];
            assert_eq!(new.corner_uvs[j], [pos[0] + id.0 as f32, pos[2]]);
            assert_eq!(
                out.game_attributes.uv1[&id][j],
                [pos[1], pos[2] + id.0 as f32]
            );
            assert_eq!(
                out.game_attributes.colors[&id][j],
                [
                    (pos[0] + 1.) / 2.,
                    (pos[1] + 1.) / 2.,
                    (pos[2] + 1.) / 2.,
                    1.
                ]
            );
        }
    }
    for (&id, e) in &m.edges {
        if !e.vertices.contains(&v) {
            assert_eq!(out.edges[&id], *e);
        }
    }
    for id in &p.edge_roles["trimmed_edges"] {
        let edge = &out.edges[id];
        let retained = *edge
            .vertices
            .iter()
            .find(|vv| m.vertices.contains_key(vv))
            .unwrap();
        let old = m
            .edges
            .values()
            .find(|e| e.vertices.contains(&v) && e.vertices.contains(&retained))
            .unwrap();
        assert_eq!((edge.seam, edge.crease), (old.seam, old.crease));
    }
    for id in &p.edge_roles["bevel_boundary"] {
        assert!(out.edges[id].seam);
        assert_eq!(out.edges[id].crease, 1.);
    }
    let caps = p.output_roles["bevel_faces"]
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let mut charts = BTreeMap::new();
    for id in &caps {
        let f = &out.faces[id];
        assert_eq!(f.corner_uvs, out.game_attributes.uv1[id]);
        for (corner, vertex) in f.vertices.iter().enumerate() {
            let pos = out.vertices[vertex];
            let expected = [
                (pos[0] + 1.) * 0.5,
                (pos[1] + 1.) * 0.5,
                (pos[2] + 1.) * 0.5,
                1.,
            ];
            assert!(
                out.game_attributes.colors[id][corner]
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| (*a - b).abs() < 1e-6)
            );
        }

        for (i, j) in f.boundary_corner_pairs().unwrap() {
            let mut pair = [f.vertices[i], f.vertices[j]];
            pair.sort();
            let values = if pair[0] == f.vertices[i] {
                [f.corner_uvs[i], f.corner_uvs[j]]
            } else {
                [f.corner_uvs[j], f.corner_uvs[i]]
            };
            if let Some(old) = charts.insert(pair, values) {
                assert_eq!(old, values);
                let e = out
                    .edges
                    .values()
                    .find(|e| {
                        let mut vs = e.vertices;
                        vs.sort();
                        vs == pair
                    })
                    .unwrap();
                assert!(!e.seam);
                assert_eq!(e.crease, 0.);
            }
        }
    }
}
#[test]
fn rejects_unsupported_fans_parameters_precision_and_invalid_sources() {
    let m = cube();
    let ids = m.vertices.keys().copied().collect::<Vec<_>>();
    for (vertices, width, segments) in [
        (vec![], 0.1, 1),
        (vec![ids[0], ids[0]], 0.1, 1),
        (vec![VertexId(u64::MAX)], 0.1, 1),
        (vec![ids[0]], 0., 1),
        (vec![ids[0]], 1., 1),
        (vec![ids[0]], 0.1, 0),
        (vec![ids[0]], 0.1, 9),
        (vec![ids[0], ids[1]], 0.1, 1),
    ] {
        assert!(bevel(&m, vertices, width, segments).is_err());
    }
    let mut open = m.clone();
    open.faces
        .remove(open.faces.keys().next().cloned().as_ref().unwrap());
    assert!(bevel(&open, vec![ids[0]], 0.1, 1).is_err());
    let mut inverted = m.clone();
    for f in inverted.faces.values_mut() {
        f.vertices.reverse();
        f.corner_uvs.reverse();
    }
    assert!(bevel(&inverted, vec![ids[0]], 0.1, 1).is_err());
    let mut far = m.clone();
    for p in far.vertices.values_mut() {
        p[0] += 100_000.;
    }
    assert!(bevel(&far, vec![ids[0]], 0.01, 1).is_err());
    let mut concave = m.clone();
    concave.vertices.insert(ids[0], [0.5, 0.5, 0.5]);
    assert!(bevel(&concave, vec![ids[0]], 0.1, 1).is_err());
}
#[test]
fn remote_source_face_holes_and_charts_survive_and_nonplanar_fans_reject() {
    let profile = Profile {
        outer: ProfileShape::Polygon {
            points: vec![[-2., -2.], [2., -2.], [2., 2.], [-2., 2.]],
        },
        holes: vec![ProfileHole {
            name: "bore".into(),
            shape: ProfileShape::Polygon {
                points: vec![[-0.5, -0.5], [-0.5, 0.5], [0.5, 0.5], [0.5, -0.5]],
            },
        }],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    let mut m = evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 2.,
            },
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, f) in &m.faces {
        m.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        m.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.6, 1.]; f.vertices.len()]);
    }
    let v = *m
        .vertices
        .iter()
        .find(|(_, p)| p[0] == -2. && p[1] == -2. && p[2] == 0.)
        .unwrap()
        .0;
    let p = bevel(&m, vec![v], 0.2, 4).unwrap();
    let out = evaluate_reference(&p).unwrap();
    closed(&out);
    for (&id, f) in &m.faces {
        if !f.hole_starts.is_empty() {
            let new = &out.faces[&id];
            assert_eq!(new.hole_names, f.hole_names);
            for (old_range, new_range) in f.ring_ranges().unwrap()[1..]
                .iter()
                .zip(&new.ring_ranges().unwrap()[1..])
            {
                assert_eq!(
                    &f.vertices[old_range.clone()],
                    &new.vertices[new_range.clone()]
                );
                assert_eq!(
                    &f.corner_uvs[old_range.clone()],
                    &new.corner_uvs[new_range.clone()]
                );
                assert_eq!(
                    &m.game_attributes.uv1[&id][old_range.clone()],
                    &out.game_attributes.uv1[&id][new_range.clone()]
                );
            }
        }
    }
    let pyramid=obj::import_obj("v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nv 0.3 0.1 2\nf 4 3 2 1\nf 1 2 5\nf 2 3 5\nf 3 4 5\nf 4 1 5\n",&Default::default(),1).unwrap().mesh;
    let v = *pyramid.vertices.iter().find(|(_, p)| p[2] == 2.).unwrap().0;
    let error = bevel(&pyramid, vec![v], 0.2, 1).unwrap_err().to_string();
    assert!(error.contains("nonplanar"), "{error}");
}
#[test]
fn vertex_bounds_query_is_inclusive_sorted_and_checks_finite_ordered_bounds() {
    use mesh_model::queries::{Query, SelectionKind, evaluate};
    let mesh = cube();
    let q = Query::VertexBounds {
        min: [-1.; 3],
        max: [-1.; 3],
    };
    let result = evaluate(&mesh, &q).unwrap();
    assert_eq!(result.kind, SelectionKind::Vertices);
    assert_eq!(result.vertices.len(), 1);
    assert_eq!(mesh.vertices[&result.vertices[0]], [-1.; 3]);
    let result = evaluate(
        &mesh,
        &Query::VertexBounds {
            min: [-1.; 3],
            max: [1.; 3],
        },
    )
    .unwrap();
    assert_eq!(
        result.vertices,
        mesh.vertices.keys().copied().collect::<Vec<_>>()
    );
    assert!(
        evaluate(
            &mesh,
            &Query::VertexBounds {
                min: [2.; 3],
                max: [3.; 3]
            }
        )
        .unwrap()
        .vertices
        .is_empty()
    );
    for query in [
        Query::VertexBounds {
            min: [f64::NAN, 0., 0.],
            max: [1.; 3],
        },
        Query::VertexBounds {
            min: [0.; 3],
            max: [f64::INFINITY, 1., 1.],
        },
        Query::VertexBounds {
            min: [2.; 3],
            max: [1.; 3],
        },
    ] {
        assert!(evaluate(&mesh, &query).is_err());
    }
    assert!(
        serde_json::from_value::<Query>(
            serde_json::json!({"kind":"vertex_bounds","min":[0,0],"max":[1,1,1]})
        )
        .is_err()
    );
    assert!(serde_json::from_value::<Query>(serde_json::json!({"kind":"vertex_bounds","min":[0,0,0],"max":[1,1,1],"mode":"contained"})).is_err());
}

#[test]
fn unrelated_components_survive_and_invalid_sources_and_budgets_reject_early() {
    let mut mesh = cube();
    let v = *mesh.vertices.keys().next().unwrap();
    let loose = VertexId(mesh.next_id);
    mesh.next_id += 1;
    mesh.vertices.insert(loose, [10., 20., 30.]);
    let before = mesh.clone();
    assert!(bevel(&mesh, vec![v], 0.25, 2).is_err());
    assert_eq!(mesh, before);
    let mut oversized = mesh.clone();
    while oversized.vertices.len() <= 16384 {
        let id = VertexId(oversized.next_id);
        oversized.next_id += 1;
        oversized.vertices.insert(id, [10., 20., 30.]);
    }
    let error = bevel(&oversized, vec![v], 0.25, 1).unwrap_err().to_string();
    assert!(error.contains("16384 vertices"), "{error}");
}

#[test]
fn disconnected_unaffected_solid_retains_all_entities() {
    let base = cube();
    let mesh = evaluate_reference(
        &plan(
            &base,
            &Operation::LinearArray {
                faces: base.faces.keys().copied().collect(),
                offset: [10., 0., 0.],
                count: 2,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let v = *base.vertices.keys().next().unwrap();
    let out = evaluate_reference(&bevel(&mesh, vec![v], 0.25, 2).unwrap()).unwrap();
    closed(&out);
    for (&id, p) in &mesh.vertices {
        if !base.vertices.contains_key(&id) {
            assert_eq!(out.vertices[&id], *p);
        }
    }
    for (&id, f) in &mesh.faces {
        if !base.faces.contains_key(&id) {
            assert_eq!(out.faces[&id], *f);
        }
    }
    for (&id, e) in &mesh.edges {
        if !base.edges.contains_key(&id) {
            assert_eq!(out.edges[&id], *e);
        }
    }
}
