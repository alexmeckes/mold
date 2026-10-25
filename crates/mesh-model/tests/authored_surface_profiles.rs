use mesh_model::{
    authored_surface_profiles::{self, Node, Params, Path, Section},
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
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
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
#[test]
fn off_graph_path_constructs_quads_and_preserves_disk_boundary() {
    let (source, faces) = source(true);
    let p = params();
    let plan = authored_surface_profiles::build(&source, &faces, &p).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    assert!(out.faces.values().all(|f| f.vertices.len() == 4));
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        1
    );
    for (v, pos) in &source.vertices {
        if pos[0].abs() == 8. || pos[1].abs() == 8. {
            assert_eq!(out.vertices[v], *pos);
        }
    }
    assert_eq!(plan.vertex_roles["path_samples"].len(), 2);
    for v in &plan.vertex_roles["path_samples"] {
        assert!((out.vertices[v][1] - 0.375).abs() < 1e-7);
        assert!(out.vertices[v][2] > 0.1);
    }
}
#[test]
fn concave_rounded_cycle_branch_has_one_shared_centerline() {
    let (source, faces) = fine_source(false);
    let p = cycle_params();
    let plan = authored_surface_profiles::build(&source, &faces, &p).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    assert_eq!(plan.vertex_roles["junctions"].len(), 1);
    let j = plan.vertex_roles["junctions"][0];
    let edges = &plan.edge_roles["centerline"];
    assert_eq!(
        edges
            .iter()
            .filter(|e| out.edges[e].vertices.contains(&j))
            .count(),
        3
    );
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        1
    );
    let turns = &plan.vertex_roles["turns"];
    assert_eq!(turns.len(), 15);
    let run = 3.5_f64.hypot(1.);
    let tangent = 1.5 * (run + 1.) / 3.5;
    let circles = [
        ([-2., -3.], 1.5),
        ([2., -3.], 1.5),
        ([2., 4.5 - tangent], 1.5),
        ([-2., 4.5 - tangent], 1.5),
        ([0., 3.5 + 3. * run / 3.5], 3.),
    ];
    for v in turns {
        let q = out.vertices[v];
        assert!(circles.iter().any(|(c, r)| {
            ((f64::from(q[0]) - c[0]).hypot(f64::from(q[1]) - c[1]) - r).abs() < 5e-7
        }));
    }
    assert!(out.faces.len() < 1024, "{}", out.faces.len());
}

#[test]
fn rounded_station_controls_and_rotated_projection_follow_authored_circle() {
    let (source, faces) = fine_source(true);
    for sign in [-1., 1.] {
        let mut p = params();
        p.section.floor_collar = 0.1875;
        p.section.depth *= sign;
        p.section.wall_profile[0].depth *= sign;
        p.nodes = vec![node(-3., -2., 0.), node(1., -2., 1.5), node(1., 3., 0.)];
        p.nodes[1].width = Some(0.75);
        p.nodes[1].floor_width = Some(0.5);
        p.nodes[1].depth = Some(sign * 0.1875);
        p.paths[0].nodes = vec![0, 1, 2];
        let baseline = authored_surface_profiles::build(&source, &faces, &p).unwrap();
        let first = baseline.topology.vertices[&baseline.vertex_roles["path_samples"][0]];
        let normal_length = (1. + (6_f64 / 128.).powi(2)).sqrt();
        assert!((f64::from(first[2]) - (9. / 128. + sign * 0.25 / normal_length)).abs() < 3e-7);
        let mut rotated = source.clone();
        for q in rotated.vertices.values_mut() {
            *q = [q[2], q[0], q[1]];
        }
        for n in &mut p.nodes {
            n.position = [n.position[2], n.position[0], n.position[1]];
        }
        p.direction = [1., 0., 0.];
        let changed = authored_surface_profiles::build(&rotated, &faces, &p).unwrap();
        assert_eq!(
            baseline.vertex_roles["path_samples"],
            changed.vertex_roles["path_samples"]
        );
        for v in &baseline.vertex_roles["path_samples"] {
            let a = baseline.topology.vertices[v];
            let b = changed.topology.vertices[v];
            for (actual, expected) in b.iter().zip([a[2], a[0], a[1]]) {
                assert!((*actual - expected).abs() < 1e-6);
            }
        }
    }
}

#[test]
fn source_diagonal_preserves_non_affine_corner_fields() {
    let (mut source, faces) = source(false);
    for (id, f) in &mut source.faces {
        f.quad_diagonal = Some(QuadDiagonal::OneThree);
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let q = source.vertices[v];
                [0.5 + q[0] * q[1] / 512., 0.25]
            })
            .collect();
        source.game_attributes.uv1.insert(*id, f.corner_uvs.clone());
        source.game_attributes.colors.insert(
            *id,
            f.corner_uvs
                .iter()
                .map(|q| [q[0], q[1], 0.25, 1.])
                .collect(),
        );
    }
    let plan = authored_surface_profiles::build(&source, &faces, &params()).unwrap();
    let mut witnesses = 0;
    for id in &plan.output_roles["faces"] {
        let face = &plan.topology.faces[id];
        for (i, v) in face.vertices.iter().enumerate() {
            if source.vertices.contains_key(v) {
                continue;
            }
            let q = plan.topology.vertices[v];
            let (x, y) = (f64::from(q[0]), f64::from(q[1]));
            let (a, b) = (2. * (x / 2.).floor(), 2. * (y / 2.).floor());
            let (dx, dy) = ((x - a) / 2., (y - b) / 2.);
            let expected = (0.5
                + (a * b + 2. * dx * b + 2. * dy * a + 4. * (dx + dy - 1.).max(0.)) / 512.)
                as f32;
            assert!((face.corner_uvs[i][0] - expected).abs() < 2e-7);
            assert!((plan.topology.game_attributes.uv1[id][i][0] - expected).abs() < 2e-7);
            assert!((plan.topology.game_attributes.colors[id][i][0] - expected).abs() < 2e-7);
            if dx > 0.01 && dy > 0.01 {
                witnesses += 1;
            }
        }
    }
    assert!(witnesses > 0);
}

#[test]
fn malformed_paths_and_geometric_bounds_reject_without_mutation() {
    let (source, faces) = source(true);
    let before = source.clone();
    let p = params();
    let mut cases = Vec::new();
    let mut bad = p.clone();
    bad.paths[0].nodes = vec![0, 99];
    cases.push(bad);
    let mut bad = p.clone();
    bad.nodes.push(node(0., 2., 0.));
    cases.push(bad);
    let mut bad = p.clone();
    bad.paths[0].nodes = vec![0, 1, 0];
    cases.push(bad);
    let mut bad = p.clone();
    bad.nodes[0].radius = 1.;
    cases.push(bad);
    let mut bad = p.clone();
    bad.max_source_deviation = 1e-9;
    cases.push(bad);
    let mut bad = p.clone();
    bad.nodes = vec![node(-3., -2., 0.), node(1., -2., 20.), node(1., 3., 0.)];
    bad.paths[0].nodes = vec![0, 1, 2];
    cases.push(bad);
    let mut bad = p.clone();
    bad.section.depth = 2.;
    bad.nodes.iter_mut().for_each(|n| n.depth = Some(0.125));
    cases.push(bad);
    for bad in cases {
        assert!(
            authored_surface_profiles::build(&source, &faces, &bad).is_err(),
            "accepted {bad:?}"
        );
        assert_eq!(source, before);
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
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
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
fn curved_cycle_supports_corner_radius_path_and_section_edits() {
    let (source, faces) = fine_source(true);
    let mut p = cycle_params();
    p.nodes[3].width = Some(0.9375);
    p.nodes[3].floor_width = Some(0.5625);
    p.nodes[3].depth = Some(0.4375);
    let baseline = authored_surface_profiles::build(&source, &faces, &p).unwrap();
    p.nodes[3].radius = 3.125;
    p.nodes[3].position[1] = 3.375;
    p.nodes[3].width = Some(1.);
    p.nodes[3].floor_width = Some(0.625);
    p.nodes[3].depth = Some(0.375);
    let mut bent = source.clone();
    for q in bent.vertices.values_mut() {
        q[2] = q[0] * q[0] * 9. / 1024.;
    }
    let changed = authored_surface_profiles::build(&bent, &faces, &p).unwrap();
    assert_ne!(baseline.topology.vertices, changed.topology.vertices);
    assert_eq!(
        baseline.vertex_roles["path_samples"].len(),
        changed.vertex_roles["path_samples"].len()
    );
    assert_eq!(changed.vertex_roles["junctions"].len(), 1);
    assert!(changed.topology.faces.len() < 1024);
}

#[test]
fn upper_world_space_negative_profile_retains_source_and_station_controls() {
    let (mut source, _) = fine_source(false);
    for q in source.vertices.values_mut() {
        q[1] += 8.;
        q[2] = q[0] * q[0] / 128.;
    }
    let faces = source
        .faces
        .iter()
        .filter(|(_, f)| f.vertices.iter().all(|v| source.vertices[v][1] >= 8.))
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    let mut p = params();
    p.nodes = vec![node(-5.5, 12.375, 0.), node(3.5, 12.375, 0.)];
    p.paths = vec![Path {
        nodes: vec![0, 1],
        closed: false,
    }];
    p.section = Section {
        width: 0.875,
        floor_width: 0.5,
        depth: -0.5,
        wall_profile: vec![WallKnot {
            offset: 0.1875,
            depth: -0.25,
        }],
        floor_collar: 0.25,
        shoulder_collar: 0.25,
        max_displacement: 1.,
    };
    p.nodes[1].width = Some(0.9375);
    p.nodes[1].floor_width = Some(0.5625);
    p.nodes[1].depth = Some(-0.4375);
    for curvature in [1. / 128., 9. / 1024.] {
        for q in source.vertices.values_mut() {
            q[2] = q[0] * q[0] * curvature;
        }
        let plan = authored_surface_profiles::build(&source, &faces, &p).unwrap();
        let out = evaluate_reference(&plan).unwrap();
        assert!(!plan.output_roles["floor"].is_empty());
        for (id, face) in &source.faces {
            if !faces.contains(id) {
                assert_eq!(&out.faces[id], face);
                for v in &face.vertices {
                    assert_eq!(out.vertices[v], source.vertices[v]);
                }
            }
        }
    }
}
