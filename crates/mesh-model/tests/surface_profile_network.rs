use mesh_model::{
    quad_profile_network::{
        Cap, CurvedParams, EndBlend, ExtendedParams, Params, RefinedParams, Station, WallKnot,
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

fn curved_fixture(
    graph: &[[[f32; 2]; 2]],
    sign: f64,
) -> (
    PolyMesh,
    Vec<FaceId>,
    Vec<EdgeId>,
    surface_profile_network::Params,
) {
    let (mut source, faces, edges) = fixture(graph, false);
    for p in source.vertices.values_mut() {
        p[0] = 2. * p[0] - if graph.len() == 1 { 1. } else { 0. };
        p[1] *= 2.;
        p[2] = p[0] * p[0] / 128.;
    }
    let mut section = params(sign);
    section.refined.profile.width = 0.5625;
    section.refined.profile.floor_width = 0.3125;
    section.refined.profile.depth = sign * 0.125;
    section.refined.profile.cap = Cap::Taper {
        length: if graph.len() == 1 { 0.75 } else { 0.875 },
    };
    section.refined.floor_collar = if graph.len() == 1 { 0.0625 } else { 0.09375 };
    section.refined.shoulder_collar = 0.25;
    section.wall_profile[0] = WallKnot {
        offset: 0.125,
        depth: sign * 0.09375,
    };
    section.end_blend.pole = if graph.len() == 1 { 0.5 } else { 0.75 };
    let profile = ExtendedParams {
        section,
        shoulder_spacing: vec![0.5],
    };
    let controls = surface_profile_network::Params {
        profile,
        direction: [0., 0., 1.],
        max_normal_angle_degrees: 30.,
        max_source_deviation: 0.25,
    };
    (source, faces, edges, controls)
}
#[test]
fn curved_run_uses_represented_base_and_normal_depth_and_preserves_exterior() {
    for sign in [-1., 1.] {
        let (source, faces, edges, p) = curved_fixture(&[[[0., 0.], [1., 0.]]], sign);
        let plan = surface_profile_network::build(&source, &faces, &edges, &p).unwrap();
        let out = evaluate_reference(&plan).unwrap();
        validate(&out).unwrap();
        // Independent cylindrical-strip control: in 0<=x<=1 the represented
        // source base is z=1/128, and area-weighted interior endpoint normals
        // are normalized [-2*x/128,0,1]. Only the topology is taken from a
        // separate planar construction; the expected lift is analytic here.
        let mut planar = source.clone();
        for position in planar.vertices.values_mut() {
            position[2] = 0.;
        }
        let flat =
            quad_profile_network::build_extended(&planar, &faces, &edges, &p.profile).unwrap();
        let mut witnesses = 0;
        for (v, q) in &flat.topology.vertices {
            if q[0] >= -1.
                && q[0] <= 1.
                && q[1].abs() < 0.4
                && (f64::from(q[2]) - sign * 0.125).abs() < 1e-8
            {
                let x = f64::from(q[0]);
                let length = (1. + (2_f64 / 128.).powi(2)).sqrt();
                let normal = [-x * 2. / 128. / length, 0., 1. / length];
                let l = (normal[0] * normal[0] + normal[2] * normal[2]).sqrt();
                let expected = [
                    x + sign * 0.125 * normal[0] / l,
                    f64::from(q[1]),
                    1. / 128. + sign * 0.125 * normal[2] / l,
                ];
                for (actual, expected) in out.vertices[v].iter().zip(expected) {
                    assert!((f64::from(*actual) - expected).abs() < 2e-7);
                }
                witnesses += 1;
            }
        }
        assert!(witnesses > 0);
        for (id, f) in &source.faces {
            if !faces.contains(id) {
                assert_eq!(&out.faces[id], f);
                assert_eq!(
                    out.game_attributes.uv1.get(id),
                    source.game_attributes.uv1.get(id)
                );
                assert_eq!(
                    out.game_attributes.colors.get(id),
                    source.game_attributes.colors.get(id)
                );
                for v in &f.vertices {
                    assert_eq!(out.vertices[v], source.vertices[v]);
                }
            }
        }
        let floor = &plan.output_roles["floor"];
        let vertices = floor
            .iter()
            .flat_map(|id| out.faces[id].vertices.iter())
            .collect::<std::collections::BTreeSet<_>>();
        assert!(vertices.iter().any(|v| out.vertices[v][2].abs() > 0.1));
        assert_eq!(
            out.faces.len() as isize - out.edges.len() as isize + out.vertices.len() as isize,
            1
        );
    }
}
#[test]
fn curved_surface_rejects_steep_chart_small_deviation_and_nonfinite_controls() {
    let (source, faces, edges, mut p) = curved_fixture(&[[[0., 0.], [1., 0.]]], 1.);
    p.max_normal_angle_degrees = 1.;
    assert!(surface_profile_network::build(&source, &faces, &edges, &p).is_err());
    p.max_normal_angle_degrees = 30.;
    p.max_source_deviation = 1e-8;
    assert!(surface_profile_network::build(&source, &faces, &edges, &p).is_err());
    p.max_source_deviation = 0.25;
    p.direction = [0.; 3];
    assert!(surface_profile_network::build(&source, &faces, &edges, &p).is_err());
}
fn circuit_fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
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

fn circuit_controls(depth: f64) -> ExtendedParams {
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
                floor_collar: 0.0625,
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
fn curved_circuit_preserves_island_and_roles() {
    let (mut source, faces, edges) = circuit_fixture();
    for p in source.vertices.values_mut() {
        p[2] = p[0] * p[0] / 128.;
    }
    let p = surface_profile_network::Params {
        profile: circuit_controls(-0.125),
        direction: [0., 0., 1.],
        max_normal_angle_degrees: 30.,
        max_source_deviation: 0.125,
    };
    let plan = surface_profile_network::build(&source, &faces, &edges, &p).unwrap();
    let out = evaluate_reference(&plan).unwrap();
    for (id, f) in &source.faces {
        if !faces.contains(id) {
            assert_eq!(&out.faces[id], f);
            for v in &f.vertices {
                assert_eq!(out.vertices[v], source.vertices[v]);
            }
        }
    }
    for ids in plan.edge_roles.values() {
        assert!(ids.iter().all(|e| out.edges.contains_key(e)));
    }
    assert!(plan.output_roles["caps"].is_empty());
}
#[test]
fn curved_y_has_active_pole_control() {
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
        .find(|(_, p)| **p == [0.; 3])
        .unwrap()
        .0;
    source.vertices.insert(center, [0.125, 0.125, 0.]);
    let endpoint = *source
        .vertices
        .iter()
        .find(|(_, p)| **p == [2., 0., 0.])
        .unwrap()
        .0;
    let faces = source
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices
                .iter()
                .all(|v| source.vertices[v][0].abs() <= 4. && source.vertices[v][1].abs() <= 4.)
        })
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    for p in source.vertices.values_mut() {
        p[2] = p[0] * p[0] / 128.;
    }
    for f in source.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }

    let mut section = params(1.);
    section.refined.profile.width = 0.5625;
    section.refined.profile.floor_width = 0.3125;
    section.refined.profile.depth = 0.125;
    section.refined.profile.cap = Cap::Taper { length: 0.5 };
    section.refined.floor_collar = 0.09375;
    section.refined.shoulder_collar = 0.25;
    section.wall_profile[0] = WallKnot {
        offset: 0.125,
        depth: 0.09375,
    };
    section.end_blend.pole = 0.25;
    section.refined.profile.stations.push(Station {
        vertex: endpoint,
        width: 0.59375,
        floor_width: 0.34375,
        depth: 0.09375,
    });
    let mut p = surface_profile_network::Params {
        profile: ExtendedParams {
            section,
            shoulder_spacing: vec![0.5],
        },
        direction: [0., 0., 1.],
        max_normal_angle_degrees: 30.,
        max_source_deviation: 0.25,
    };
    let initial = surface_profile_network::build(&source, &faces, &edges, &p).unwrap();
    assert!(!initial.output_roles["junctions"].is_empty());
    p.profile.section.end_blend.pole = 0.5;
    let changed = surface_profile_network::build(&source, &faces, &edges, &p).unwrap();
    assert_ne!(initial.topology.vertices, changed.topology.vertices);
}

#[test]
fn curved_t_and_rotated_direction_preserve_local_depth() {
    let (source, faces, edges, p) = curved_fixture(
        &[
            [[0., 0.], [1., 0.]],
            [[0., 0.], [-1., 0.]],
            [[0., 0.], [0., 1.]],
        ],
        1.,
    );
    let mut p = p;
    let built = surface_profile_network::build(&source, &faces, &edges, &p).unwrap();
    let mut rotated = source.clone();
    for v in rotated.vertices.values_mut() {
        *v = [v[2], v[0], v[1]];
    }
    p.direction = [1., 0., 0.];
    let rotated = surface_profile_network::build(&rotated, &faces, &edges, &p).unwrap();
    assert_eq!(built.topology.faces, rotated.topology.faces);
    for (v, a) in built.topology.vertices {
        assert_eq!(rotated.topology.vertices[&v], [a[2], a[0], a[1]]);
    }
}

#[test]
fn curved_surface_rejects_protected_edges_attached_vertices_and_far_origin() {
    let (source, faces, edges, p) = curved_fixture(&[[[0., 0.], [1., 0.]]], 1.);
    let mut protected = source.clone();
    protected.edges.get_mut(&edges[0]).unwrap().crease = 1.;
    assert!(surface_profile_network::build(&protected, &faces, &edges, &p).is_err());
    let mut far = source.clone();
    for q in far.vertices.values_mut() {
        q[0] += 32768.;
    }
    assert!(surface_profile_network::build(&far, &faces, &edges, &p).is_err());
    let fewer = faces
        .iter()
        .copied()
        .filter(|id| {
            !source.faces[id]
                .vertices
                .iter()
                .any(|v| source.vertices[v][0] == -1. && source.vertices[v][1] == 0.)
        })
        .collect::<Vec<_>>();
    assert!(surface_profile_network::build(&source, &fewer, &edges, &p).is_err());
}

#[test]
fn generated_fields_use_original_source_diagonal() {
    let (mut source, faces, edges, p) = curved_fixture(&[[[0., 0.], [1., 0.]]], 1.);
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
                .map(|v| [v[0], v[1], 0.25, 1.])
                .collect(),
        );
    }
    let plan = surface_profile_network::build(&source, &faces, &edges, &p).unwrap();
    let mut planar = source.clone();
    for q in planar.vertices.values_mut() {
        q[2] = 0.;
    }
    for f in planar.faces.values_mut() {
        f.quad_diagonal = None;
    }
    let flat = quad_profile_network::build_extended(&planar, &faces, &edges, &p.profile).unwrap();
    let mut witnesses = 0;
    for id in &plan.output_roles["faces"] {
        for (i, v) in plan.topology.faces[id].vertices.iter().enumerate() {
            if source.vertices.contains_key(v) {
                continue;
            }
            let q = flat.topology.vertices[v];
            let x = f64::from(q[0]);
            let y = f64::from(q[1]);
            let a = 2. * ((x + 1.) / 2.).floor() - 1.;
            let b = 2. * (y / 2.).floor();
            let dx = (x - a) / 2.;
            let dy = (y - b) / 2.;
            let expected = (0.5
                + (a * b + 2. * dx * b + 2. * dy * a + 4. * (dx + dy - 1.).max(0.)) / 512.)
                as f32;
            assert!((plan.topology.faces[id].corner_uvs[i][0] - expected).abs() < 2e-7);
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
fn chart_rejects_overlapping_layers_without_flattening_unselected_layers() {
    let (source, faces, edges, p) = curved_fixture(&[[[0., 0.], [1., 0.]]], 1.);
    let mut layers = source.clone();
    let shift = source.next_id;
    for (id, point) in &source.vertices {
        let mut q = *point;
        q[2] += 2.;
        layers.vertices.insert(VertexId(id.0 + shift), q);
    }
    for (id, face) in &source.faces {
        let id2 = FaceId(id.0 + shift);
        let mut f = face.clone();
        for v in &mut f.vertices {
            v.0 += shift;
        }
        layers.faces.insert(id2, f);
        layers
            .game_attributes
            .uv1
            .insert(id2, source.game_attributes.uv1[id].clone());
        layers
            .game_attributes
            .colors
            .insert(id2, source.game_attributes.colors[id].clone());
    }
    for (id, edge) in &source.edges {
        let mut e = edge.clone();
        for v in &mut e.vertices {
            v.0 += shift;
        }
        layers.edges.insert(EdgeId(id.0 + shift), e);
    }
    layers.next_id += shift;
    let plan = surface_profile_network::build(&layers, &faces, &edges, &p).unwrap();
    for id in source.faces.keys() {
        let id2 = FaceId(id.0 + shift);
        assert_eq!(plan.topology.faces[&id2], layers.faces[&id2]);
    }
    let mut double = faces.clone();
    double.extend(faces.iter().map(|id| FaceId(id.0 + shift)));
    let message = surface_profile_network::build(&layers, &double, &edges, &p)
        .unwrap_err()
        .to_string();
    assert!(message.contains("single-valued"), "{message}");
}

#[test]
fn curved_run_termination_slopes_and_rows_change_geometry() {
    let (source, faces, edges, mut p) = curved_fixture(&[[[0., 0.], [1., 0.]]], 1.);
    p.profile.section.refined.profile.depth = 0.25;
    p.profile.section.wall_profile[0].depth = 0.1875;
    p.profile.section.refined.floor_collar = 0.09375;
    p.profile.section.refined.profile.cap = Cap::Taper { length: 0.875 };
    p.profile.section.end_blend.pole = 0.75;
    let baseline = surface_profile_network::build(&source, &faces, &edges, &p).unwrap();
    for (body, tip) in [(-0.125, 0.), (0., -0.125)] {
        let mut q = p.clone();
        q.profile.section.end_blend.body_slope = body;
        q.profile.section.end_blend.tip_slope = tip;
        let changed = surface_profile_network::build(&source, &faces, &edges, &q).unwrap();
        assert_ne!(baseline.topology.vertices, changed.topology.vertices);
    }
    p.profile.section.end_blend.row_spacing = vec![0.25];
    let first = surface_profile_network::build(&source, &faces, &edges, &p).unwrap();
    assert!(first.topology.faces.len() > baseline.topology.faces.len());
    p.profile.section.end_blend.row_spacing = vec![0.5];
    let second = surface_profile_network::build(&source, &faces, &edges, &p).unwrap();
    assert_ne!(first.topology.vertices, second.topology.vertices);
}
