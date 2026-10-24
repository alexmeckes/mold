use mesh_model::{
    quad_profile_network::{Cap, Params},
    *,
};
fn grid() -> PolyMesh {
    let mut s = String::new();
    for y in -7..=7 {
        for x in -7..=7 {
            s.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..14 {
        for x in 0..14 {
            let a = y * 15 + x + 1;
            s.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 16, a + 15));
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
                .all(|v| m.vertices[v][0].abs() <= 4. && m.vertices[v][1].abs() <= 4.)
        })
        .map(|(id, _)| *id)
        .collect();
    Operation::QuadProfileNetwork {
        faces,
        edges,
        params: Params {
            width: 0.125,
            floor_width: 0.0625,
            depth: -0.15,
            support: vec![],
            stations: vec![],
            cap: Cap::Square,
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
        let Operation::QuadProfileNetwork { faces, .. } = op else {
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

fn vertex(m: &PolyMesh, p: [f32; 3]) -> VertexId {
    *m.vertices.iter().find(|(_, q)| **q == p).unwrap().0
}
fn network(m: &PolyMesh, cap: Cap) -> Operation {
    let pairs = [
        ([-2., 0., 0.], [-1., 0., 0.]),
        ([-1., 0., 0.], [0., 0., 0.]),
        ([0., 0., 0.], [1., 0., 0.]),
        ([1., 0., 0.], [2., 0., 0.]),
        ([-1., 0., 0.], [-1., 1., 0.]),
        ([1., 0., 0.], [1., -1., 0.]),
        ([2., 0., 0.], [2., 1., 0.]),
    ];
    let edges = pairs
        .into_iter()
        .map(|(a, b)| {
            let a = vertex(m, a);
            let b = vertex(m, b);
            *m.edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
                .unwrap()
                .0
        })
        .collect();
    Operation::QuadProfileNetwork {
        faces: m.faces.keys().copied().collect(),
        edges,
        params: Params {
            width: 0.25,
            floor_width: 0.125,
            depth: -0.0625,
            support: vec![0.5],
            max_displacement: 0.125,
            stations: vec![mesh_model::quad_profile_network::Station {
                vertex: vertex(m, [-2., 0., 0.]),
                width: 0.1875,
                floor_width: 0.09375,
                depth: -0.03125,
            }],
            cap,
        },
    }
}
#[test]
fn two_junction_turn_stations_and_all_cap_styles() {
    let m = grid();
    for cap in [
        Cap::Square,
        Cap::Chamfer,
        Cap::Rounded { segments: 2 },
        Cap::Taper { length: 0.5 },
    ] {
        let p = plan(&m, &network(&m, cap.clone())).unwrap_or_else(|e| panic!("{cap:?}: {e}"));
        let out = evaluate_reference(&p).unwrap();
        validate(&out).unwrap();
        assert!(out.faces.values().all(|f| f.vertices.len() == 4));
        assert_eq!(p.vertex_roles["junctions"].len(), 2);
        assert_eq!(p.vertex_roles["turns"].len(), 1);
        assert!(!p.output_roles["runs"].is_empty());
        assert!(!p.output_roles["shoulders"].is_empty());
        assert!(out.vertices.values().any(|q| *q == [-2., 0., -0.03125]));
        assert!(out.vertices.values().any(|q| *q == [0., 0.125, -0.0625]));
        for id in &p.output_roles["floor"] {
            let f = &out.faces[id];
            for i in 0..4 {
                let a = out.vertices[&f.vertices[i]];
                let b = out.vertices[&f.vertices[(i + 1) % 4]];
                let c = out.vertices[&f.vertices[(i + 2) % 4]];
                assert!((b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) >= -1e-7);
            }
        }
        if matches!(cap, Cap::Taper { .. }) {
            assert!(!p.output_roles["tapers"].is_empty());
            assert!(p.output_roles["tapers"].iter().any(|id| {
                out.faces[id]
                    .vertices
                    .iter()
                    .any(|v| out.vertices[v][2] == 0.)
            }));
        }
    }
}
#[test]
fn true_network_mouth() {
    let m = mouth_grid();
    let mut op = network(&m, Cap::Square);
    let Operation::QuadProfileNetwork { edges, .. } = &mut op else {
        unreachable!()
    };
    for y in 1..2 {
        let a = vertex(&m, [2., y as f32, 0.]);
        let b = vertex(&m, [2., y as f32 + 1., 0.]);
        edges.push(
            *m.edges
                .iter()
                .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
                .unwrap()
                .0,
        );
    }
    let p = plan(&m, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert!(!p.output_roles["mouths"].is_empty());
    assert!(!p.edge_roles["mouths"].is_empty());
    assert!(!out.vertices.contains_key(&vertex(&m, [2., 2., 0.])));
}

fn mouth_grid() -> PolyMesh {
    let mut s = String::new();
    for y in -7..=2 {
        for x in -7..=7 {
            s.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..9 {
        for x in 0..14 {
            let a = y * 15 + x + 1;
            s.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 16, a + 15));
        }
    }
    obj::import_obj(&s, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}
#[test]
fn rounded_four_segment_caps() {
    let m = grid();
    let a = vertex(&m, [-1., 0., 0.]);
    let b = vertex(&m, [0., 0., 0.]);
    let edge = *m
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0;
    let op = Operation::QuadProfileNetwork {
        faces: m
            .faces
            .iter()
            .filter(|(_, f)| {
                f.vertices
                    .iter()
                    .all(|v| m.vertices[v][0].abs() <= 3. && m.vertices[v][1].abs() <= 3.)
            })
            .map(|(id, _)| *id)
            .collect(),
        edges: vec![edge],
        params: Params {
            width: 0.25,
            floor_width: 0.125,
            depth: 0.0625,
            support: vec![],
            max_displacement: 0.125,
            stations: vec![],
            cap: Cap::Rounded { segments: 4 },
        },
    };
    let p = plan(&m, &op).unwrap();
    let out = evaluate_reference(&p).unwrap();
    let w = 0.125;
    let c = 724. / 1024.;
    let witness = [(w * c) as f32, (w * c) as f32, 0.0625];
    assert!(out.vertices.values().any(|q| *q == witness));
    let ideal = w / std::f64::consts::SQRT_2;
    let error =
        ((f64::from(witness[0]) - ideal).powi(2) + (f64::from(witness[1]) - ideal).powi(2)).sqrt();
    assert!(error <= w * std::f64::consts::SQRT_2 / 2048.);
    assert!(out.vertices.values().any(|q| *q == [0.125, 0., 0.0625]));
    validate(&evaluate_reference(&p).unwrap()).unwrap();
}

#[test]
fn genuine_120_degree_y_shares_exact_floor_and_profile_rings() {
    let h = 3_f64.sqrt() / 2.;
    // Nonuniform source quads provide long center arms and an eighteen-vertex
    // collar without introducing short centerline segments.
    let arms = [[1., 0.], [-0.5, h], [-0.5, -h]];
    let mut positions = Vec::<[f32; 3]>::new();
    let mut faces = vec![];
    let stations = [0., 0.5, 0.75, 1.];
    for sector in 0..3 {
        let a = arms[sector];
        let b = arms[(sector + 1) % 3];
        let mut ids = [[0usize; 4]; 4];
        for (j, v) in stations.iter().enumerate() {
            for (i, u) in stations.iter().enumerate() {
                let q = [
                    (a[0] * u + b[0] * v) as f32,
                    (a[1] * u + b[1] * v) as f32,
                    0.,
                ];
                let id = if let Some(id) = positions.iter().position(|p| *p == q) {
                    id
                } else {
                    positions.push(q);
                    positions.len() - 1
                };
                ids[j][i] = id + 1;
            }
        }
        for j in 0..3 {
            for i in 0..3 {
                faces.push([ids[j][i], ids[j][i + 1], ids[j + 1][i + 1], ids[j + 1][i]]);
            }
        }
    }
    let mut obj = String::new();
    for q in positions {
        obj.push_str(&format!("v {} {} {}\n", q[0], q[1], q[2]));
    }
    for f in faces {
        obj.push_str(&format!("f {} {} {} {}\n", f[0], f[1], f[2], f[3]));
    }
    let m = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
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
    for i in 0..3 {
        let a = arms[i];
        let b = arms[(i + 1) % 3];
        assert!(
            ((a[0] * b[0] + a[1] * b[1]) / a[0].hypot(a[1]) / b[0].hypot(b[1]) + 0.5).abs() < 1e-12
        );
    }
    let p = plan(
        &m,
        &Operation::QuadProfileNetwork {
            faces: m.faces.keys().copied().collect(),
            edges,
            params: Params {
                width: 0.16,
                floor_width: 0.08,
                depth: -0.015625,
                support: vec![],
                stations: vec![],
                cap: Cap::Square,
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
            .all(|v| (out.vertices[v][2] + 0.015625).abs() < 1e-7)
    }));
}
#[test]
fn mouth_rejects_marked_retiring_edges() {
    let mut m = mouth_grid();
    let mut op = network(&m, Cap::Square);
    let a = vertex(&m, [2., 1., 0.]);
    let leaf = vertex(&m, [2., 2., 0.]);
    let edge = *m
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&leaf))
        .unwrap()
        .0;
    let Operation::QuadProfileNetwork { edges, .. } = &mut op else {
        unreachable!()
    };
    edges.push(edge);
    let neighbor = vertex(&m, [1., 2., 0.]);
    let marked = *m
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&leaf) && e.vertices.contains(&neighbor))
        .unwrap()
        .0;
    m.edges.get_mut(&marked).unwrap().seam = true;
    assert!(
        plan(&m, &op)
            .unwrap_err()
            .to_string()
            .contains("unmarked true transverse")
    );
}

#[test]
fn short_taper_rectangle_has_balanced_quads_and_linear_depth() {
    let xs = [-1.5, -0.75, 0., 0.75, 1.5];
    let ys = [-4.875, -3.875, -2.625, -1.625, -1.];
    let mut text = String::new();
    for y in ys {
        for x in xs {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for j in 0..4 {
        for i in 0..4 {
            let a = j * 5 + i + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let a = vertex(&mesh, [0., -2.625, 0.]);
    let b = vertex(&mesh, [0., -1.625, 0.]);
    let edge = *mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0;
    let params = Params {
        width: 0.3125,
        floor_width: 0.25,
        depth: 0.03125,
        support: vec![],
        max_displacement: 0.125,
        stations: vec![],
        cap: Cap::Taper { length: 0.25 },
    };
    let plan = plan(
        &mesh,
        &Operation::QuadProfileNetwork {
            faces: mesh.faces.keys().copied().collect(),
            edges: vec![edge],
            params,
        },
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    assert_eq!(plan.output_roles["tapers"].len(), 12);
    let mut minimum_altitude = f64::INFINITY;
    for id in &plan.output_roles["tapers"] {
        let face = &out.faces[id];
        for v in &face.vertices {
            let p = out.vertices[v];
            let distance = if p[1] >= -1.625 {
                p[1] + 1.625
            } else {
                -2.625 - p[1]
            };
            let expected = 0.03125 * (1. - distance / 0.25);
            assert!((p[2] - expected).abs() < 1e-8);
        }
        for triangle in face_triangles(&out, face).unwrap() {
            let p = triangle.map(|i| out.vertices[&face.vertices[i]].map(f64::from));
            let difference =
                |a: [f64; 3], b: [f64; 3]| std::array::from_fn::<_, 3, _>(|k| a[k] - b[k]);
            let u = difference(p[1], p[0]);
            let v = difference(p[2], p[0]);
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            let area = cross.iter().map(|x| x * x).sum::<f64>().sqrt();
            for i in 0..3 {
                let d = difference(p[(i + 1) % 3], p[i]);
                minimum_altitude =
                    minimum_altitude.min(area / d.iter().map(|x| x * x).sum::<f64>().sqrt());
            }
        }
    }
    assert!(
        minimum_altitude >= 0.08,
        "short taper minimum altitude {minimum_altitude}"
    );
    for point in [
        [0., -1.375, 0.],
        [-0.125, -1.625, 0.03125],
        [0.125, -1.625, 0.03125],
    ] {
        assert!(out.vertices.values().any(|p| *p == point));
    }
}

#[test]
fn caps_with_additional_contour_stations_retain_general_conforming_templates() {
    let mesh = grid();
    let a = vertex(&mesh, [0., -1., 0.]);
    let b = vertex(&mesh, [0., 0., 0.]);
    let edge = *mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0;
    for (cap, role, minimum) in [
        (Cap::Taper { length: 0.25 }, "tapers", 12),
        (Cap::Rounded { segments: 2 }, "caps", 6),
    ] {
        let plan = plan(
            &mesh,
            &Operation::QuadProfileNetwork {
                faces: mesh.faces.keys().copied().collect(),
                edges: vec![edge],
                params: Params {
                    width: 0.3125,
                    floor_width: 0.25,
                    depth: 0.03125,
                    support: vec![],
                    max_displacement: 0.125,
                    stations: vec![],
                    cap,
                },
            },
        )
        .unwrap();
        let out = evaluate_reference(&plan).unwrap();
        validate(&out).unwrap();
        assert!(plan.output_roles[role].len() > minimum);
        assert!(out.faces.values().all(|f| f.vertices.len() == 4));
    }
}

#[test]
fn unsplit_two_segment_rounded_caps_preserve_shape_area_and_balanced_altitudes() {
    let mut text = String::new();
    for y in -2..=2 {
        for x in -1..=1 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for j in 0..4 {
        for i in 0..2 {
            let a = j * 3 + i + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 4, a + 3));
        }
    }
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let a = vertex(&mesh, [0., -1., 0.]);
    let b = vertex(&mesh, [0., 0., 0.]);
    let edge = *mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0;
    let plan = plan(
        &mesh,
        &Operation::QuadProfileNetwork {
            faces: mesh.faces.keys().copied().collect(),
            edges: vec![edge],
            params: Params {
                width: 0.25,
                floor_width: 0.15625,
                depth: -0.015625,
                support: vec![],
                max_displacement: 0.125,
                stations: vec![],
                cap: Cap::Rounded { segments: 2 },
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    assert_eq!(plan.output_roles["caps"].len(), 6);
    let mut area = 0.;
    let mut minimum_altitude = f64::INFINITY;
    for id in &plan.output_roles["caps"] {
        let face = &out.faces[id];
        for v in &face.vertices {
            assert_eq!(out.vertices[v][2], -0.015625);
        }
        for triangle in face_triangles(&out, face).unwrap() {
            let p = triangle.map(|i| out.vertices[&face.vertices[i]]);
            let cross = f64::from(p[1][0] - p[0][0]) * f64::from(p[2][1] - p[0][1])
                - f64::from(p[1][1] - p[0][1]) * f64::from(p[2][0] - p[0][0]);
            assert!(cross > 0.);
            area += cross * 0.5;
            for i in 0..3 {
                let a = p[i];
                let b = p[(i + 1) % 3];
                let length = f64::from(a[0] - b[0]).hypot(f64::from(a[1] - b[1]));
                minimum_altitude = minimum_altitude.min(cross / length);
            }
        }
    }
    assert!((area - 2. * 0.15625f64.powi(2)).abs() < 1e-12);
    assert!(
        minimum_altitude >= 0.05,
        "rounded cap minimum altitude {minimum_altitude}"
    );
    for q in [
        [0., 0.15625, -0.015625],
        [0., -1.15625, -0.015625],
        [-0.15625, 0., -0.015625],
        [0.15625, 0., -0.015625],
    ] {
        assert!(out.vertices.values().any(|p| *p == q));
    }
}

#[test]
fn oblique_taper_uses_convex_general_fallback_without_weakening_public_audits() {
    let angle = 15f64.to_radians();
    let (s, c) = angle.sin_cos();
    let rotate = |x: f64, y: f64| [(x * c - y * s) as f32, (x * s + y * c) as f32, 0.];
    let xs = [-0.75, -0.375, 0., 0.375, 0.75];
    let ys = [-1.5, -0.5, 0.5, 1., 1.5];
    let mut text = String::new();
    for y in ys {
        for x in xs {
            let q = rotate(x, y);
            text.push_str(&format!("v {} {} 0\n", q[0], q[1]));
        }
    }
    for j in 0..4 {
        for i in 0..4 {
            let a = j * 5 + i + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let a = vertex(&mesh, rotate(0., -0.5));
    let b = vertex(&mesh, rotate(0., 0.5));
    let edge = *mesh
        .edges
        .iter()
        .find(|(_, e)| e.vertices.contains(&a) && e.vertices.contains(&b))
        .unwrap()
        .0;
    let plan = plan(
        &mesh,
        &Operation::QuadProfileNetwork {
            faces: mesh.faces.keys().copied().collect(),
            edges: vec![edge],
            params: Params {
                width: 0.3125,
                floor_width: 0.1875,
                depth: 0.0625,
                support: vec![],
                max_displacement: 0.125,
                stations: vec![],
                cap: Cap::Taper { length: 0.5 },
            },
        },
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    // Both axis-aligned quality caps have six faces. At least one oblique cap
    // must instead retain its five-face fan; the old quality-only plan rejected.
    assert!(plan.output_roles["tapers"].len() < 12);
    assert!(out.faces.values().all(|f| f.vertices.len() == 4));
    for id in &plan.output_roles["tapers"] {
        for v in &out.faces[id].vertices {
            let q = out.vertices[v];
            let along = -s * f64::from(q[0]) + c * f64::from(q[1]);
            let expected = 0.0625 * (1. - (along.abs() - 0.5) / 0.5);
            assert!((f64::from(q[2]) - expected).abs() < 1e-7);
        }
    }
}
