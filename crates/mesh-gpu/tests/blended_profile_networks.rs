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
fn actual_adapter_blended_trees_and_directional_shell_match_reference() {
    use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
    let ctx = GpuContext::new().unwrap();
    eprintln!("blended tree actual adapter: {:?}", ctx.adapter_info());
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
                &Operation::QuadProfileNetworkBlended {
                    faces: faces.clone(),
                    edges: edges.clone(),
                    params: params(sign),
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
