use mesh_model::{
    controlled_quad_bevel::WidthControl,
    quad_bevel_route::{Ending, Params},
    *,
};
fn grid(curved: bool) -> PolyMesh {
    let mut text = String::new();
    for y in -7..=7 {
        for x in -8..=8 {
            text.push_str(&format!(
                "v {x} {} {}\n",
                if curved {
                    f64::from(y) * 1.25
                } else {
                    f64::from(y)
                },
                if curved {
                    -0.75 * f64::from(x).abs()
                } else {
                    0.
                }
            ));
        }
    }
    for y in 0..14 {
        for x in 0..16 {
            let a = y * 17 + x + 1;
            text.push_str(&format!("f {} {} {} {}\n", a, a + 1, a + 18, a + 17));
        }
    }
    obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn route(mesh: &PolyMesh, points: &[[i32; 2]], closed: bool) -> Vec<EdgeId> {
    let mut positions = vec![];
    for pair in points.windows(2) {
        let dx = (pair[1][0] - pair[0][0]).signum();
        let dy = (pair[1][1] - pair[0][1]).signum();
        let steps = (pair[1][0] - pair[0][0]).abs() + (pair[1][1] - pair[0][1]).abs();
        for i in 0..steps {
            positions.push([pair[0][0] + i * dx, pair[0][1] + i * dy]);
        }
    }
    positions.push(*points.last().unwrap());
    let ids = positions
        .iter()
        .map(|p| {
            *mesh
                .vertices
                .iter()
                .find(|(_, v)| {
                    v[0] == p[0] as f32
                        && v[1]
                            == p[1] as f32
                                * if mesh.vertices.values().map(|p| p[1]).fold(0f32, f32::max) > 7.
                                {
                                    1.25
                                } else {
                                    1.
                                }
                })
                .unwrap()
                .0
        })
        .collect::<Vec<_>>();
    let mut result = ids
        .windows(2)
        .map(|p| {
            *mesh
                .edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&p[0]) && e.vertices.contains(&p[1]))
                .unwrap()
                .0
        })
        .collect::<Vec<_>>();
    if closed && ids[0] != *ids.last().unwrap() {
        result.push(
            *mesh
                .edges
                .iter()
                .find(|(_, e)| {
                    e.vertices.contains(&ids[0]) && e.vertices.contains(ids.last().unwrap())
                })
                .unwrap()
                .0,
        );
    }
    result
}
fn params(closed: bool, s: usize) -> Params {
    Params {
        width: WidthControl::Constant { width: 0.25 },
        profile: (0..s)
            .map(|i| {
                let t = i as f64 / (s - 1) as f64;
                [(1. - t).powi(2), t * t]
            })
            .collect(),
        corner_support: vec![0.5],
        corner_bias: 0.,
        pole_offset: 0,
        start: if closed {
            None
        } else {
            Some(Ending {
                length: 4.,
                poles: if s == 3 { vec![] } else { vec![2.0.into()] },
            })
        },
        end: if closed {
            None
        } else {
            Some(Ending {
                length: 4.,
                poles: if s == 3 { vec![] } else { vec![2.0.into()] },
            })
        },
    }
}
#[test]
fn turning_progressive_route_is_local_all_quad_and_keeps_outside_fields() {
    for curved in [false, true] {
        for sign in [-1, 1] {
            let mut source = grid(curved);
            for (&id, f) in &mut source.faces {
                f.material = 7;
                source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
                source
                    .game_attributes
                    .colors
                    .insert(id, vec![[0.2, 0.3, 0.4, 1.]; 4]);
            }
            let edges = route(&source, &[[-5, 0], [0, 0], [0, 5 * sign]], false);
            let mut controls = params(false, 5);
            if curved {
                controls.width = WidthControl::Constant { width: 0.3125 };
            }
            let ordered_vertices = edges
                .iter()
                .flat_map(|e| source.edges[e].vertices)
                .collect::<std::collections::BTreeSet<_>>();
            let endpoints = ordered_vertices
                .iter()
                .copied()
                .filter(|v| {
                    edges
                        .iter()
                        .filter(|e| source.edges[e].vertices.contains(v))
                        .count()
                        == 1
                })
                .collect::<Vec<_>>();
            let start = endpoints[0];
            let end = endpoints[1];
            for (ending, tip) in [
                (controls.start.as_mut().unwrap(), start),
                (controls.end.as_mut().unwrap(), end),
            ] {
                let p = source.vertices[&tip];
                let pole = *ordered_vertices
                    .iter()
                    .find(|v| {
                        let q = source.vertices[v];
                        (q[0] - p[0]).abs() + (q[1] - p[1]).abs() / if curved { 1.25 } else { 1. }
                            == 2.
                    })
                    .unwrap();
                ending.poles =
                    vec![mesh_model::terminated_quad_bevel::Pole::Vertex { vertex: pole }];
                ending.length = 4.;
            }
            let p = plan(
                &source,
                &Operation::BevelQuadRoute {
                    edges,
                    params: controls,
                },
            )
            .unwrap();
            let mesh = evaluate_reference(&p).unwrap();
            validate(&mesh).unwrap();
            assert!(mesh.faces.values().all(|f| f.vertices.len() == 4));
            assert_eq!(p.vertex_roles["corner_centers"].len(), 1);
            assert_eq!(p.vertex_roles["poles_five"].len(), 2);
            assert_eq!(p.vertex_roles["poles_three"].len(), 2);
            for (&id, f) in &source.faces {
                if let Some(retained) = mesh.faces.get(&id) {
                    assert_eq!(f, retained);
                    assert_eq!(
                        source.game_attributes.uv1[&id],
                        mesh.game_attributes.uv1[&id]
                    );
                }
            }
            for (&id, v) in &source.vertices {
                if let Some(retained) = mesh.vertices.get(&id) {
                    assert_eq!(v, retained);
                }
            }
        }
    }
}
#[test]
fn closed_four_corner_loop_has_no_endpoint_fans() {
    let source = grid(true);
    let edges = route(
        &source,
        &[[-4, -3], [4, -3], [4, 3], [-4, 3], [-4, -3]],
        true,
    );
    let mut controls = params(true, 5);
    controls.width = WidthControl::Constant { width: 0.3125 };
    let p = plan(
        &source,
        &Operation::BevelQuadRoute {
            edges,
            params: controls,
        },
    )
    .unwrap();
    let mesh = evaluate_reference(&p).unwrap();
    validate(&mesh).unwrap();
    assert!(mesh.faces.values().all(|f| f.vertices.len() == 4));
    assert_eq!(p.vertex_roles["corner_centers"].len(), 4);
    assert!(p.output_roles["tips"].is_empty());
    assert!(p.vertex_roles["start"].is_empty());
    assert!(p.vertex_roles["poles_five"].is_empty());
    assert_eq!(p.vertex_roles["corner_support"].len(), 32);
    assert_eq!(
        (mesh.vertices.len(), mesh.edges.len(), mesh.faces.len()),
        (415, 798, 384)
    );
    assert_eq!(p.vertex_roles["support_0"].len(), 32);
    assert_eq!(p.edge_roles["support_0"].len(), 32);
    assert_eq!(p.output_roles["support_0"].len(), 32);
}
#[test]
fn s_route_support_spacing_and_bias_change_real_cage_shape() {
    let source = grid(false);
    let edges = route(&source, &[[-6, -4], [-1, -4], [-1, 1], [5, 1]], false);
    let a = plan(
        &source,
        &Operation::BevelQuadRoute {
            edges: edges.clone(),
            params: params(false, 5),
        },
    )
    .unwrap();
    let mut controls = params(false, 5);
    controls.corner_support = vec![0.25, 0.75];
    controls.corner_bias = 0.25;
    controls.pole_offset = 1;
    let b = plan(
        &source,
        &Operation::BevelQuadRoute {
            edges,
            params: controls,
        },
    )
    .unwrap();
    let ma = evaluate_reference(&a).unwrap();
    let mb = evaluate_reference(&b).unwrap();
    assert_eq!(a.vertex_roles["corner_centers"].len(), 2);
    assert_eq!(b.vertex_roles["corner_centers"].len(), 2);
    assert_ne!(
        ma.vertices[&a.vertex_roles["corner_centers"][0]],
        mb.vertices[&b.vertex_roles["corner_centers"][0]]
    );
    assert!(mb.faces.len() > ma.faces.len());
    validate(&mb).unwrap();
    let area = mb
        .faces
        .values()
        .map(|f| {
            f.vertices
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let a = mb.vertices[v];
                    let b = mb.vertices[&f.vertices[(i + 1) % 4]];
                    f64::from(a[0]) * f64::from(b[1]) - f64::from(a[1]) * f64::from(b[0])
                })
                .sum::<f64>()
                * 0.5
        })
        .sum::<f64>();
    assert!((area - 224.).abs() < 1e-8);
}
#[test]
fn compact_three_sample_patch_and_invalid_layouts() {
    let source = grid(false);
    let edges = route(&source, &[[-5, 0], [0, 0], [0, 5]], false);
    let p = plan(
        &source,
        &Operation::BevelQuadRoute {
            edges: edges.clone(),
            params: params(false, 3),
        },
    )
    .unwrap();
    assert!(
        evaluate_reference(&p)
            .unwrap()
            .faces
            .values()
            .all(|f| f.vertices.len() == 4)
    );
    let close = route(&source, &[[-5, 0], [0, 0], [0, 2], [5, 2]], false);
    assert!(
        plan(
            &source,
            &Operation::BevelQuadRoute {
                edges: close,
                params: params(false, 5)
            }
        )
        .is_err()
    );
    let mut p = params(false, 5);
    p.corner_support = vec![1. - 1e-12];
    assert!(plan(&source, &Operation::BevelQuadRoute { edges, params: p }).is_err());
}
#[test]
fn pole_parity_changes_spokes_and_all_outputs_resolve() {
    let source = grid(false);
    let edges = route(&source, &[[-5, 0], [0, 0], [0, 5]], false);
    let a = plan(
        &source,
        &Operation::BevelQuadRoute {
            edges: edges.clone(),
            params: params(false, 5),
        },
    )
    .unwrap();
    let mut controls = params(false, 5);
    controls.pole_offset = 1;
    let b = plan(
        &source,
        &Operation::BevelQuadRoute {
            edges,
            params: controls,
        },
    )
    .unwrap();
    let neighbors = |p: &OperationPlan| {
        let center = p.vertex_roles["corner_centers"][0];
        p.topology
            .edges
            .values()
            .filter(|e| e.vertices.contains(&center))
            .map(|e| *e.vertices.iter().find(|v| **v != center).unwrap())
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_ne!(neighbors(&a), neighbors(&b));
    for p in [&a, &b] {
        for vertices in p.vertex_roles.values() {
            assert!(vertices.iter().all(|v| p.topology.vertices.contains_key(v)));
        }
        for faces in p.output_roles.values() {
            assert!(faces.iter().all(|v| p.topology.faces.contains_key(v)));
        }
        for edges in p.edge_roles.values() {
            assert!(edges.iter().all(|v| p.topology.edges.contains_key(v)));
        }
        for (role, degree) in [("corner_poles_three", 3), ("corner_poles_five", 5)] {
            for v in &p.vertex_roles[role] {
                assert_eq!(
                    p.topology
                        .edges
                        .values()
                        .filter(|e| e.vertices.contains(v))
                        .count(),
                    degree
                );
            }
        }
    }
}
