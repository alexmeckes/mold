use mesh_model::{
    quad_profile_network::{self, Cap, CurvedParams, EndBlend, Params, RefinedParams, WallKnot},
    *,
};

fn fixture(graph: &[[[f32; 2]; 2]], oriented: bool) -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
    let mut text = String::new();
    for y in -6..=6 {
        for x in -6..=6 {
            if oriented {
                text.push_str(&format!("v 0 {x} {y}\n"));
            } else {
                text.push_str(&format!("v {x} {y} 0\n"));
            }
        }
    }
    for y in 0..12 {
        for x in 0..12 {
            let a = y * 13 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 14, a + 13));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                if oriented {
                    [p[1] / 16. + 0.5, p[2] / 16. + 0.5]
                } else {
                    [p[0] / 16. + 0.5, p[1] / 16. + 0.5]
                }
            })
            .collect();
        mesh.game_attributes
            .uv1
            .insert(*id, face.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            *id,
            face.corner_uvs
                .iter()
                .map(|uv| [uv[0], uv[1], 0.25, 1.])
                .collect(),
        );
    }
    let vertex = |q: [f32; 2]| {
        *mesh
            .vertices
            .iter()
            .find(|(_, p)| {
                **p == if oriented {
                    [0., q[0], q[1]]
                } else {
                    [q[0], q[1], 0.]
                }
            })
            .unwrap()
            .0
    };
    let edges = graph
        .iter()
        .map(|e| {
            let vs = e.map(vertex);
            *mesh
                .edges
                .iter()
                .find(|(_, e)| vs.iter().all(|v| e.vertices.contains(v)))
                .unwrap()
                .0
        })
        .collect();
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                if oriented {
                    p[1].abs() <= 5. && p[2].abs() <= 5.
                } else {
                    p[0].abs() <= 5. && p[1].abs() <= 5.
                }
            })
        })
        .map(|(id, _)| *id)
        .collect();
    (mesh, faces, edges)
}
fn params(sign: f64) -> CurvedParams {
    CurvedParams {
        refined: RefinedParams {
            profile: Params {
                width: 0.3125,
                floor_width: 0.25,
                depth: sign * 0.25,
                support: vec![],
                max_displacement: 0.25,
                stations: vec![],
                cap: Cap::Taper { length: 0.25 },
            },
            floor_collar: 0.09375,
            shoulder_collar: 0.0625,
            cap_pole: None,
        },
        wall_profile: vec![WallKnot {
            offset: 0.03125,
            depth: sign * 0.1875,
        }],
        end_blend: EndBlend {
            row_spacing: vec![],
            body_slope: 0.,
            tip_slope: 0.,
            pole: 0.375,
        },
    }
}
#[test]
fn turns_t_and_x_share_authored_sections_and_preserve_outside() {
    let cases = [
        vec![[[0., 0.], [1., 0.]], [[1., 0.], [1., 1.]]],
        vec![
            [[0., 0.], [1., 0.]],
            [[0., 0.], [-1., 0.]],
            [[0., 0.], [0., 1.]],
        ],
        vec![
            [[0., 0.], [1., 0.]],
            [[0., 0.], [-1., 0.]],
            [[0., 0.], [0., 1.]],
            [[0., 0.], [0., -1.]],
        ],
    ];
    for (case, graph) in cases.iter().enumerate() {
        for sign in [-1., 1.] {
            for oriented in [false, true] {
                let (source, faces, edges) = fixture(graph, oriented);
                let p = params(sign);
                let plan =
                    quad_profile_network::build_blended(&source, &faces, &edges, &p).unwrap();
                let out = evaluate_reference(&plan).unwrap();
                validate(&out).unwrap();
                assert!(out.faces.values().all(|f| f.vertices.len() == 4));
                assert_eq!(
                    out.vertices.len() as isize - out.edges.len() as isize
                        + out.faces.len() as isize,
                    1
                );
                let axis = if oriented { 0 } else { 2 };
                for v in &plan.vertex_roles[if case == 0 { "turns" } else { "junctions" }] {
                    assert!((f64::from(out.vertices[v][axis]) - sign * 0.25).abs() < 1e-7);
                }
                assert_eq!(
                    plan.vertex_roles["end_grid_controls"].len(),
                    4 * (if case == 0 { 2 } else { case + 2 })
                );
                for (id, face) in &source.faces {
                    if !faces.contains(id) {
                        assert_eq!(out.faces[id], *face);
                        for v in &face.vertices {
                            assert_eq!(out.vertices[v], source.vertices[v]);
                        }
                    }
                }
                for id in &plan.output_roles["faces"] {
                    let f = &out.faces[id];
                    assert_eq!(f.material, 7);
                    assert_eq!(f.shading, FaceShading::Smooth);
                    for (j, v) in f.vertices.iter().enumerate() {
                        let xyz = out.vertices[v];
                        let q = if oriented {
                            [xyz[1], xyz[2]]
                        } else {
                            [xyz[0], xyz[1]]
                        };
                        let expected = [q[0] / 16. + 0.5, q[1] / 16. + 0.5];
                        for (k, value) in expected.iter().enumerate() {
                            assert!((f.corner_uvs[j][k] - value).abs() < 1e-6);
                            assert!((out.game_attributes.uv1[id][j][k] - value).abs() < 1e-6);
                            assert!((out.game_attributes.colors[id][j][k] - value).abs() < 1e-6);
                        }
                    }
                }
                // Independently compute endpoint envelopes from the authored tree.
                // A leaf points away from its sole neighboring node.
                let mut adjacency = std::collections::BTreeMap::<(i32, i32), Vec<[f32; 2]>>::new();
                for e in graph {
                    for (a, b) in [(e[0], e[1]), (e[1], e[0])] {
                        adjacency
                            .entry((a[0] as i32, a[1] as i32))
                            .or_default()
                            .push(b);
                    }
                }
                for id in &plan.output_roles["floor"] {
                    for v in &out.faces[id].vertices {
                        let xyz = out.vertices[v];
                        let q = if oriented {
                            [xyz[1], xyz[2]]
                        } else {
                            [xyz[0], xyz[1]]
                        };
                        let mut expected = sign * 0.25;
                        for (&(x, y), neighbors) in &adjacency {
                            if neighbors.len() == 1 {
                                let d = [x as f32 - neighbors[0][0], y as f32 - neighbors[0][1]];
                                let length = d[0].hypot(d[1]);
                                let u = [d[0] / length, d[1] / length];
                                let relative = [q[0] - x as f32, q[1] - y as f32];
                                let along = relative[0] * u[0] + relative[1] * u[1];
                                let across = (relative[0] * u[1] - relative[1] * u[0]).abs();
                                if along > 0. && across < 0.4 {
                                    let fade = (1. - f64::from(along) / 0.25).clamp(0., 1.);
                                    expected = sign * 0.25 * fade * fade * (3. - 2. * fade);
                                }
                            }
                        }
                        assert!(
                            (f64::from(xyz[axis]) - expected).abs() < 2e-7,
                            "{xyz:?} expected {expected}"
                        );
                    }
                }
                // Every wall section vertex in the body keeps the physical authored
                // depth, including concave and convex junction sectors.
                let mut body_knots = 0;
                for v in &plan.vertex_roles["profile_1"] {
                    let xyz = out.vertices[v];
                    let q = if oriented {
                        [xyz[1], xyz[2]]
                    } else {
                        [xyz[0], xyz[1]]
                    };
                    let inside = graph.iter().any(|e| {
                        let d = [e[1][0] - e[0][0], e[1][1] - e[0][1]];
                        let t = ((q[0] - e[0][0]) * d[0] + (q[1] - e[0][1]) * d[1])
                            / (d[0] * d[0] + d[1] * d[1]);
                        (0.01..0.99).contains(&t)
                    });
                    if inside && (f64::from(xyz[axis]) - sign * 0.1875).abs() < 1e-7 {
                        body_knots += 1;
                    }
                    assert!(
                        f64::from(xyz[axis]) * sign >= -1e-7
                            && f64::from(xyz[axis]) * sign <= 0.1875001
                    );
                }
                assert!(body_knots >= 4);
                assert!(quad_profile_network::build_curved(&source, &faces, &edges, &p).is_err());
            }
        }
    }
}

#[test]
fn malformed_blended_controls_do_not_mutate_source() {
    let (source, faces, edges) = fixture(&[[[0., 0.], [1., 0.]], [[0., 0.], [0., 1.]]], false);
    let before = source.clone();
    let good = params(1.);
    for offset in [0., 0.0625, f64::NAN] {
        let mut p = good.clone();
        p.wall_profile[0].offset = offset;
        assert!(quad_profile_network::build_blended(&source, &faces, &edges, &p).is_err());
    }
    for depth in [0., -0.1, 0.25, f64::NAN] {
        let mut p = good.clone();
        p.wall_profile[0].depth = depth;
        assert!(quad_profile_network::build_blended(&source, &faces, &edges, &p).is_err());
    }
    let mut p = good.clone();
    p.refined.profile.support = vec![0.5];
    assert!(quad_profile_network::build_blended(&source, &faces, &edges, &p).is_err());
    assert!(
        quad_profile_network::build_blended(&source, &faces, &[edges[0], edges[0]], &good).is_err()
    );
    assert_eq!(source, before);
}

#[test]
fn t_junction_has_shared_full_depth_center_and_can_form_a_directional_shell() {
    let (source, faces, edges) = fixture(
        &[
            [[0., 0.], [1., 0.]],
            [[0., 0.], [-1., 0.]],
            [[0., 0.], [0., 1.]],
        ],
        false,
    );
    let p = params(-1.);
    let detail = quad_profile_network::build_blended(&source, &faces, &edges, &p).unwrap();
    let out = evaluate_reference(&detail).unwrap();
    validate(&out).unwrap();
    assert_eq!(detail.vertex_roles["junctions"].len(), 1);
    let center = detail.vertex_roles["junctions"][0];
    assert_eq!(out.vertices[&center], [0., 0., -0.25]);
    let shell = plan(
        &out,
        &Operation::DirectionalQuadShell {
            faces: out.faces.keys().copied().collect(),
            params: directional_quad_shell::DirectionalQuadShellParams {
                thickness: 0.0625,
                placement: variable_shell::ShellPlacement::Centered,
                direction: [0., 0., 1.],
            },
        },
    )
    .unwrap();
    let solid = evaluate_reference(&shell).unwrap();
    validate(&solid).unwrap();
    let mut uses = std::collections::BTreeMap::new();
    for face in solid.faces.values() {
        for j in 0..face.vertices.len() {
            let mut edge = [
                face.vertices[j],
                face.vertices[(j + 1) % face.vertices.len()],
            ];
            edge.sort();
            *uses.entry(edge).or_insert(0usize) += 1;
        }
    }
    assert!(uses.values().all(|n| *n == 2));
}
