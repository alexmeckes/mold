use mesh_model::*;
fn strip(n: usize, curved: bool, outside: bool) -> (PolyMesh, Vec<FaceId>) {
    let mut obj = String::new();
    for y in 0..2 {
        for x in 0..=n + usize::from(outside) {
            let z = if curved {
                0.015 * (x as f32).powi(2)
            } else {
                0.
            };
            obj += &format!("v {x} {y} {z}\n");
        }
    }
    let width = n + 1 + usize::from(outside);
    for x in 0..n + usize::from(outside) {
        let a = x + 1;
        obj += &format!("f {a} {} {} {}\n", a + 1, a + width + 1, a + width);
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, face) in &mut mesh.faces {
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = face
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] / 20., p[1]]
            })
            .collect();
        mesh.game_attributes.uv1.insert(id, face.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|p| [p[0], p[1], 0.25, 1.])
                .collect(),
        );
    }
    let faces = mesh.faces.keys().copied().take(n).collect();
    (mesh, faces)
}
fn controls(curved: bool) -> solved_quad_strip_insert::Params {
    solved_quad_strip_insert::Params {
        start_anchor: [1., 0., if curved { 0.015 } else { 0. }],
        end_anchor: [3., 1., if curved { 0.135 } else { 0. }],
        anchor_tolerance: 0.00001,
        max_distance: 0.1,
    }
}
#[test]
fn generated_four_face_strip_has_independent_harmonic_targets_and_fixed_outside() {
    for curved in [false, true] {
        let (source, faces) = strip(4, curved, true);
        let plan = solved_quad_strip_insert::build(&source, &faces, &controls(curved)).unwrap();
        let mesh = evaluate_reference(&plan).unwrap();
        assert_eq!(mesh.faces.len(), 9);
        assert_eq!(plan.output_roles["core"].len(), 6);
        assert_eq!(plan.output_roles["transition_start"].len(), 1);
        assert_eq!(plan.output_roles["transition_end"].len(), 1);
        assert_eq!(plan.edge_roles["row"].len(), 5);
        for (v, p) in &source.vertices {
            assert_eq!(mesh.vertices[v], *p);
        }
        let outside = *source.faces.keys().last().unwrap();
        assert_eq!(mesh.faces[&outside], source.faces[&outside]);
        assert_eq!(
            mesh.game_attributes.uv1[&outside],
            source.game_attributes.uv1[&outside]
        );
        assert_eq!(
            mesh.game_attributes.colors[&outside],
            source.game_attributes.colors[&outside]
        );
        for id in &plan.output_roles["patch"] {
            let f = &mesh.faces[id];
            assert_eq!(f.vertices.len(), 4);
            assert_eq!(f.material, 7);
            assert_eq!(f.shading, FaceShading::Smooth);
            assert!(mesh.game_attributes.uv1.contains_key(id));
            assert!(mesh.game_attributes.colors.contains_key(id));
        }
        if !curved {
            for (v, x) in
                plan.vertex_roles["row"][1..5]
                    .iter()
                    .zip([6. / 7., 11. / 7., 17. / 7., 22. / 7.])
            {
                let p = mesh.vertices[v];
                assert!((f64::from(p[0]) - x).abs() < 2e-7);
                assert_eq!(p[1], 0.5);
                assert_eq!(p[2], 0.);
            }
        }
    }
}
fn spacing(source: &PolyMesh, row: &[VertexId]) -> profile_quad_row::Params {
    let offrow = |v| {
        let target = source
            .edges
            .values()
            .find_map(|e| {
                e.vertices
                    .contains(&v)
                    .then(|| e.vertices.iter().copied().find(|u| !row.contains(u)))
                    .flatten()
            })
            .unwrap();
        source.vertices[&target]
    };
    profile_quad_row::Params {
        cyclic: None,
        start_anchor: Some(source.vertices[&row[0]]),
        anchor_tolerance: 0.00001,
        pin_anchors: vec![source.vertices[&row[2]]],
        rails: row[1..row.len() - 1]
            .iter()
            .filter(|v| **v != row[2])
            .map(|v| profile_quad_row::Rail {
                vertex_anchor: source.vertices[v],
                toward_anchor: offrow(*v),
            })
            .collect(),
        profile: vec![
            profile_quad_row::Sample {
                at: 0.,
                distance: 0.01,
            },
            profile_quad_row::Sample {
                at: 0.4,
                distance: 0.035,
            },
            profile_quad_row::Sample {
                at: 1.,
                distance: 0.02,
            },
        ],
        taper_length: 1.2,
        max_distance: 0.1,
    }
}
#[test]
fn profiled_physical_advances_taper_at_internal_pin_and_preserve_topology_fields() {
    let (source, faces) = strip(4, true, true);
    let plan = solved_quad_strip_insert::build(&source, &faces, &controls(true)).unwrap();
    let source = evaluate_reference(&plan).unwrap();
    let row = &plan.vertex_roles["row"];
    let p = spacing(&source, row);
    let out = profile_quad_row::build(&source, &plan.edge_roles["row"], &p).unwrap();
    let mesh = evaluate_reference(&out).unwrap();
    assert_eq!(source.faces, mesh.faces);
    assert_eq!(source.edges, mesh.edges);
    assert_eq!(source.game_attributes, mesh.game_attributes);
    assert_eq!(out.vertex_roles["pinned"], vec![row[0], row[2], row[5]]);
    assert_eq!(out.vertex_roles["moved"].len(), 3);
    for (v, point) in &source.vertices {
        if !out.vertex_roles["moved"].contains(v) {
            assert_eq!(mesh.vertices[v], *point);
        }
    }

    let mut arc = vec![0.];
    for pair in row.windows(2) {
        let a = source.vertices[&pair[0]];
        let b = source.vertices[&pair[1]];
        arc.push(
            arc.last().unwrap()
                + (0..3)
                    .map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2))
                    .sum::<f64>()
                    .sqrt(),
        );
    }
    for (i, v) in row.iter().enumerate() {
        if [0, 2, 5].contains(&i) {
            assert_eq!(mesh.vertices[v], source.vertices[v]);
            continue;
        }
        let t = arc[i] / arc[5];
        let samples = p
            .profile
            .windows(2)
            .find(|s| f64::from(s[0].at) <= t && t <= f64::from(s[1].at))
            .unwrap();
        let f =
            (t - f64::from(samples[0].at)) / (f64::from(samples[1].at) - f64::from(samples[0].at));
        let nearest = [0, 2, 5]
            .iter()
            .map(|j| (arc[i] - arc[*j]).abs())
            .fold(f64::INFINITY, f64::min);
        let distance = (f64::from(samples[0].distance) * (1. - f)
            + f64::from(samples[1].distance) * f)
            * (nearest / f64::from(p.taper_length)).min(1.);
        let old = source.vertices[v];
        let new = mesh.vertices[v];
        let motion = (0..3)
            .map(|k| (f64::from(new[k]) - f64::from(old[k])).powi(2))
            .sum::<f64>()
            .sqrt();
        assert!((motion - distance).abs() < 1e-7, "{motion} vs {distance}");
        let rail = p.rails.iter().find(|r| r.vertex_anchor == old).unwrap();
        let delta = std::array::from_fn::<_, 3, _>(|k| {
            f64::from(rail.toward_anchor[k]) - f64::from(old[k])
        });
        let length = delta.iter().map(|x| x * x).sum::<f64>().sqrt();
        for k in 0..3 {
            let expected = f64::from(old[k]) + delta[k] / length * distance;
            assert!((f64::from(new[k]) - expected).abs() < 1e-7);
        }
    }
}
#[test]
fn malformed_paths_profiles_rails_and_protected_strip_edges_reject() {
    let (mut source, faces) = strip(4, false, false);
    let mut p = controls(false);
    p.end_anchor = [4., 1., 0.];
    assert!(solved_quad_strip_insert::build(&source, &faces, &p).is_err());
    p = controls(false);
    let edge = *source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| source.vertices[v][0] == 2.))
        .unwrap()
        .0;
    source.edges.get_mut(&edge).unwrap().seam = true;
    assert!(solved_quad_strip_insert::build(&source, &faces, &p).is_err());
    source.edges.get_mut(&edge).unwrap().seam = false;
    let plan = solved_quad_strip_insert::build(&source, &faces, &p).unwrap();
    let source = evaluate_reference(&plan).unwrap();
    let mut p = spacing(&source, &plan.vertex_roles["row"]);
    p.profile[1].at = 0.;
    assert!(profile_quad_row::build(&source, &plan.edge_roles["row"], &p).is_err());
    p = spacing(&source, &plan.vertex_roles["row"]);
    p.rails.pop();
    assert!(profile_quad_row::build(&source, &plan.edge_roles["row"], &p).is_err());
    p = spacing(&source, &plan.vertex_roles["row"]);
    p.profile.iter_mut().for_each(|s| s.distance = 1e3);
    assert!(profile_quad_row::build(&source, &plan.edge_roles["row"], &p).is_err());
}

#[test]
fn bounded_lengths_and_unrepresentable_targets_are_checked() {
    for n in [3, 16] {
        let (source, faces) = strip(n, false, false);
        let mut p = controls(false);
        p.end_anchor = [(n - 1) as f32, 1., 0.];
        let plan = solved_quad_strip_insert::build(&source, &faces, &p).unwrap();
        assert_eq!(plan.output_roles["patch"].len(), 2 * n);
        assert_eq!(plan.vertex_roles["row"].len(), n + 2);
        assert_eq!(plan.edge_roles["row"].len(), n + 1);
    }
    let (mut source, faces) = strip(4, false, false);
    for p in source.vertices.values_mut() {
        p[0] += 100000.;
    }
    let mut p = controls(false);
    p.start_anchor[0] += 100000.;
    p.end_anchor[0] += 100000.;
    assert!(
        solved_quad_strip_insert::build(&source, &faces, &p)
            .unwrap_err()
            .to_string()
            .contains("placement bound")
    );
}
#[test]
fn profiled_row_rejects_ideal_inversion_and_feature_unrepresentable_advances() {
    let sheet = |shear: f32, translation: f32| {
        let mut text = String::new();
        for y in 0..3 {
            for x in 0..4 {
                let x = x as f32 + if y == 2 { shear } else { 0. };
                text += &format!("v {x} {} 0\n", y as f32 + translation);
            }
        }
        for y in 0..2 {
            for x in 0..3 {
                let a = y * 4 + x + 1;
                text += &format!("f {a} {} {} {}\n", a + 1, a + 5, a + 4);
            }
        }
        obj::import_obj(&text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh
    };
    let edges = |source: &PolyMesh, y: f32| {
        source
            .edges
            .iter()
            .filter_map(|(id, e)| {
                e.vertices
                    .iter()
                    .all(|v| source.vertices[v][1] == y)
                    .then_some(*id)
            })
            .collect::<Vec<_>>()
    };
    let source = sheet(6., 0.);
    let p = profile_quad_row::Params {
        cyclic: None,
        start_anchor: Some([0., 1., 0.]),
        anchor_tolerance: 0.00001,
        pin_anchors: vec![],
        rails: vec![
            profile_quad_row::Rail {
                vertex_anchor: [1., 1., 0.],
                toward_anchor: [1., 0., 0.],
            },
            profile_quad_row::Rail {
                vertex_anchor: [2., 1., 0.],
                toward_anchor: [8., 2., 0.],
            },
        ],
        profile: vec![
            profile_quad_row::Sample {
                at: 0.,
                distance: 0.9,
            },
            profile_quad_row::Sample {
                at: 1. / 3.,
                distance: 0.9,
            },
            profile_quad_row::Sample {
                at: 2. / 3.,
                distance: 0.9 * 37f32.sqrt(),
            },
            profile_quad_row::Sample {
                at: 1.,
                distance: 0.9 * 37f32.sqrt(),
            },
        ],
        taper_length: 0.,
        max_distance: 100.,
    };
    assert!(
        profile_quad_row::build(&source, &edges(&source, 1.), &p)
            .unwrap_err()
            .to_string()
            .contains("invert")
    );
    let source = sheet(0., 100000.);
    let mut p = p;
    p.start_anchor = Some([0., 100001., 0.]);
    p.rails = vec![
        profile_quad_row::Rail {
            vertex_anchor: [1., 100001., 0.],
            toward_anchor: [1., 100002., 0.],
        },
        profile_quad_row::Rail {
            vertex_anchor: [2., 100001., 0.],
            toward_anchor: [2., 100002., 0.],
        },
    ];
    p.profile = vec![
        profile_quad_row::Sample {
            at: 0.,
            distance: 0.01,
        },
        profile_quad_row::Sample {
            at: 1.,
            distance: 0.01,
        },
    ];
    assert!(
        profile_quad_row::build(&source, &edges(&source, 100001.), &p)
            .unwrap_err()
            .to_string()
            .contains("placement bound")
    );
}
