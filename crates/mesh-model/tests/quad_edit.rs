use mesh_model::{
    queries::{self, BoundsMode, Query},
    *,
};
fn grid(nx: usize, ny: usize) -> PolyMesh {
    let mut m = PolyMesh::default();
    let vertex = |x: usize, y: usize| VertexId((1 + y * (nx + 1) + x) as u64);
    for y in 0..=ny {
        for x in 0..=nx {
            m.vertices.insert(vertex(x, y), [x as f32, y as f32, 0.]);
        }
    }
    let mut pairs = std::collections::BTreeSet::new();
    for y in 0..ny {
        for x in 0..nx {
            let vs = vec![
                vertex(x, y),
                vertex(x + 1, y),
                vertex(x + 1, y + 1),
                vertex(x, y + 1),
            ];
            for i in 0..4 {
                let mut pair = [vs[i], vs[(i + 1) % 4]];
                pair.sort();
                pairs.insert(pair);
            }
            m.faces.insert(
                FaceId((1000 + y * nx + x) as u64),
                PolyFace {
                    vertices: vs,
                    corner_uvs: vec![
                        [x as f32, y as f32],
                        [(x + 1) as f32, y as f32],
                        [(x + 1) as f32, (y + 1) as f32],
                        [x as f32, (y + 1) as f32],
                    ],
                    material: 3,
                    hole_starts: vec![],
                    hole_names: vec![],
                    quad_diagonal: None,
                    shading: Default::default(),
                },
            );
        }
    }
    for (i, pair) in pairs.into_iter().enumerate() {
        m.edges.insert(
            EdgeId(5000 + i as u64),
            PolyEdge {
                vertices: pair,
                seam: false,
                crease: 0.,
            },
        );
    }
    m.next_id = 10000;
    validate(&m).unwrap();
    m
}
fn edge(m: &PolyMesh, a: [f32; 3], b: [f32; 3]) -> EdgeId {
    *m.edges
        .iter()
        .find(|(_, e)| {
            let p = e.vertices.map(|v| m.vertices[&v]);
            p == [a, b] || p == [b, a]
        })
        .unwrap()
        .0
}
fn area(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap().mesh;
    t.triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.positions[i as usize].map(f64::from));
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.
        })
        .sum()
}
#[test]
fn loop_and_ring_queries_stop_at_boundary_and_select_different_quad_directions() {
    let m = grid(3, 3);
    let seed = edge(&m, [1., 1., 0.], [2., 1., 0.]);
    let loop_result = queries::evaluate(&m, &Query::EdgeLoop { edge: seed }).unwrap();
    let ring_result = queries::evaluate(&m, &Query::EdgeRing { edge: seed }).unwrap();
    assert_eq!(loop_result.edges.len(), 3);
    assert_eq!(ring_result.edges.len(), 4);
    assert!(
        loop_result
            .edges
            .iter()
            .all(|id| m.edges[id].vertices.iter().all(|v| m.vertices[v][1] == 1.))
    );
    assert!(ring_result.edges.iter().all(|id| {
        m.edges[id]
            .vertices
            .iter()
            .all(|v| m.vertices[v][0] >= 1. && m.vertices[v][0] <= 2.)
    }));
    let bounded = queries::evaluate(
        &m,
        &Query::EdgeBounds {
            min: [1., 1., 0.],
            max: [2., 1., 0.],
            mode: BoundsMode::Contained,
        },
    )
    .unwrap();
    assert_eq!(bounded.edges, vec![seed]);
    assert!(
        queries::evaluate(
            &m,
            &Query::EdgeBounds {
                min: [f64::NAN; 3],
                max: [1.; 3],
                mode: BoundsMode::Intersects
            }
        )
        .is_err()
    );
}
#[test]
fn cut_strip_interpolates_geometry_uvs_material_and_split_edge_protection() {
    let mut m = grid(1, 3);
    let seed = edge(&m, [0., 0., 0.], [1., 0., 0.]);
    m.edges.get_mut(&seed).unwrap().seam = true;
    m.edges.get_mut(&seed).unwrap().crease = 0.75;
    let before = m.clone();
    let p = plan(
        &m,
        &Operation::LoopCut {
            edge: seed,
            factor: 0.3,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(m, before);
    assert_eq!(out.faces.len(), 6);
    assert_eq!(out.vertices.len(), 12);
    assert_eq!(p.edge_roles["cut_edges"].len(), 3);
    assert_eq!(p.vertex_roles["cut_vertices"].len(), 4);
    assert!((area(&out) - 3.).abs() < 1e-6);
    assert_eq!(
        out.edges
            .values()
            .filter(|e| e.crease == 0.75 && e.seam)
            .count(),
        2
    );
    assert!(
        out.faces
            .values()
            .all(|f| f.material == 3 && f.vertices.len() == 4)
    );
    for f in out.faces.values() {
        for (id, uv) in f.vertices.iter().zip(&f.corner_uvs) {
            let point = out.vertices[id];
            assert!((point[0] - uv[0]).abs() < 1e-6 && (point[1] - uv[1]).abs() < 1e-6);
        }
    }
    assert!(m.faces.keys().all(|id| !out.faces.contains_key(id)));
    assert!(p.provenance.values().all(|parents| parents.len() == 1));
}
#[test]
fn slide_explicit_rails_moves_cut_loop_and_preserves_topology_and_attributes() {
    let m = grid(1, 2);
    let seed = edge(&m, [0., 0., 0.], [1., 0., 0.]);
    let cut = plan(
        &m,
        &Operation::LoopCut {
            edge: seed,
            factor: 0.5,
        },
    )
    .unwrap();
    let source = evaluate_reference(&cut).unwrap();
    let selected = cut.edge_roles["cut_edges"].clone();
    let moving = cut.vertex_roles["cut_vertices"].clone();
    let rails = moving
        .iter()
        .map(|&v| {
            [
                v,
                *source
                    .vertices
                    .iter()
                    .find(|(_, p)| p[0] == 1. && p[1] == source.vertices[&v][1])
                    .unwrap()
                    .0,
            ]
        })
        .collect::<Vec<_>>();
    let p = plan(
        &source,
        &Operation::EdgeSlide {
            edges: selected.clone(),
            rails: rails.clone(),
            factor: 0.25,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces, source.faces);
    assert_eq!(out.edges, source.edges);
    for id in moving {
        assert_eq!(out.vertices[&id][0], 0.625);
    }
    assert!((area(&out) - 2.).abs() < 1e-7);
    assert_eq!(p.edge_roles["slid_edges"], selected);
    assert!(
        plan(
            &source,
            &Operation::EdgeSlide {
                edges: cut.edge_roles["cut_edges"].clone(),
                rails: vec![],
                factor: 0.25
            }
        )
        .is_err()
    );
}
#[test]
fn dissolve_retires_both_parents_preserves_boundary_and_rejects_attribute_loss() {
    let mut m = grid(2, 1);
    let seed = edge(&m, [1., 0., 0.], [1., 1., 0.]);
    let p = plan(&m, &Operation::DissolveEdges { edges: vec![seed] }).unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(out.faces.len(), 1);
    assert_eq!(out.faces.values().next().unwrap().vertices.len(), 6);
    assert!((area(&out) - 2.).abs() < 1e-7);
    assert_eq!(p.provenance.values().filter(|v| v.len() == 2).count(), 1);
    m.edges.get_mut(&seed).unwrap().seam = true;
    assert!(plan(&m, &Operation::DissolveEdges { edges: vec![seed] }).is_err());
    m.edges.get_mut(&seed).unwrap().seam = false;
    m.faces.values_mut().next().unwrap().material = 8;
    assert!(plan(&m, &Operation::DissolveEdges { edges: vec![seed] }).is_err());
}
#[test]
fn invalid_factors_ambiguity_and_protected_dissolve_never_repair() {
    let m = grid(1, 1);
    let seed = *m.edges.keys().next().unwrap();
    for factor in [0., 1., f32::NAN, -0.1] {
        assert!(plan(&m, &Operation::LoopCut { edge: seed, factor }).is_err());
    }
    assert!(plan(&m, &Operation::DissolveEdges { edges: vec![seed] }).is_err());
    assert!(
        plan(
            &m,
            &Operation::LoopCut {
                edge: EdgeId(999999),
                factor: 0.5
            }
        )
        .is_err()
    );
}

#[test]
fn cut_is_orientation_independent_and_closed_box_strip_is_watertight() {
    let source = grid(1, 2);
    let seed = edge(&source, [0., 0., 0.], [1., 0., 0.]);
    let a = evaluate_reference(
        &plan(
            &source,
            &Operation::LoopCut {
                edge: seed,
                factor: 0.3,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let mut reversed = source.clone();
    for f in reversed.faces.values_mut() {
        f.vertices.reverse();
        f.corner_uvs.reverse();
        f.shading = FaceShading::Smooth;
    }
    let b = evaluate_reference(
        &plan(
            &reversed,
            &Operation::LoopCut {
                edge: seed,
                factor: 0.3,
            },
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(a.vertices, b.vertices);
    assert!(b.faces.values().all(|f| f.shading == FaceShading::Smooth));
    assert!((area(&a) + area(&b)).abs() < 1e-6);
    let cube = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    let cut = plan(
        &cube,
        &Operation::LoopCut {
            edge: *cube.edges.keys().next().unwrap(),
            factor: 0.375,
        },
    )
    .unwrap();
    let out = evaluate_reference(&cut).unwrap();
    assert_eq!(cut.edge_roles["cut_edges"].len(), 4);
    assert_eq!(out.faces.len(), 10);
    assert_eq!(out.vertices.len(), 12);
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        2
    );
    let mesh = triangulate(&out).unwrap().mesh;
    let volume = mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum::<f64>();
    assert!((volume - 8.).abs() < 1e-7);
}

fn warped_attributed_quad() -> PolyMesh {
    let mut m = grid(1, 1);
    m.vertices.get_mut(&VertexId(4)).unwrap()[2] = 0.6;
    let f = m.faces.get_mut(&FaceId(1000)).unwrap();
    f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    f.corner_uvs = vec![[0., 0.], [2., 0.], [6., 4.], [0., 2.]];
    m.game_attributes
        .uv1
        .insert(FaceId(1000), vec![[0., 0.], [4., 0.], [8., 8.], [0., 4.]]);
    m.game_attributes.colors.insert(
        FaceId(1000),
        vec![
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [1., 1., 0., 1.],
            [0., 1., 0., 1.],
        ],
    );
    validate(&m).unwrap();
    m
}
#[test]
fn curved_reprofile_cut_preserves_actual_edge_stencils_and_measures_surface_change() {
    let mut m = warped_attributed_quad();
    let seed = edge(&m, [0., 0., 0.], [1., 0., 0.]);
    m.edges.get_mut(&seed).unwrap().crease = 0.75;
    m.edges.get_mut(&seed).unwrap().seam = true;
    let before = m.clone();
    assert!(
        plan(
            &m,
            &Operation::LoopCut {
                edge: seed,
                factor: 0.5
            }
        )
        .is_err()
    );
    let p = plan(
        &m,
        &Operation::CurvedLoopCutReprofile {
            edge: seed,
            factor: 0.5,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(m, before);
    assert_eq!(out.faces.len(), 2);
    assert_eq!(out.game_attributes.uv1.len(), 2);
    assert_eq!(out.game_attributes.colors.len(), 2);
    assert_eq!(
        out.edges
            .values()
            .filter(|e| e.crease == 0.75 && e.seam)
            .count(),
        2
    );
    for (&id, f) in &out.faces {
        assert_eq!(f.quad_diagonal, Some(QuadDiagonal::ZeroTwo));
        assert_eq!(p.provenance[&id], vec![FaceId(1000)]);
        for (k, v) in f.vertices.iter().enumerate() {
            if m.vertices.contains_key(v) {
                continue;
            }
            let recipe = p.positions.iter().find(|r| r.vertex == *v).unwrap();
            let uv = |values: &Vec<[f32; 2]>| {
                std::array::from_fn::<_, 2, _>(|axis| {
                    recipe
                        .terms
                        .iter()
                        .map(|t| {
                            let index = m.faces[&FaceId(1000)]
                                .vertices
                                .iter()
                                .position(|x| *x == t.source)
                                .unwrap();
                            t.weight * values[index][axis]
                        })
                        .sum::<f32>()
                })
            };
            assert_eq!(f.corner_uvs[k], uv(&m.faces[&FaceId(1000)].corner_uvs));
            assert_eq!(
                out.game_attributes.uv1[&id][k],
                uv(&m.game_attributes.uv1[&FaceId(1000)])
            );
            let color = std::array::from_fn::<_, 4, _>(|axis| {
                recipe
                    .terms
                    .iter()
                    .map(|t| {
                        let index = m.faces[&FaceId(1000)]
                            .vertices
                            .iter()
                            .position(|x| *x == t.source)
                            .unwrap();
                        t.weight * m.game_attributes.colors[&FaceId(1000)][index][axis]
                    })
                    .sum::<f32>()
            });
            assert_eq!(out.game_attributes.colors[&id][k], color);
        }
    }
    // Original zero_two triangle surface at x=y=.5 lies on its diagonal:
    // z=.3. New cut-edge midpoint has z=.15. This intentionally measures the
    // interior change instead of claiming that a bilinear sample preserves it.
    let points = out.edges[&p.edge_roles["cut_edges"][0]]
        .vertices
        .map(|v| out.vertices[&v]);
    let midpoint = std::array::from_fn::<_, 3, _>(|i| (points[0][i] + points[1][i]) * 0.5);
    assert_eq!([midpoint[0], midpoint[1]], [0.5, 0.5]);
    assert!((midpoint[2] - 0.15).abs() < 1e-6);
    assert!((0.3 - midpoint[2] - 0.15).abs() < 1e-6);
    // A second transverse cut adds another support loop to the curved cage.
    let second_seed = out
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&VertexId(1)) && e.vertices.contains(&VertexId(3)))
        .unwrap()
        .0;
    let second = plan(
        &out,
        &Operation::CurvedLoopCutReprofile {
            edge: *second_seed,
            factor: 0.2,
        },
    )
    .unwrap();
    assert_eq!(evaluate_reference(&second).unwrap().faces.len(), 4);
}
#[test]
fn curved_slide_retains_attributes_and_rejects_inverted_neighbors_atomically() {
    let m = warped_attributed_quad();
    let seed = edge(&m, [0., 0., 0.], [1., 0., 0.]);
    let cut = plan(
        &m,
        &Operation::CurvedLoopCutReprofile {
            edge: seed,
            factor: 0.5,
        },
    )
    .unwrap();
    let source = evaluate_reference(&cut).unwrap();
    let rails = cut.vertex_roles["cut_vertices"]
        .iter()
        .map(|&v| {
            let to = source
                .vertices
                .iter()
                .find(|(_, p)| p[0] == 1. && p[1] == source.vertices[&v][1])
                .unwrap()
                .0;
            [v, *to]
        })
        .collect::<Vec<_>>();
    let p = plan(
        &source,
        &Operation::CurvedEdgeSlide {
            edges: cut.edge_roles["cut_edges"].clone(),
            rails: rails.clone(),
            factor: 0.25,
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    assert_eq!(source.faces, out.faces);
    assert_eq!(source.edges, out.edges);
    assert_eq!(source.game_attributes, out.game_attributes);
    for [a, b] in rails {
        for i in 0..3 {
            assert!(
                (out.vertices[&a][i]
                    - (source.vertices[&a][i] * 0.75 + source.vertices[&b][i] * 0.25))
                    .abs()
                    < 1e-6
            );
        }
    }
    let mut invalid = grid(1, 2);
    invalid.vertices.get_mut(&VertexId(5)).unwrap()[0] = 2.;
    invalid.vertices.get_mut(&VertexId(6)).unwrap()[0] = 3.;
    for f in invalid.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    let moving = edge(&invalid, [0., 1., 0.], [1., 1., 0.]);
    let snapshot = invalid.clone();
    assert!(
        plan(
            &invalid,
            &Operation::CurvedEdgeSlide {
                edges: vec![moving],
                rails: vec![[VertexId(3), VertexId(1)], [VertexId(4), VertexId(6)]],
                factor: 0.9
            }
        )
        .is_err()
    );
    assert_eq!(invalid, snapshot);
    for factor in [0., 1., f32::NAN, f32::INFINITY] {
        assert!(
            plan(
                &m,
                &Operation::CurvedLoopCutReprofile { edge: seed, factor }
            )
            .is_err()
        );
    }
}
