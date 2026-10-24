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
fn curved_sections_and_smooth_fades_sample_physical_coordinates() {
    let (mesh, faces, edges) = fixture();
    for (sign, rows) in [(1., vec![0.25]), (-1., vec![0.25, 0.5])] {
        let mut refined = params();
        refined.profile.depth *= sign;
        refined.cap_pole = None;
        refined.floor_collar = 0.09375;
        let controls = quad_profile_network::CurvedParams {
            refined,
            wall_profile: vec![quad_profile_network::WallKnot {
                offset: 0.03125,
                depth: sign * 0.1875,
            }],
            end_blend: quad_profile_network::EndBlend {
                row_spacing: rows,
                tip_slope: 0.,
                body_slope: 0.,
                pole: 0.375,
            },
        };
        let row_count = controls.end_blend.row_spacing.len();
        let plan = quad_profile_network::build_curved(&mesh, &faces, &edges, &controls).unwrap();
        let out = evaluate_reference(&plan).unwrap();
        validate(&out).unwrap();
        assert!(out.faces.values().all(|f| f.vertices.len() == 4));
        assert_eq!(
            out.vertices.len() as isize - out.edges.len() as isize + out.faces.len() as isize,
            1
        );
        assert_eq!(plan.vertex_roles["cap_poles"].len(), 4);
        assert_eq!(plan.output_roles["end_blend_rows"].len(), 20 * row_count);
        assert_eq!(plan.output_roles["end_blend_core"].len(), 12);
        for i in 0..row_count {
            assert_eq!(plan.output_roles[&format!("end_row_{i}")].len(), 20);
        }
        for v in &plan.vertex_roles["profile_1"] {
            let q = out.vertices[v].map(f64::from);
            if q[1] >= -2.625 && q[1] <= -1.625 {
                assert!((q[2] - sign * 0.1875).abs() < 1e-7, "{q:?}");
            }
        }
        for id in &plan.output_roles["tapers"] {
            for v in &out.faces[id].vertices {
                let q = out.vertices[v].map(f64::from);
                let distance = if q[1] > -1.625 {
                    q[1] + 1.625
                } else {
                    (-2.625 - q[1]).max(0.)
                };
                let f = (1. - distance / 0.25).clamp(0., 1.);
                let expected = sign * 0.25 * f * f * (3. - 2. * f);
                assert!((q[2] - expected).abs() < 2e-7, "{q:?} expected {expected}");
            }
        }
    }
}

#[test]
fn invalid_curved_controls_reject_atomically() {
    let (mesh, faces, edges) = fixture();
    let mut refined = params();
    refined.cap_pole = None;
    let good = quad_profile_network::CurvedParams {
        refined,
        wall_profile: vec![quad_profile_network::WallKnot {
            offset: 0.03125,
            depth: 0.125,
        }],
        end_blend: quad_profile_network::EndBlend {
            row_spacing: vec![],
            tip_slope: 0.,
            body_slope: 0.,
            pole: 0.5,
        },
    };
    let before = mesh.clone();
    for offset in [0., 0.0625, f64::NAN] {
        let mut p = good.clone();
        p.wall_profile[0].offset = offset;
        assert!(quad_profile_network::build_curved(&mesh, &faces, &edges, &p).is_err());
    }
    for depth in [-0.1, 0., 0.25, f64::NAN] {
        let mut p = good.clone();
        p.wall_profile[0].depth = depth;
        assert!(quad_profile_network::build_curved(&mesh, &faces, &edges, &p).is_err());
    }
    let mut p = good.clone();
    p.wall_profile.push(quad_profile_network::WallKnot {
        offset: 0.046875,
        depth: 0.2,
    });
    assert!(quad_profile_network::build_curved(&mesh, &faces, &edges, &p).is_err());
    p = good.clone();
    p.end_blend.tip_slope = -2.;
    p.end_blend.body_slope = -2.;
    assert!(quad_profile_network::build_curved(&mesh, &faces, &edges, &p).is_err());
    p = good.clone();
    p.refined.cap_pole = Some(0.5);
    assert!(quad_profile_network::build_curved(&mesh, &faces, &edges, &p).is_err());
    assert!(
        quad_profile_network::build_curved(&mesh, &faces, &[edges[0], edges[0]], &good).is_err()
    );
    assert_eq!(mesh, before);
}

#[test]
fn linear_controls_preserve_refined_body_rails_and_floor_poles() {
    let (mesh, faces, edges) = fixture();
    let mut legacy = params();
    legacy.profile.support = vec![0.5];
    let old = quad_profile_network::build_refined(&mesh, &faces, &edges, &legacy).unwrap();
    let mut refined = legacy.clone();
    refined.profile.support.clear();
    refined.cap_pole = None;
    let controls = quad_profile_network::CurvedParams {
        refined,
        wall_profile: vec![quad_profile_network::WallKnot {
            offset: 0.03125,
            depth: 0.125,
        }],
        end_blend: quad_profile_network::EndBlend {
            row_spacing: vec![],
            tip_slope: -1.,
            body_slope: -1.,
            pole: 0.5,
        },
    };
    let new = quad_profile_network::build_curved(&mesh, &faces, &edges, &controls).unwrap();
    let a = evaluate_reference(&old).unwrap();
    let b = evaluate_reference(&new).unwrap();
    validate(&b).unwrap();
    for role in [
        "profile_0",
        "profile_1",
        "profile_2",
        "floor_collar",
        "shoulder_collar",
        "cap_poles",
    ] {
        let mut first = old.vertex_roles[role]
            .iter()
            .filter(|v| {
                let q = a.vertices[v];
                (q[1] >= -2.625 && q[1] <= -1.625)
                    || role == "cap_poles"
                    || role == "floor_collar"
                    || role == "profile_0"
            })
            .map(|v| a.vertices[v].map(f32::to_bits))
            .collect::<Vec<_>>();
        let mut second = new.vertex_roles[role]
            .iter()
            .filter(|v| {
                let q = b.vertices[v];
                (q[1] >= -2.625 && q[1] <= -1.625)
                    || role == "cap_poles"
                    || role == "floor_collar"
                    || role == "profile_0"
            })
            .map(|v| b.vertices[v].map(f32::to_bits))
            .collect::<Vec<_>>();
        first.sort();
        second.sort();
        assert_eq!(first, second, "{role}");
    }
}
