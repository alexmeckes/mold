use mesh_model::{quad_profile_network::*, *};

fn fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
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
    for (id, face) in &mut mesh.faces {
        face.material = 7;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] / 8., p[1] / 8.]
            })
            .collect();
        mesh.game_attributes
            .uv1
            .insert(*id, face.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            *id,
            face.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0] / 8. + 0.5, p[1] / 8. + 0.5, 0.25, 1.]
                })
                .collect(),
        );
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

fn controls(depth: f64) -> ExtendedParams {
    ExtendedParams {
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
fn closed_profile_preserves_island_and_both_source_rims() {
    let (source, faces, edges) = fixture();
    assert_eq!(faces.len(), 32);
    assert_eq!(edges.len(), 16);
    for depth in [-0.125, 0.125] {
        let p = controls(depth);
        let built = build_extended(&source, &faces, &edges, &p).unwrap();
        let mesh = evaluate_reference(&built).unwrap();
        validate(&mesh).unwrap();
        assert!(mesh.faces.values().all(|f| f.vertices.len() == 4));
        assert!(built.output_roles["caps"].is_empty());
        assert!(built.vertex_roles["turns"].is_empty());
        for side in ["inner", "outer"] {
            assert_eq!(
                built.edge_roles[&format!("{side}.shoulder_row_0")],
                built.edge_roles[&format!("{side}.shoulder_collar")]
            );
        }
        assert!(built.output_roles["floor"].len() >= 32);
        for (id, face) in source.faces.iter().filter(|(id, _)| !faces.contains(id)) {
            assert_eq!(mesh.faces[id], *face);
            assert_eq!(mesh.game_attributes.uv1[id], source.game_attributes.uv1[id]);
            assert_eq!(
                mesh.game_attributes.colors[id],
                source.game_attributes.colors[id]
            );
            for v in &face.vertices {
                assert_eq!(mesh.vertices[v], source.vertices[v]);
            }
        }
        for (id, position) in &source.vertices {
            if position[0].abs() == 3. || position[1].abs() == 3. {
                assert_eq!(mesh.vertices[id], *position);
            }
        }
        for v in &built.vertex_roles["profile_0"] {
            assert_eq!(mesh.vertices[v][2], depth as f32);
        }
        for (name, width, height) in [
            ("profile_0", 0.125, depth),
            ("profile_1", 0.1875, depth * 0.5),
            ("profile_2", 0.25, 0.),
        ] {
            for vertex in &built.vertex_roles[name] {
                let position = mesh.vertices[vertex];
                let radius = position[0].abs().max(position[1].abs());
                assert!(((f64::from(radius) - 2.).abs() - width).abs() < 1e-7);
                assert_eq!(position[2], height as f32);
            }
        }
        for id in &built.output_roles["faces"] {
            let face = &mesh.faces[id];
            assert_eq!(face.material, 7);
            for (i, vertex) in face.vertices.iter().enumerate() {
                let position = mesh.vertices[vertex];
                for (k, coordinate) in position.iter().enumerate().take(2) {
                    assert!((face.corner_uvs[i][k] - coordinate / 8.).abs() < 1e-6);
                    assert_eq!(mesh.game_attributes.uv1[id][i][k], face.corner_uvs[i][k]);
                    assert!(
                        (mesh.game_attributes.colors[id][i][k] - (coordinate / 8. + 0.5)).abs()
                            < 1e-6
                    );
                }
            }
        }
        let shell = plan(
            &mesh,
            &Operation::DirectionalQuadShell {
                faces: mesh.faces.keys().copied().collect(),
                params: directional_quad_shell::DirectionalQuadShellParams {
                    thickness: 0.0625,
                    placement: variable_shell::ShellPlacement::Centered,
                    direction: [0., 0., 1.],
                },
            },
        )
        .unwrap();
        validate(&evaluate_reference(&shell).unwrap()).unwrap();
    }
}

#[test]
fn closed_profile_support_rows_and_station_depths_are_authored() {
    let (source, faces, edges) = fixture();
    let mut p = controls(-0.125);
    p.shoulder_spacing = vec![0.5];
    let vertex = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [2., 0., 0.])
        .unwrap()
        .0;
    p.section.refined.profile.stations.push(Station {
        vertex,
        width: 0.3125,
        floor_width: 0.15625,
        depth: -0.1875,
    });
    let built = build_extended(&source, &faces, &edges, &p).unwrap();
    let mesh = evaluate_reference(&built).unwrap();
    validate(&mesh).unwrap();
    assert!(built.vertex_roles["shoulder_row_0"].len() >= 32);
    assert!(
        built.vertex_roles["profile_0"]
            .iter()
            .any(|v| mesh.vertices[v][2] == -0.1875)
    );
    p.section.refined.profile.stations[0].depth = 0.125;
    assert!(build_extended(&source, &faces, &edges, &p).is_err());
    assert!(
        build_extended(
            &source,
            &source.faces.keys().copied().collect::<Vec<_>>(),
            &edges,
            &controls(0.125)
        )
        .is_err()
    );
    assert!(build_extended(&source, &faces, &edges[..edges.len() - 1], &controls(0.125)).is_err());
}

#[test]
fn circuit_uses_source_plane_and_rejects_unbounded_controls() {
    let (mut source, faces, edges) = fixture();
    for position in source.vertices.values_mut() {
        *position = [0., position[0], position[1]];
    }
    let p = controls(0.125);
    let built = build_extended(&source, &faces, &edges, &p).unwrap();
    let mesh = evaluate_reference(&built).unwrap();
    validate(&mesh).unwrap();
    for vertex in &built.vertex_roles["profile_0"] {
        assert_eq!(mesh.vertices[vertex][0], 0.125);
    }
    for maximum in [f64::NAN, f64::INFINITY, 0., 0.01] {
        let mut bad = p.clone();
        bad.section.refined.profile.max_displacement = maximum;
        assert!(build_extended(&source, &faces, &edges, &bad).is_err());
    }
    for spacing in [vec![0.], vec![1.], vec![0.5, 0.5], vec![f64::NAN]] {
        let mut bad = p.clone();
        bad.shoulder_spacing = spacing;
        assert!(build_extended(&source, &faces, &edges, &bad).is_err());
    }
    let mut duplicate = edges.clone();
    duplicate.push(edges[0]);
    assert!(build_extended(&source, &faces, &duplicate, &p).is_err());
    source.game_attributes.uv1.remove(&faces[0]);
    assert!(build_extended(&source, &faces, &edges, &p).is_err());
}
