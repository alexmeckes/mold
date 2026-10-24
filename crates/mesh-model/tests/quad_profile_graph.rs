use mesh_model::{quad_profile_graph::Params, *};
fn grid() -> PolyMesh {
    let mut s = String::new();
    for y in -3..=3 {
        for x in -3..=3 {
            s.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..6 {
        for x in 0..6 {
            let a = y * 7 + x + 1;
            s.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
        }
    }
    obj::import_obj(&s, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
fn setup(m: &PolyMesh, degree: usize) -> Operation {
    let center = *m
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 0.])
        .unwrap()
        .0;
    let edges = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&center))
        .take(degree)
        .map(|(id, _)| *id)
        .collect();
    let faces = m
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices
                .iter()
                .all(|v| m.vertices[v][0].abs() <= 2. && m.vertices[v][1].abs() <= 2.)
        })
        .map(|(id, _)| *id)
        .collect();
    Operation::QuadProfileGraph {
        faces,
        edges,
        params: Params {
            width: 0.25,
            floor_width: 0.12,
            depth: -0.15,
            support: vec![],
            max_displacement: 0.2,
        },
    }
}
#[test]
fn exact_t_x_local_profiles() {
    for degree in [3, 4] {
        let m = grid();
        let op = setup(&m, degree);
        let p = plan(&m, &op).unwrap();
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        assert!(out.faces.values().all(|f| f.vertices.len() == 4));
        for id in &p.output_roles["floor"] {
            assert!(
                out.faces[id]
                    .vertices
                    .iter()
                    .all(|v| (out.vertices[v][2] + 0.15).abs() < 1e-7)
            );
        }
        for id in &p.output_roles["shoulders"] {
            assert!(
                out.faces[id]
                    .vertices
                    .iter()
                    .all(|v| out.vertices[v][2] == 0.)
            );
        }
        let Operation::QuadProfileGraph { faces, .. } = op else {
            unreachable!()
        };
        for (id, f) in &m.faces {
            if !faces.contains(id) {
                assert_eq!(&out.faces[id], f);
                for v in &f.vertices {
                    assert_eq!(out.vertices[v], m.vertices[v]);
                }
            }
        }
    }
}
#[test]
fn true_boundary_mouth_is_open_exact_profile_and_other_endings_are_capped() {
    let m = grid();
    let center = *m
        .vertices
        .iter()
        .find(|(_, p)| **p == [2., 0., 0.])
        .unwrap()
        .0;
    let tips = [[3., 0., 0.], [1., 0., 0.], [2., 1., 0.]];
    let edges = tips
        .iter()
        .map(|p| {
            let tip = *m.vertices.iter().find(|(_, q)| *q == p).unwrap().0;
            *m.edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&center) && e.vertices.contains(&tip))
                .unwrap()
                .0
        })
        .collect();
    let faces = m
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices
                .iter()
                .all(|v| m.vertices[v][0] >= 0. && m.vertices[v][1].abs() <= 2.)
        })
        .map(|(id, _)| *id)
        .collect();
    let operation = Operation::QuadProfileGraph {
        faces,
        edges,
        params: Params {
            width: 0.25,
            floor_width: 0.125,
            depth: -0.125,
            support: vec![0.25, 0.75],
            max_displacement: 0.2,
        },
    };
    let p = plan(&m, &operation).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert!(!p.output_roles["mouths"].is_empty());
    assert!(!p.output_roles["caps"].is_empty());
    assert!(!p.edge_roles["mouths"].is_empty());
    for id in &p.edge_roles["mouths"] {
        let pair = out.edges[id].vertices;
        assert!(boundary_pair_is_new(&m, pair));
    }
    let tip = *m
        .vertices
        .iter()
        .find(|(_, q)| **q == [3., 0., 0.])
        .unwrap()
        .0;
    let marked_id = *m
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices.contains(&tip) && e.vertices.iter().all(|v| m.vertices[v][0] == 3.)
        })
        .unwrap()
        .0;
    let mut marked = m.clone();
    marked.edges.get_mut(&marked_id).unwrap().seam = true;
    assert!(plan(&marked, &operation).is_err());

    let boundary = out
        .edges
        .values()
        .filter(|e| {
            out.faces
                .values()
                .filter(|f| {
                    f.vertices.contains(&e.vertices[0]) && f.vertices.contains(&e.vertices[1])
                })
                .count()
                == 1
        })
        .collect::<Vec<_>>();
    assert_eq!(
        p.edge_roles["mouths"].len(),
        boundary
            .iter()
            .filter(|e| boundary_pair_is_new(&m, e.vertices))
            .count()
    );
    for y in [-0.125, 0.125] {
        assert!(boundary.iter().flat_map(|e| e.vertices).any(|v| {
            let q = out.vertices[&v];
            (q[0] - 3.).abs() < 1e-6 && (q[1] - y).abs() < 1e-6 && (q[2] + 0.125).abs() < 1e-6
        }));
    }
    assert!(
        boundary
            .iter()
            .flat_map(|e| e.vertices)
            .filter(|v| out.vertices[v][2] != 0.)
            .all(|v| out.vertices[&v][0] == 3.)
    );
}
#[test]
fn genuine_120_degree_y_shares_exact_floor_and_profile_rings() {
    let h = 3_f64.sqrt() / 2.;
    let mut s = String::new();
    for p in [
        [0., 0.],
        [1., 0.],
        [-0.5, h],
        [-0.5, -h],
        [0.5, h],
        [-1., 0.],
        [0.5, -h],
    ] {
        s.push_str(&format!("v {} {} 0\n", p[0], p[1]));
    }
    s.push_str("f 1 2 5 3\nf 1 3 6 4\nf 1 4 7 2\n");
    let coarse = obj::import_obj(&s, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let refined = plan(
        &coarse,
        &Operation::SubdivideFaces {
            faces: coarse.faces.keys().copied().collect(),
            segments: 2,
        },
    )
    .unwrap();
    let m = evaluate_reference(&refined).unwrap();
    let center = *m
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 0.])
        .unwrap()
        .0;
    let edges = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&center))
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 3);
    let p = plan(
        &m,
        &Operation::QuadProfileGraph {
            faces: m.faces.keys().copied().collect(),
            edges,
            params: Params {
                width: 0.12,
                floor_width: 0.06,
                depth: -0.02,
                support: vec![],
                max_displacement: 0.05,
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        1
    );
    assert!(!p.output_roles["caps"].is_empty());
    assert!(out.faces.values().all(|f| f.vertices.len() == 4));
    assert!(p.output_roles["floor"].iter().all(|id| {
        out.faces[id]
            .vertices
            .iter()
            .all(|v| (out.vertices[v][2] + 0.02).abs() < 1e-7)
    }));
}

fn boundary_pair_is_new(source: &PolyMesh, pair: [VertexId; 2]) -> bool {
    !source
        .edges
        .values()
        .any(|e| e.vertices == pair || e.vertices == [pair[1], pair[0]])
}
#[test]
fn bounded_layout_prefers_convex_closed_floor_fans() {
    for degree in [3, 4] {
        let m = grid();
        let mut op = setup(&m, degree);
        if let Operation::QuadProfileGraph { params, .. } = &mut op {
            params.width = 0.3125;
            params.floor_width = 0.1875;
            params.depth = 0.0625;
        }
        let p = plan(&m, &op).unwrap();
        let mut out = evaluate_reference(&p).unwrap();
        for id in &p.output_roles["floor"] {
            let f = &out.faces[id];
            for i in 0..4 {
                let a = out.vertices[&f.vertices[i]];
                let b = out.vertices[&f.vertices[(i + 1) % 4]];
                let c = out.vertices[&f.vertices[(i + 2) % 4]];
                let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                assert!(cross >= -1e-7, "reflex floor corner {id:?}: {cross}");
            }
        }
        // Author the two mechanical break contours. Floor spokes and the
        // surrounding body stay smooth; complete publication validates contacts.
        for role in ["profile_0", "profile_1"] {
            for edge in &p.edge_roles[role] {
                out.edges.get_mut(edge).unwrap().crease = 1.;
            }
        }
        let shell = plan(
            &out,
            &Operation::QuadShell {
                faces: out.faces.keys().copied().collect(),
                params: quad_shell::QuadShellParams {
                    thickness: 0.03125,
                    placement: variable_shell::ShellPlacement::Inward,
                    weights: vec![],
                },
            },
        )
        .unwrap();
        let shell = evaluate_reference(&shell).unwrap();
        let subdivision = plan(
            &shell,
            &Operation::Subdivide {
                faces: shell.faces.keys().copied().collect(),
            },
        )
        .unwrap();
        let subdivided = evaluate_reference(&subdivision).unwrap();
        validate(&subdivided).unwrap();
        assert_eq!(subdivided.faces.len(), 4 * shell.faces.len());
    }
}
