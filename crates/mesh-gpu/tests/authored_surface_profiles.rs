use mesh_model::{
    authored_surface_profiles::{Node, Params, Path, Section},
    quad_profile_network::WallKnot,
    *,
};

#[test]
fn actual_adapter_authored_path_profiles_match_complete_reference_mesh() {
    use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
    let ctx = GpuContext::new().unwrap();
    eprintln!("authored path actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let mut text = String::new();
    for y in -2..=2 {
        for x in -2..=2 {
            text.push_str(&format!(
                "v {} {} {}\n",
                x * 2,
                y * 2,
                f64::from(x * x) / 32.
            ));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut source = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (id, face) in &mut source.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = source.vertices[v];
                [p[0] / 8. + 0.5, p[1] / 8. + 0.5]
            })
            .collect();
        source
            .game_attributes
            .uv1
            .insert(*id, face.corner_uvs.clone());
        source.game_attributes.colors.insert(
            *id,
            face.corner_uvs
                .iter()
                .map(|uv| [uv[0], uv[1], 0.25, 1.])
                .collect(),
        );
    }
    let boundary = source
        .vertices
        .iter()
        .filter(|(_, p)| p[0].abs() == 4. || p[1].abs() == 4.)
        .map(|(id, p)| (*id, *p))
        .collect::<Vec<_>>();
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    for sign in [-1., 1.] {
        let params = Params {
            nodes: vec![
                Node {
                    position: [-1.25, 0.375, 100.],
                    radius: 0.,
                    width: None,
                    floor_width: None,
                    depth: None,
                },
                Node {
                    position: [1.25, 0.375, -100.],
                    radius: 0.,
                    width: Some(0.75),
                    floor_width: Some(0.4375),
                    depth: Some(sign * 0.1875),
                },
            ],
            paths: vec![Path {
                nodes: vec![0, 1],
                closed: false,
            }],
            section: Section {
                width: 0.625,
                floor_width: 0.375,
                depth: sign * 0.25,
                wall_profile: vec![WallKnot {
                    offset: 0.125,
                    depth: sign * 0.125,
                }],
                floor_collar: 0.125,
                shoulder_collar: 0.25,
                max_displacement: 0.5,
            },
            turn_segments: 2,
            direction: [0., 0., 1.],
            max_normal_angle_degrees: 45.,
            max_source_deviation: 0.125,
        };
        let plan = plan(
            &source,
            &Operation::SurfaceProfilePaths {
                faces: faces.clone(),
                params: Box::new(params),
            },
        )
        .unwrap();
        let expected = evaluate_reference(&plan).unwrap();
        let actual = executor
            .evaluate(&ctx, &plan)
            .unwrap()
            .finish(&ctx)
            .unwrap();
        assert_eq!(actual.mesh(), &expected);
        validate(actual.mesh()).unwrap();
        assert!(actual.mesh().faces.values().all(|f| f.vertices.len() == 4));
        assert!(
            actual
                .mesh()
                .faces
                .values()
                .all(|f| f.material == 7 && f.shading == FaceShading::Smooth)
        );
        assert_eq!(
            actual.mesh().game_attributes.uv1.len(),
            actual.mesh().faces.len()
        );
        assert_eq!(
            actual.mesh().game_attributes.colors.len(),
            actual.mesh().faces.len()
        );
        for (id, p) in &boundary {
            assert_eq!(actual.mesh().vertices[id], *p);
        }
    }
}
