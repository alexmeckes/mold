use mesh_model::{
    quad_profile_network::{Cap, CurvedParams, EndBlend, Params, RefinedParams, WallKnot},
    *,
};

fn fixture(graph: &[[[f32; 2]; 2]]) -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
    let mut text = String::new();
    for y in -6..=6 {
        for x in -6..=6 {
            text.push_str(&format!("v {x} {y} 0\n"));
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
                [p[0] / 16. + 0.5, p[1] / 16. + 0.5]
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
            .find(|(_, p)| **p == [q[0], q[1], 0.])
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
                p[0].abs() <= 5. && p[1].abs() <= 5.
            })
        })
        .map(|(id, _)| *id)
        .collect();
    for p in mesh.vertices.values_mut() {
        p[2] = p[0] * p[0] / 128.;
    }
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
fn actual_adapter_curved_surface_profiles_match_reference() {
    use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
    let ctx = GpuContext::new().unwrap();
    eprintln!("surface profile actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    for (oblique, graph) in [
        (false, vec![[[0., 0.], [1., 0.]]]),
        (
            false,
            vec![
                [[0., 0.], [1., 0.]],
                [[0., 0.], [-1., 0.]],
                [[0., 0.], [0., 1.]],
            ],
        ),
        (
            true,
            vec![
                [[0., 0.], [1., 0.]],
                [[0., 0.], [-1., 0.]],
                [[0., 0.], [0., 1.]],
            ],
        ),
    ] {
        let (mut source, original_faces, edges) = fixture(&graph);
        for p in source.vertices.values_mut() {
            p[0] = 2. * p[0] - if graph.len() == 1 { 1. } else { 0. };
            p[1] *= 2.;
        }
        let mut faces = original_faces;
        if oblique {
            let center = *source
                .vertices
                .iter()
                .find(|(_, p)| p[0] == 0. && p[1] == 0.)
                .unwrap()
                .0;
            source.vertices.insert(center, [0.125, 0.125, 0.]);
            for face in source.faces.values_mut() {
                face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            }
            faces = source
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
        }
        for p in source.vertices.values_mut() {
            p[2] = p[0] * p[0] / 128.;
        }
        assert!(source.vertices.values().any(|p| p[2] > 0.2));
        for sign in [-1., 1.] {
            let mut section = params(sign);
            {
                section.refined.profile.width = 0.5625;
                section.refined.profile.floor_width = 0.3125;
                section.refined.profile.depth = sign * 0.125;
                section.refined.profile.cap = Cap::Taper {
                    length: if graph.len() == 1 { 0.75 } else { 0.875 },
                };
                section.refined.floor_collar = if graph.len() == 1 { 0.0625 } else { 0.09375 };
                section.end_blend.pole = if graph.len() == 1 { 0.5 } else { 0.75 };
                section.refined.shoulder_collar = 0.25;
                section.wall_profile = vec![WallKnot {
                    offset: 0.125,
                    depth: sign * 0.09375,
                }];
            }
            if oblique {
                section.refined.profile.cap = Cap::Taper { length: 0.5 };
                section.end_blend.pole = 0.25;
                let vertex = *source
                    .vertices
                    .iter()
                    .find(|(_, p)| p[0] == 2. && p[1] == 0.)
                    .unwrap()
                    .0;
                section
                    .refined
                    .profile
                    .stations
                    .push(quad_profile_network::Station {
                        vertex,
                        width: 0.59375,
                        floor_width: 0.34375,
                        depth: sign * 0.09375,
                    });
            }
            let recipe = plan(
                &source,
                &Operation::SurfaceProfileNetwork {
                    faces: faces.clone(),
                    edges: edges.clone(),
                    params: Box::new(surface_profile_network::Params {
                        profile: quad_profile_network::ExtendedParams {
                            section,
                            shoulder_spacing: vec![0.5],
                        },
                        direction: [0., 0., 1.],
                        max_normal_angle_degrees: 45.,
                        max_source_deviation: 0.25,
                    }),
                },
            )
            .unwrap_or_else(|e| panic!("oblique={oblique} sign={sign}: {e}"));
            let expected = evaluate_reference(&recipe).unwrap();
            let actual = executor
                .evaluate(&ctx, &recipe)
                .unwrap()
                .finish(&ctx)
                .unwrap();
            assert_eq!(actual.mesh(), &expected);
            validate(actual.mesh()).unwrap();
            assert!(actual.mesh().faces.values().all(|f| f.vertices.len() == 4));
            // Retained source rims are geometrically exact, independent of the CPU oracle.
            for (id, face) in source.faces.iter().filter(|(id, _)| !faces.contains(id)) {
                assert_eq!(&actual.mesh().faces[id], face);
                for v in &face.vertices {
                    assert_eq!(actual.mesh().vertices[v], source.vertices[v]);
                }
            }
            assert!(
                actual
                    .mesh()
                    .vertices
                    .values()
                    .any(|p| sign * (p[2] as f64 - 0.0078125 * (p[0] as f64).powi(2)) > 0.08)
            );
        }
    }
}

#[test]
fn actual_adapter_curved_annulus_preserves_island() {
    use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
    let ctx = GpuContext::new().unwrap();
    eprintln!("surface circuit actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (source, _, _) = fixture(&[]);
    let faces: Vec<_> = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[0].abs() <= 3. && p[1].abs() <= 3.
            }) && !f.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[0].abs() <= 1. && p[1].abs() <= 1.
            })
        })
        .map(|(id, _)| *id)
        .collect();
    let edges = source
        .edges
        .iter()
        .filter(|(_, e)| {
            let [a, b] = e.vertices.map(|v| source.vertices[&v]);
            (a[0].abs() == 2. && a[0] == b[0] && a[1].abs() <= 2. && b[1].abs() <= 2.)
                || (a[1].abs() == 2. && a[1] == b[1] && a[0].abs() <= 2. && b[0].abs() <= 2.)
        })
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    for sign in [-1., 1.] {
        let mut section = params(sign);
        section.refined.profile.width = 0.25;
        section.refined.profile.depth = sign * 0.125;
        section.end_blend.pole = 0.5;
        section.refined.profile.floor_width = 0.125;
        section.refined.floor_collar = 0.0625;
        section.refined.profile.max_displacement = 0.5;
        section.wall_profile = vec![WallKnot {
            offset: 0.0625,
            depth: sign * 0.0625,
        }];
        let recipe = plan(
            &source,
            &Operation::SurfaceProfileNetwork {
                faces: faces.clone(),
                edges: edges.clone(),
                params: Box::new(surface_profile_network::Params {
                    profile: quad_profile_network::ExtendedParams {
                        section,
                        shoulder_spacing: vec![],
                    },
                    direction: [0., 0., 1.],
                    max_normal_angle_degrees: 45.,
                    max_source_deviation: 0.125,
                }),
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
        for (id, f) in source.faces.iter().filter(|(id, _)| !faces.contains(id)) {
            assert_eq!(&actual.mesh().faces[id], f);
            for v in &f.vertices {
                assert_eq!(actual.mesh().vertices[v], source.vertices[v]);
            }
        }
    }
}
