use mesh_model::{
    quad_profile_network::{self, Cap, Params, RefinedParams},
    *,
};
fn fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
    let mut text = String::new();
    for y in [-4.875, -3.875, -2.625, -1.625, -1.] {
        for x in [-1.5, -0.75, 0., 0.75, 1.5] {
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
    let ids: Vec<_> = [[0., -2.625, 0.], [0., -1.625, 0.]]
        .iter()
        .map(|q| *mesh.vertices.iter().find(|(_, p)| *p == q).unwrap().0)
        .collect();
    let edge = *mesh
        .edges
        .iter()
        .find(|(_, e)| ids.iter().all(|v| e.vertices.contains(v)))
        .unwrap()
        .0;
    let faces = mesh.faces.keys().copied().collect();
    (mesh, faces, vec![edge])
}
fn params() -> RefinedParams {
    RefinedParams {
        profile: Params {
            width: 0.3125,
            floor_width: 0.25,
            depth: 0.25,
            support: vec![],
            max_displacement: 0.3,
            stations: vec![],
            cap: Cap::Taper { length: 0.25 },
        },
        floor_collar: 0.0625,
        shoulder_collar: 0.03125,
        cap_pole: Some(0.5),
    }
}
#[test]
fn independent_collars_preserve_authored_rails_ramp_and_source_boundary() {
    let (mesh, faces, edges) = fixture();
    let p = quad_profile_network::build_refined(&mesh, &faces, &edges, &params()).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert!(out.faces.values().all(|f| f.vertices.len() == 4));
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        1
    );
    for role in ["floor_collar", "shoulder_collar"] {
        assert!(!p.output_roles[role].is_empty());
        assert!(!p.edge_roles[role].is_empty());
    }
    for q in [
        [0., -1.375, 0.],
        [-0.25, -1.625, 0.25],
        [0.25, -1.625, 0.25],
        [-0.3125, -1.625, 0.],
        [-0.34375, -1.625, 0.],
    ] {
        assert!(out.vertices.values().any(|v| *v == q), "missing {q:?}");
    }
    for v in &p.vertex_roles["floor_collar"] {
        let q = out.vertices[v];
        if q[1] > -1.625 {
            assert!((q[2] - (0.25 - (q[1] + 1.625))).abs() < 1e-7);
        }
        assert!(q[0].abs() <= 0.1875);
    }
    for (v, q) in &mesh.vertices {
        if q[0].abs() == 1.5 || q[1] == -4.875 || q[1] == -1. {
            assert_eq!(out.vertices[v], *q);
        }
    }
}
#[test]
fn cap_pole_control_moves_actual_valence_three_vertices() {
    let (mesh, faces, edges) = fixture();
    let mut a = params();
    a.cap_pole = Some(0.375);
    let p = quad_profile_network::build_refined(&mesh, &faces, &edges, &a).unwrap();
    a.cap_pole = Some(0.625);
    let q = quad_profile_network::build_refined(&mesh, &faces, &edges, &a).unwrap();
    let m = evaluate_reference(&p).unwrap();
    let n = evaluate_reference(&q).unwrap();
    validate(&m).unwrap();
    validate(&n).unwrap();
    assert_eq!(m.faces, n.faces);
    let moved: Vec<_> = m
        .vertices
        .iter()
        .filter(|(id, p)| n.vertices[id] != **p)
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(moved.len(), 4);
    assert_eq!(
        moved
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>(),
        p.vertex_roles["cap_poles"].iter().copied().collect()
    );
    for v in moved {
        assert_eq!(
            m.edges.values().filter(|e| e.vertices.contains(&v)).count(),
            3
        );
    }
    for role in ["profile_0", "profile_1", "boundary"] {
        assert_eq!(
            p.vertex_roles[role]
                .iter()
                .map(|v| m.vertices[v])
                .collect::<Vec<_>>(),
            q.vertex_roles[role]
                .iter()
                .map(|v| n.vertices[v])
                .collect::<Vec<_>>()
        );
    }
}
#[test]
fn invalid_controls_reject_without_changing_source() {
    let (mesh, faces, edges) = fixture();
    let before = mesh.clone();
    for value in [0., -0.125, f64::NAN, 0.25] {
        let mut p = params();
        p.floor_collar = value;
        assert!(quad_profile_network::build_refined(&mesh, &faces, &edges, &p).is_err());
    }
    let mut p = params();
    p.cap_pole = Some(0.9);
    assert!(quad_profile_network::build_refined(&mesh, &faces, &edges, &p).is_err());
    assert_eq!(mesh, before);
}

#[test]
fn collars_conform_at_true_boundary_mouth() {
    let (mesh, faces, _) = fixture();
    let endpoints: Vec<_> = [[0., -1.625, 0.], [0., -1., 0.]]
        .iter()
        .map(|p| *mesh.vertices.iter().find(|(_, q)| *q == p).unwrap().0)
        .collect();
    let edge = *mesh
        .edges
        .iter()
        .find(|(_, e)| endpoints.iter().all(|v| e.vertices.contains(v)))
        .unwrap()
        .0;
    let mut controls = params();
    controls.profile.width = 0.125;
    controls.profile.floor_width = 0.0625;
    controls.floor_collar = 0.015625;
    controls.shoulder_collar = 0.015625;
    controls.profile.cap = Cap::Square;
    controls.cap_pole = None;
    let p = quad_profile_network::build_refined(&mesh, &faces, &[edge], &controls).unwrap();
    let out = evaluate_reference(&p).unwrap();
    validate(&out).unwrap();
    assert!(!p.edge_roles["mouths"].is_empty());
    assert!(!out.vertices.contains_key(&endpoints[1]));
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        1
    );
}

#[test]
fn structured_collars_join_at_branch_without_moving_the_authored_section() {
    let mut text = String::new();
    for y in -3..=3 {
        for x in -3..=3 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for j in 0..6 {
        for i in 0..6 {
            let a = j * 7 + i + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
        }
    }
    let mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let center = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 0.])
        .unwrap()
        .0;
    let edges: Vec<_> = mesh
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&center))
        .take(3)
        .map(|(id, _)| *id)
        .collect();
    let mut p = params();
    p.profile.width = 0.125;
    p.profile.floor_width = 0.0625;
    p.profile.depth = -0.0625;
    p.profile.cap = Cap::Square;
    p.cap_pole = None;
    p.floor_collar = 0.015625;
    p.shoulder_collar = 0.03125;
    let result = quad_profile_network::build_refined(
        &mesh,
        &mesh.faces.keys().copied().collect::<Vec<_>>(),
        &edges,
        &p,
    )
    .unwrap();
    let out = evaluate_reference(&result).unwrap();
    validate(&out).unwrap();
    assert_eq!(result.vertex_roles["junctions"].len(), 1);
    assert!(!result.output_roles["shoulder_transition"].is_empty());
    for id in &result.output_roles["floor"] {
        assert!(
            out.faces[id]
                .vertices
                .iter()
                .all(|v| out.vertices[v][2] == -0.0625)
        );
    }
    for v in &result.vertex_roles["profile_1"] {
        assert_eq!(
            out.edges
                .values()
                .filter(|e| e.vertices.contains(v))
                .count(),
            4,
            "outer rail must remain a regular quad collar"
        );
    }
}

#[test]
fn rotated_negative_depth_station_preserves_each_affine_cap_ramp() {
    let (mut mesh, faces, edges) = fixture();
    for point in mesh.vertices.values_mut() {
        *point = [-point[1], point[0], point[2]];
    }
    let station = mesh.edges[&edges[0]].vertices[0];
    let mut controls = params();
    controls.profile.depth = -0.25;
    controls
        .profile
        .stations
        .push(quad_profile_network::Station {
            vertex: station,
            width: 0.28125,
            floor_width: 0.21875,
            depth: -0.125,
        });
    let result = quad_profile_network::build_refined(&mesh, &faces, &edges, &controls).unwrap();
    let out = evaluate_reference(&result).unwrap();
    validate(&out).unwrap();
    for id in &result.output_roles["tapers"] {
        for vertex in &out.faces[id].vertices {
            let p = out.vertices[vertex];
            let source_y = -p[0];
            let cap_y = if source_y >= -1.625 { -1.625 } else { -2.625 };
            let leaf = *mesh
                .vertices
                .iter()
                .find(|(_, q)| q[0] == -cap_y && q[1] == 0.)
                .unwrap()
                .0;
            let depth = if leaf == station { -0.125 } else { -0.25 };
            let expected = depth * (1. - (source_y - cap_y).abs() / 0.25);
            assert!((p[2] - expected).abs() < 1e-7, "{p:?} expected {expected}");
        }
    }
}
