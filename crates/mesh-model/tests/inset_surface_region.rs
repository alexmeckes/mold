use mesh_model::{
    inset_surface_region::{self, Params, Ring},
    *,
};

fn import(text: &str) -> PolyMesh {
    let mut mesh = obj::import_obj(text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn concave() -> PolyMesh {
    import(
        "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nv 0 2 0\nv 1 2 0\nf 1 2 5 4\nf 2 3 6 5\nf 4 5 8 7\n",
    )
}
fn params(width: f32, depth: f32) -> Params {
    Params {
        rings: vec![Ring { width, depth }],
    }
}
fn all(mesh: &PolyMesh) -> Vec<FaceId> {
    mesh.faces.keys().copied().collect()
}
#[test]
fn planar_concave_miters_have_independent_coordinates_and_cap_area() {
    let source = concave();
    let faces = all(&source);
    let p = Params {
        rings: vec![
            Ring {
                width: 0.05,
                depth: 0.,
            },
            Ring {
                width: 0.1,
                depth: -0.05,
            },
        ],
    };
    let plan = inset_surface_region::build(&source, &faces, &p).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(plan.output_roles["cap"].len(), 3);
    assert_eq!(plan.output_roles["band_1"].len(), 8);
    assert_eq!(plan.output_roles["band_2"].len(), 8);
    assert_eq!(plan.edge_roles["loop_2"].len(), 8);
    let expected = [
        [0.1, 0.1],
        [1., 0.1],
        [1.9, 0.1],
        [1.9, 0.9],
        [0.9, 0.9],
        [0.9, 1.9],
        [0.1, 1.9],
        [0.1, 1.],
    ];
    for e in expected {
        assert!(
            plan.vertex_roles["inner"].iter().any(|v| {
                let p = mesh.vertices[v];
                (p[0] - e[0]).abs() < 1e-6
                    && (p[1] - e[1]).abs() < 1e-6
                    && (p[2] + 0.05).abs() < 1e-6
            }),
            "missing expected {e:?}"
        );
    }
    let area: f32 = plan.output_roles["cap"]
        .iter()
        .map(|id| {
            let f = &mesh.faces[id];
            (0..4)
                .map(|i| {
                    let a = mesh.vertices[&f.vertices[i]];
                    let b = mesh.vertices[&f.vertices[(i + 1) % 4]];
                    (a[0] * b[1] - b[0] * a[1]) * 0.5
                })
                .sum::<f32>()
        })
        .sum();
    assert!((area - 2.24).abs() < 1e-6);
    for (&v, &p) in &source.vertices {
        assert_eq!(mesh.vertices[&v], p);
    }
    assert!(
        inset_curved_region::build(
            &source,
            &faces,
            &inset_curved_region::Params {
                projection_normal: [0., 0., 1.],
                rings: vec![inset_curved_region::Ring {
                    chart_width: 0.1,
                    depth: 0.
                }]
            }
        )
        .is_err()
    );
}

fn cylinder() -> PolyMesh {
    let mut text = String::new();
    for height in [0., 2.] {
        for i in 0..=6 {
            let theta = (i as f64 * 40.).to_radians();
            text.push_str(&format!(
                "v {} {} {height}\n",
                2. * theta.cos(),
                2. * theta.sin()
            ));
        }
    }
    for i in 0..6 {
        let a = i + 1;
        text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
    }
    import(&text)
}
#[test]
fn local_traces_follow_two_hundred_forty_degree_surface_without_global_chart() {
    let source = cylinder();
    let faces = all(&source);
    let plan = inset_surface_region::build(&source, &faces, &params(0.1, -0.05)).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    validate(&mesh).unwrap();
    assert_eq!(plan.output_roles["cap"].len(), 6);
    assert_eq!(plan.output_roles["band"].len(), 14);
    // Intermediate bottom boundary vertices travel exactly 0.1 vertically on
    // their source edge, then 0.05 along the inward interpolated radial normal.
    for degrees in [40_f64, 80., 120., 160., 200.] {
        let theta = degrees.to_radians();
        let expected = [1.95 * theta.cos(), 1.95 * theta.sin(), 0.1];
        assert!(
            plan.vertex_roles["inner"].iter().any(|v| {
                (0..3).all(|k| (f64::from(mesh.vertices[v][k]) - expected[k]).abs() < 2e-6)
            }),
            "missing source-following expected {expected:?}"
        );
    }
    // The six face normals cover 200 degrees: there is no direction with all
    // positive projected source triangles. The prior chart operation rejects.
    for normal in [[0., 0., 1.], [1., 0., 0.], [-0.5, 0.8660254, 0.]] {
        assert!(
            inset_curved_region::build(
                &source,
                &faces,
                &inset_curved_region::Params {
                    projection_normal: normal,
                    rings: vec![inset_curved_region::Ring {
                        chart_width: 0.1,
                        depth: 0.
                    }]
                }
            )
            .is_err()
        );
    }
}
#[test]
fn coherent_source_fields_boundary_masks_and_outside_faces_survive() {
    let mut source = import(
        "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 3 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nv 3 1 0\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\n",
    );
    for (&id, f) in &mut source.faces {
        f.material = 7;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| [source.vertices[v][0], source.vertices[v][1]])
            .collect();
        source.game_attributes.uv1.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0] * 0.5, p[1] * 0.5])
                .collect(),
        );
        source.game_attributes.colors.insert(
            id,
            f.corner_uvs
                .iter()
                .map(|p| [p[0] / 3., p[1], 0.25, 1.])
                .collect(),
        );
    }
    let faces = all(&source);
    let boundary = source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| source.vertices[v][1] == 0.))
        .map(|(&id, _)| id)
        .unwrap();
    source.edges.get_mut(&boundary).unwrap().seam = true;
    source.edges.get_mut(&boundary).unwrap().crease = 0.7;
    let plan = inset_surface_region::build(&source, &faces[..2], &params(0.1, -0.05)).unwrap();
    let mesh = evaluate_reference(&plan).unwrap();
    assert_eq!(mesh.faces[&faces[2]], source.faces[&faces[2]]);
    assert_eq!(mesh.edges[&boundary], source.edges[&boundary]);
    assert_eq!(
        mesh.game_attributes.colors[&faces[2]],
        source.game_attributes.colors[&faces[2]]
    );
    for id in &plan.output_roles["faces"] {
        assert_eq!(plan.provenance[id], faces[..2]);
        let f = &mesh.faces[id];
        assert_eq!(f.material, 7);
        assert_eq!(f.shading, FaceShading::Smooth);
        for (i, v) in f.vertices.iter().enumerate() {
            let p = mesh.vertices[v];
            assert!((f.corner_uvs[i][0] - p[0]).abs() < 1e-6);
            assert!((f.corner_uvs[i][1] - p[1]).abs() < 1e-6);
            assert!((mesh.game_attributes.uv1[id][i][0] - p[0] * 0.5).abs() < 1e-6);
            assert!((mesh.game_attributes.colors[id][i][1] - p[1]).abs() < 1e-6);
        }
    }
    let mut bad = source.clone();
    bad.faces.get_mut(&faces[1]).unwrap().corner_uvs[0] = [99., 99.];
    assert!(inset_surface_region::build(&bad, &faces[..2], &params(0.1, 0.)).is_err());
    let mut bad = source.clone();
    let internal = bad
        .edges
        .values_mut()
        .find(|e| e.vertices.iter().all(|v| source.vertices[v][0] == 1.))
        .unwrap();
    internal.crease = 0.5;
    assert!(inset_surface_region::build(&bad, &faces[..2], &params(0.1, 0.)).is_err());
}
#[test]
fn width_depth_folds_precision_and_external_collisions_reject_atomically() {
    let source = concave();
    let faces = all(&source);
    let before = source.clone();
    for p in [
        params(0.21, 0.),
        params(0.1, 0.21),
        params(0., 0.),
        params(f32::NAN, 0.),
        Params {
            rings: vec![
                Ring {
                    width: 0.1,
                    depth: 0.,
                },
                Ring {
                    width: 0.1,
                    depth: 0.,
                },
            ],
        },
    ] {
        assert!(inset_surface_region::build(&source, &faces, &p).is_err());
        assert_eq!(source, before);
    }
    let narrow = import(
        "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 0.1 0\nv 1 0.1 0\nv 2 0.1 0\nf 1 2 5 4\nf 2 3 6 5\n",
    );
    assert!(inset_surface_region::build(&narrow, &all(&narrow), &params(0.03, 0.)).is_err());
    let mut translated = source.clone();
    for p in translated.vertices.values_mut() {
        p[0] += 1e6;
    }
    assert!(inset_surface_region::build(&translated, &faces, &params(0.01, 0.)).is_err());
    let folded = import(
        "v 0 0 0\nv 1 0 0\nv 0.5 0 -0.1\nv 0 1 0\nv 1 1 0\nv 0.5 1 -0.1\nf 1 2 5 4\nf 2 3 6 5\n",
    );
    assert!(inset_surface_region::build(&folded, &all(&folded), &params(0.05, 0.)).is_err());
    // Independent unselected sheet is initially disjoint; the recessed cap
    // meets it and publication must reject the full spatial contact.
    let obstacle = import(
        "v 0 0 0\nv 1 0 0\nv 2 0 0\nv 0 1 0\nv 1 1 0\nv 2 1 0\nv 0.2 0.2 -0.1\nv 1.8 0.2 -0.1\nv 1.8 0.8 -0.1\nv 0.2 0.8 -0.1\nf 1 2 5 4\nf 2 3 6 5\nf 7 8 9 10\n",
    );
    let ids = all(&obstacle);
    validate(&obstacle).unwrap();
    assert!(inset_surface_region::build(&obstacle, &ids[..2], &params(0.1, -0.1)).is_err());
}
