use mesh_model::{
    authored_surface_profiles::{
        self, Ending, EndingStyle, FinishedParams, InteriorFill, InteriorGuide, JunctionBlend,
        Node, Outlet, Params, Path, Section,
    },
    quad_profile_network::WallKnot,
    *,
};
fn source(curved: bool) -> (PolyMesh, Vec<FaceId>) {
    let mut text = String::new();
    for y in -4..=4 {
        for x in -4..=4 {
            text.push_str(&format!(
                "v {} {} {}\n",
                x * 2,
                y * 2,
                if curved { (x * x) as f64 / 32. } else { 0. }
            ));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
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
    let faces = mesh.faces.keys().copied().collect();
    (mesh, faces)
}
fn node(x: f64, y: f64, radius: f64) -> Node {
    Node {
        position: [x, y, 0.],
        radius,
        width: None,
        floor_width: None,
        depth: None,
    }
}
fn params() -> Params {
    Params {
        nodes: vec![node(-2.25, 0.375, 0.), node(2.25, 0.375, 0.)],
        paths: vec![Path {
            nodes: vec![0, 1],
            closed: false,
        }],
        section: Section {
            width: 0.625,
            floor_width: 0.375,
            depth: 0.25,
            wall_profile: vec![WallKnot {
                offset: 0.125,
                depth: 0.125,
            }],
            floor_collar: 0.125,
            shoulder_collar: 0.25,
            max_displacement: 0.5,
        },
        turn_segments: 2,
        direction: [0., 0., 1.],
        max_normal_angle_degrees: 30.,
        max_source_deviation: 0.25,
    }
}

fn finished(base: Params) -> FinishedParams {
    FinishedParams {
        base,
        interior: None,
        junction: None,
        endings: vec![],
        outlets: vec![],
    }
}
fn fine_source(curved: bool) -> (PolyMesh, Vec<FaceId>) {
    let mut text = String::new();
    for y in -8..=8 {
        for x in -8..=8 {
            text.push_str(&format!(
                "v {x} {y} {}\n",
                if curved { (x * x) as f64 / 128. } else { 0. }
            ));
        }
    }
    for y in 0..16 {
        for x in 0..16 {
            let a = y * 17 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 18, a + 17));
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
    let faces = mesh.faces.keys().copied().collect();
    (mesh, faces)
}

fn cycle_params() -> Params {
    let mut p = params();
    p.nodes = vec![
        node(-3.5, -4.5, 1.5),
        node(3.5, -4.5, 1.5),
        node(3.5, 4.5, 1.5),
        node(0., 3.5, 3.),
        node(-3.5, 4.5, 1.5),
        node(-3.5, 0., 0.),
        node(-5.5, 0., 0.),
    ];
    p.paths = vec![
        Path {
            nodes: (0..6).collect(),
            closed: true,
        },
        Path {
            nodes: vec![5, 6],
            closed: false,
        },
    ];
    p.section = Section {
        width: 0.875,
        floor_width: 0.5,
        depth: 0.5,
        wall_profile: vec![WallKnot {
            offset: 0.1875,
            depth: 0.25,
        }],
        floor_collar: 0.25,
        shoulder_collar: 0.25,
        max_displacement: 1.,
    };
    p.nodes[6].depth = Some(0.4375);
    p
}

#[test]
fn actual_adapter_authored_path_finishing_matches_complete_reference_mesh() {
    use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "authored path finishing actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (source, faces) = source(true);
    let mut cases = vec![("disabled", finished(params()))];
    for style in [EndingStyle::Rounded, EndingStyle::Tapered] {
        let mut p = finished(params());
        p.base.section.floor_collar = 0.1875;
        p.endings.push(Ending {
            node: 0,
            style: style.clone(),
            length: 1.5,
            tip_width: 0.625,
            depth_fraction: 0.5,
            segments: 2,
        });
        cases.push((
            if style == EndingStyle::Rounded {
                "rounded"
            } else {
                "tapered"
            },
            p,
        ));
    }
    let mut p = params();
    p.nodes = vec![node(-8., 2., 0.), node(2., 2., 0.)];
    p.section.width = 1.5;
    p.section.floor_width = 0.875;
    p.section.floor_collar = 0.25;
    p.section.shoulder_collar = 0.5;
    p.section.wall_profile[0].offset = 0.3125;
    let mut p = finished(p);
    p.outlets.push(Outlet {
        node: 0,
        tolerance: 1e-7,
    });
    cases.push(("outlet", p));
    let mut p = finished(cycle_params());
    p.interior = Some(InteriorFill {
        rows: 2,
        pole: [0., 0., 0.],
        guides: vec![],
    });
    cases.push(("interior", p.clone()));
    let (fine, fine_faces) = fine_source(true);
    let unguided = authored_surface_profiles::build_finished(&fine, &fine_faces, &p).unwrap();
    let station = unguided.topology.vertices[&unguided.vertex_roles["interior_station_0"][0]];
    let mut guided = p.clone();
    guided
        .interior
        .as_mut()
        .unwrap()
        .guides
        .push(InteriorGuide {
            boundary_station: 0,
            control: [
                f64::from(station[0]) * 0.5,
                f64::from(station[1]) * 0.5 + 0.125,
                0.,
            ],
        });
    cases.push(("guided_interior", guided));
    p.junction = Some(JunctionBlend {
        radius: 0.75,
        support_spacing: 0.5,
        pole_offset: [0., 0.],
        segments: 2,
    });
    p.base.section.floor_collar = 0.1875;
    p.base.nodes[6].position[0] = -8.;
    p.base.nodes[6].width = Some(1.75);
    p.base.nodes[6].floor_width = Some(0.875);
    p.base.nodes[6].depth = Some(0.4375);
    p.outlets.push(Outlet {
        node: 6,
        tolerance: 1e-7,
    });
    cases.push(("junction", p));
    for (name, params) in cases {
        let (source, faces) = if matches!(name, "interior" | "guided_interior" | "junction") {
            fine_source(true)
        } else {
            (source.clone(), faces.clone())
        };
        let plan = mesh_model::plan(
            &source,
            &Operation::SurfaceProfilePathsFinished {
                faces: faces.clone(),
                params: Box::new(params.clone()),
            },
        )
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        if name == "disabled" {
            let legacy = mesh_model::plan(
                &source,
                &Operation::SurfaceProfilePaths {
                    faces: faces.clone(),
                    params: Box::new(params.base.clone()),
                },
            )
            .unwrap();
            assert_eq!(
                plan, legacy,
                "disabled finishing must preserve complete legacy plan"
            );
        }
        match name {
            "rounded" | "tapered" => assert_eq!(plan.vertex_roles["ending_tips"].len(), 1),
            "interior" | "guided_interior" => {
                assert!(!plan.output_roles["interior_fill"].is_empty());
                assert_eq!(plan.vertex_roles["interior_poles"].len(), 1);
                assert!(!plan.vertex_roles["interior_rows"].is_empty());
                if name == "guided_interior" {
                    assert_ne!(plan.topology.vertices, unguided.topology.vertices);
                }
            }
            "junction" => {
                assert!(!plan.output_roles["junction_blend"].is_empty());
                assert_eq!(plan.vertex_roles["junction_support"].len(), 2);
                assert_eq!(plan.vertex_roles["junction_poles"].len(), 1);
            }
            _ => {}
        }
        let expected = evaluate_reference(&plan).unwrap();
        let actual = executor
            .evaluate(&ctx, &plan)
            .unwrap()
            .finish(&ctx)
            .unwrap();
        assert_eq!(
            actual.mesh(),
            &expected,
            "{name}: complete mesh and attributes"
        );
        validate(actual.mesh()).unwrap();
        assert!(
            actual.mesh().faces.values().all(|f| f.vertices.len() == 4
                && f.material == 7
                && f.shading == FaceShading::Smooth)
        );
        assert_eq!(
            actual.mesh().game_attributes.uv1.len(),
            actual.mesh().faces.len()
        );
        assert_eq!(
            actual.mesh().game_attributes.colors.len(),
            actual.mesh().faces.len()
        );
        if params.outlets.is_empty() {
            for (v, p) in &source.vertices {
                if p[0].abs() == 8. || p[1].abs() == 8. {
                    assert_eq!(actual.mesh().vertices[v], *p, "{name}: retained boundary");
                }
            }
        } else {
            assert!(!plan.edge_roles["outlet_mouth"].is_empty());
            assert_eq!(plan.vertex_roles["outlet_joins"].len(), 2);
            for v in &plan.vertex_roles["outlet_joins"] {
                assert_eq!(actual.mesh().vertices[v], source.vertices[v]);
            }
            for id in &plan.edge_roles["outlet_mouth"] {
                let edge = actual.mesh().edges[id].vertices;
                let owners = actual
                    .mesh()
                    .faces
                    .values()
                    .filter(|f| {
                        (0..f.vertices.len()).any(|i| {
                            let pair = [f.vertices[i], f.vertices[(i + 1) % f.vertices.len()]];
                            pair == edge || [pair[1], pair[0]] == edge
                        })
                    })
                    .count();
                assert_eq!(
                    owners, 1,
                    "{name}: mouth edge has one incident surface face"
                );
            }
            for (v, p) in &source.vertices {
                if (p[0].abs() == 8. || p[1].abs() == 8.) && actual.mesh().vertices.contains_key(v)
                {
                    assert_eq!(actual.mesh().vertices[v], *p, "{name}: surviving boundary");
                }
            }
        }
    }
}
