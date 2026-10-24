use mesh_model::{
    quad_profile_network::{Cap, CurvedParams, EndBlend, Params, RefinedParams, WallKnot},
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
fn actual_adapter_extended_profiles_and_directional_shell_match_reference() {
    use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
    let ctx = GpuContext::new().unwrap();
    eprintln!("extended profile actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    for graph in [
        vec![[[0., 0.], [1., 0.]], [[1., 0.], [1., 1.]]],
        vec![
            [[0., 0.], [1., 0.]],
            [[0., 0.], [-1., 0.]],
            [[0., 0.], [0., 1.]],
            [[0., 0.], [0., -1.]],
        ],
    ] {
        let (source, faces, edges) = fixture(&graph, false);
        for sign in [-1., 1.] {
            let recipe = plan(
                &source,
                &Operation::QuadProfileNetworkExtended {
                    faces: faces.clone(),
                    edges: edges.clone(),
                    params: mesh_model::quad_profile_network::ExtendedParams {
                        section: params(sign),
                        shoulder_spacing: vec![0.5],
                    },
                },
            )
            .unwrap();
            let reference = evaluate_reference(&recipe).unwrap();
            let gpu = executor
                .evaluate(&ctx, &recipe)
                .unwrap()
                .finish(&ctx)
                .unwrap();
            assert_eq!(gpu.mesh(), &reference);
            validate(gpu.mesh()).unwrap();
            let shell = plan(
                &reference,
                &Operation::DirectionalQuadShell {
                    faces: reference.faces.keys().copied().collect(),
                    params: directional_quad_shell::DirectionalQuadShellParams {
                        thickness: 0.0625,
                        placement: variable_shell::ShellPlacement::Centered,
                        direction: [0., 0., 1.],
                    },
                },
            )
            .unwrap();
            let expected = evaluate_reference(&shell).unwrap();
            let actual = executor
                .evaluate(&ctx, &shell)
                .unwrap()
                .finish(&ctx)
                .unwrap();
            assert_eq!(actual.mesh(), &expected);
            validate(actual.mesh()).unwrap();
        }
    }
}

fn check_oblique_station_or_outlet(outlet: bool, sign: f64) {
    use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "extended station/outlet actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    {
        let graph = if outlet {
            (0..6)
                .map(|x| [[x as f32, 0.], [x as f32 + 1., 0.]])
                .collect()
        } else {
            vec![
                [[0., 0.], [1., 0.]],
                [[0., 0.], [-1., 0.]],
                [[0., 0.], [0., 1.]],
            ]
        };
        let (mut source, _, edges) = fixture(&graph, false);
        let mut section = params(sign);
        let faces = if outlet {
            source.faces.keys().copied().collect()
        } else {
            for p in source.vertices.values_mut() {
                p[0] *= 2.;
                p[1] *= 2.;
            }
            let selected = source
                .faces
                .iter()
                .filter(|(_, f)| {
                    f.vertices.iter().all(|v| {
                        let p = source.vertices[v];
                        p[0].abs() <= 4. && p[1].abs() <= 4.
                    })
                })
                .map(|(id, _)| *id)
                .collect();
            let center = *source
                .vertices
                .iter()
                .find(|(_, p)| **p == [0., 0., 0.])
                .unwrap()
                .0;
            source.vertices.insert(center, [0.125, 0.125, 0.]);
            let endpoint = *source
                .vertices
                .iter()
                .find(|(_, p)| **p == [2., 0., 0.])
                .unwrap()
                .0;
            section.refined.profile.width = 0.5625;
            section.refined.profile.floor_width = 0.3125;
            section.refined.profile.depth = sign * 0.125;
            section.refined.profile.max_displacement = 0.25;
            section.refined.profile.cap = Cap::Taper { length: 0.5 };
            section.refined.floor_collar = 0.09375;
            section.refined.shoulder_collar = 0.25;
            section.wall_profile = vec![WallKnot {
                offset: 0.125,
                depth: sign * 0.09375,
            }];
            section
                .refined
                .profile
                .stations
                .push(mesh_model::quad_profile_network::Station {
                    vertex: endpoint,
                    width: 0.59375,
                    floor_width: 0.34375,
                    depth: sign * 0.09375,
                });
            selected
        };
        let recipe = plan(
            &source,
            &Operation::QuadProfileNetworkExtended {
                faces,
                edges,
                params: mesh_model::quad_profile_network::ExtendedParams {
                    section,
                    shoulder_spacing: if outlet { vec![] } else { vec![0.5] },
                },
            },
        )
        .unwrap();
        let expected = evaluate_reference(&recipe).unwrap();
        let actual = executor
            .evaluate(&ctx, &recipe)
            .unwrap()
            .finish(&ctx)
            .unwrap();
        assert_eq!(actual.mesh(), &expected);
        validate(actual.mesh()).unwrap();
    }
}

#[test]
fn actual_adapter_oblique_station_profile_matches_reference() {
    for sign in [-1., 1.] {
        check_oblique_station_or_outlet(false, sign);
    }
}
#[test]
fn actual_adapter_boundary_outlet_matches_reference() {
    check_oblique_station_or_outlet(true, -1.);
}

fn circuit_fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
    let mut text = String::new();
    for y in -3..=3 {
        for x in -3..=3 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..6 {
        for x in 0..6 {
            let a = y * 7 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for face in mesh.faces.values_mut() {
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] / 8., p[1] / 8.]
            })
            .collect();
    }
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            !f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0].abs() <= 1. && p[1].abs() <= 1.
            })
        })
        .map(|(id, _)| *id)
        .collect();
    let edges = mesh
        .edges
        .iter()
        .filter(|(_, e)| {
            let [a, b] = e.vertices.map(|v| mesh.vertices[&v]);
            (a[0].abs() == 2. && a[0] == b[0] && a[1].abs() <= 2. && b[1].abs() <= 2.)
                || (a[1].abs() == 2. && a[1] == b[1] && a[0].abs() <= 2. && b[0].abs() <= 2.)
        })
        .map(|(id, _)| *id)
        .collect();
    (mesh, faces, edges)
}

fn circuit_controls(depth: f64) -> mesh_model::quad_profile_network::ExtendedParams {
    mesh_model::quad_profile_network::ExtendedParams {
        section: CurvedParams {
            refined: RefinedParams {
                profile: Params {
                    width: 0.25,
                    floor_width: 0.125,
                    depth,
                    support: vec![],
                    max_displacement: 0.5,
                    stations: vec![],
                    cap: Cap::Taper { length: 0.25 },
                },
                floor_collar: 0.03125,
                shoulder_collar: 0.0625,
                cap_pole: None,
            },
            wall_profile: vec![WallKnot {
                offset: 0.0625,
                depth: depth * 0.5,
            }],
            end_blend: EndBlend {
                row_spacing: vec![],
                tip_slope: 0.,
                body_slope: 0.,
                pole: 0.5,
            },
        },
        shoulder_spacing: vec![],
    }
}

#[test]
fn actual_adapter_closed_station_circuit_preserves_island_and_matches_reference() {
    use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
    let ctx = GpuContext::new().unwrap();
    eprintln!("closed circuit actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (source, faces, edges) = circuit_fixture();
    let mut params = circuit_controls(-0.125);
    params.shoulder_spacing = vec![0.5];
    let vertex = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [2., 0., 0.])
        .unwrap()
        .0;
    params
        .section
        .refined
        .profile
        .stations
        .push(mesh_model::quad_profile_network::Station {
            vertex,
            width: 0.3125,
            floor_width: 0.15625,
            depth: -0.1875,
        });
    let recipe = plan(
        &source,
        &Operation::QuadProfileNetworkExtended {
            faces: faces.clone(),
            edges,
            params,
        },
    )
    .unwrap();
    let expected = evaluate_reference(&recipe).unwrap();
    let actual = executor
        .evaluate(&ctx, &recipe)
        .unwrap()
        .finish(&ctx)
        .unwrap();
    assert_eq!(actual.mesh(), &expected);
    validate(actual.mesh()).unwrap();
    for (id, face) in source.faces.iter().filter(|(id, _)| !faces.contains(id)) {
        assert_eq!(actual.mesh().faces[id], *face);
    }
}
