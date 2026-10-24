use mesh_model::{
    quad_profile_network::{
        self, Cap, CurvedParams, EndBlend, ExtendedParams, Params, RefinedParams, Station, WallKnot,
    },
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
fn unequal_y_variable_sections_and_collar_rows() {
    for sign in [-1., 1.] {
        let (mut source, _faces, edges) = fixture(
            &[
                [[0., 0.], [1., 0.]],
                [[0., 0.], [-1., 0.]],
                [[0., 0.], [0., 1.]],
            ],
            false,
        );
        for q in source.vertices.values_mut() {
            q[0] *= 2.;
            q[1] *= 2.;
        }
        let faces = source
            .faces
            .iter()
            .filter(|(_, f)| {
                f.vertices.iter().all(|v| {
                    let p = source.vertices[v];
                    p[0].abs() <= 4. && p[1].abs() <= 4.
                })
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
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
        let mut section = params(sign);
        section.refined.profile.width = 0.5625;
        section.refined.profile.floor_width = 0.3125;
        section.refined.profile.depth = sign * 0.125;
        section.refined.profile.cap = Cap::Taper { length: 0.5 };
        section.refined.floor_collar = 0.09375;
        section.refined.shoulder_collar = 0.25;
        section.wall_profile[0].offset = 0.125;
        section.wall_profile[0].depth = sign * 0.09375;
        section.refined.profile.stations.push(Station {
            vertex: endpoint,
            width: 0.59375,
            floor_width: 0.34375,
            depth: sign * 0.09375,
        });
        let p = ExtendedParams {
            section,
            shoulder_spacing: vec![0.5],
        };
        let plan = quad_profile_network::build_extended(&source, &faces, &edges, &p).unwrap();
        let out = evaluate_reference(&plan).unwrap();
        validate(&out).unwrap();
        assert!(out.faces.values().all(|f| f.vertices.len() == 4));
        assert_eq!(
            out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
            1
        );
        assert_eq!(
            out.vertices[&plan.vertex_roles["junctions"][0]][2],
            sign as f32 * 0.125
        );
        for (id, f) in &source.faces {
            if !faces.contains(id) {
                assert_eq!(&out.faces[id], f);
            }
        }
        // Independently locate the authored endpoint floor and its scaled
        // physical wall-knot rails; no generated IDs participate in this test.
        assert!(
            out.vertices
                .values()
                .any(|v| *v == [2., 0., sign as f32 * 0.09375])
        );
        let d = [1.875f64, -0.125f64];
        let length = d[0].hypot(d[1]);
        let tangent = d.map(|x| x / length);
        let wall_half_width = 0.34375 + 0.5 * (0.59375 - 0.34375);
        let mut rails = 0;
        for v in &plan.vertex_roles["profile_1"] {
            let q = out.vertices[v];
            let relative = [f64::from(q[0]) - 2., f64::from(q[1])];
            let along = relative[0] * tangent[0] + relative[1] * tangent[1];
            let across = (relative[0] * tangent[1] - relative[1] * tangent[0]).abs();
            if along.abs() < 2e-7 && (across - wall_half_width).abs() < 2e-7 {
                assert!((f64::from(q[2]) - sign * 0.0703125).abs() < 2e-7);
                rails += 1;
            }
        }
        assert_eq!(rails, 2);
        assert!(quad_profile_network::build_blended(&source, &faces, &edges, &p.section).is_err());
    }
}

#[test]
fn true_transverse_sheet_outlet_retains_open_boundary() {
    let graph = (0..6)
        .map(|x| [[x as f32, 0.], [x as f32 + 1., 0.]])
        .collect::<Vec<_>>();
    let (source, _, edges) = fixture(&graph, false);
    let faces = source.faces.keys().copied().collect::<Vec<_>>();
    let p = ExtendedParams {
        section: params(-1.),
        shoulder_spacing: vec![],
    };
    let plan = quad_profile_network::build_extended(&source, &faces, &edges, &p).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    for role in plan.vertex_roles.values() {
        assert!(role.iter().all(|v| plan.topology.vertices.contains_key(v)));
    }
    for role in plan.edge_roles.values() {
        assert!(role.iter().all(|e| plan.topology.edges.contains_key(e)));
    }
    for role in plan.output_roles.values() {
        assert!(role.iter().all(|f| plan.topology.faces.contains_key(f)));
    }
    assert!(!plan.vertex_roles["mouths"].is_empty());
    assert!(!plan.edge_roles["mouths"].is_empty());
    assert_eq!(
        out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
        1
    );
    for v in &plan.vertex_roles["mouths"] {
        assert_eq!(out.vertices[v][0], 6.);
    }
    assert!(
        plan.vertex_roles["mouths"]
            .iter()
            .any(|v| out.vertices[v][2] == -0.25)
    );
    assert!(quad_profile_network::build_blended(&source, &faces, &edges, &p.section).is_err());
}

#[test]
fn extended_rejects_invalid_station_and_spacing_without_source_mutation() {
    let (source, faces, edges) = fixture(&[[[0., 0.], [1., 0.]]], false);
    let before = source.clone();
    let station = source.edges[&edges[0]].vertices[0];
    let good = ExtendedParams {
        section: params(1.),
        shoulder_spacing: vec![],
    };
    for depth in [0., -0.125, f64::NAN, 0.5] {
        let mut p = good.clone();
        p.section.refined.profile.stations.push(Station {
            vertex: station,
            width: 0.3125,
            floor_width: 0.25,
            depth,
        });
        assert!(quad_profile_network::build_extended(&source, &faces, &edges, &p).is_err());
    }
    for spacing in [
        vec![0.],
        vec![1.],
        vec![0.5, 0.25],
        vec![f64::NAN],
        vec![0.5; 9],
    ] {
        let mut p = good.clone();
        p.shoulder_spacing = spacing;
        assert!(quad_profile_network::build_extended(&source, &faces, &edges, &p).is_err());
    }
    assert_eq!(source, before);
}

#[test]
fn unequal_y_with_three_oblique_sectors() {
    let (mut source, _, edges) = fixture(
        &[
            [[0., 0.], [1., 0.]],
            [[0., 0.], [-1., 0.]],
            [[0., 0.], [0., 1.]],
        ],
        false,
    );
    for p in source.vertices.values_mut() {
        p[0] *= 2.;
        p[1] *= 2.;
    }
    let center = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 0., 0.])
        .unwrap()
        .0;
    let upper = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [0., 2., 0.])
        .unwrap()
        .0;
    source.vertices.insert(center, [0., 1., 0.]);
    source.vertices.insert(upper, [0., 3., 0.]);
    let faces = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = source.vertices[v];
                p[0].abs() <= 4. && p[1] >= -4. && p[1] <= 6.
            })
        })
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    let endpoint = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [2., 0., 0.])
        .unwrap()
        .0;
    let mut section = params(-1.);
    section.refined.profile.width = 0.5625;
    section.refined.profile.floor_width = 0.3125;
    section.refined.profile.depth = -0.125;
    section.refined.profile.cap = Cap::Taper { length: 0.5 };
    section.refined.floor_collar = 0.09375;
    section.refined.shoulder_collar = 0.25;
    section.wall_profile[0].offset = 0.125;
    section.wall_profile[0].depth = -0.09375;
    section.refined.profile.stations.push(Station {
        vertex: endpoint,
        width: 0.59375,
        floor_width: 0.34375,
        depth: -0.09375,
    });
    let plan = quad_profile_network::build_extended(
        &source,
        &faces,
        &edges,
        &ExtendedParams {
            section,
            shoulder_spacing: vec![0.5],
        },
    )
    .unwrap();
    let out = evaluate_reference(&plan).unwrap();
    validate(&out).unwrap();
    assert_eq!(
        out.vertices[&plan.vertex_roles["junctions"][0]],
        [0., 1., -0.125]
    );
}
