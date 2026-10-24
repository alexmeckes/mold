//! Independent physical-coordinate and retained-field review of curved sections.
use mesh_model::{
    quad_profile_network::{self, Cap, CurvedParams, EndBlend, Params, RefinedParams, WallKnot},
    *,
};

fn fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
    let mut text = String::new();
    for y in [-5.875, -4.875, -3.875, -2.625, -1.625, -1., -0.375] {
        for x in [-2.25, -1.5, -0.75, 0., 0.75, 1.5, 2.25] {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for j in 0..6 {
        for i in 0..6 {
            let a = j * 7 + i + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 8, a + 7));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    let faces = mesh
        .faces
        .iter()
        .filter(|(_, f)| {
            f.vertices.iter().all(|v| {
                let p = mesh.vertices[v];
                p[0] >= -1.5 && p[0] <= 1.5 && p[1] >= -4.875 && p[1] <= -1.
            })
        })
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    assert_eq!(faces.len(), 16);
    let endpoints = [[0., -2.625, 0.], [0., -1.625, 0.]]
        .map(|q| *mesh.vertices.iter().find(|(_, p)| **p == q).unwrap().0);
    let edges = vec![
        *mesh
            .edges
            .iter()
            .find(|(_, e)| endpoints.iter().all(|v| e.vertices.contains(v)))
            .unwrap()
            .0,
    ];
    for (id, f) in &mut mesh.faces {
        f.material = 7;
        f.corner_uvs = f
            .vertices
            .iter()
            .map(|v| {
                let p = mesh.vertices[v];
                [p[0] / 16., p[1] / 16.]
            })
            .collect();
        mesh.game_attributes.uv1.insert(*id, f.corner_uvs.clone());
        mesh.game_attributes.colors.insert(
            *id,
            f.vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0] / 16. + 0.5, p[1] / 16. + 0.5, 0.25, 1.]
                })
                .collect(),
        );
    }
    (mesh, faces, edges)
}
fn controls(depth: f64) -> CurvedParams {
    CurvedParams {
        refined: RefinedParams {
            profile: Params {
                width: 0.3125,
                floor_width: 0.25,
                depth,
                support: vec![],
                max_displacement: 0.3,
                stations: vec![],
                cap: Cap::Taper { length: 0.25 },
            },
            floor_collar: 0.09375,
            shoulder_collar: 0.03125,
            cap_pole: None,
        },
        wall_profile: vec![WallKnot {
            offset: 0.03125,
            depth: depth * 0.75,
        }],
        end_blend: EndBlend {
            row_spacing: vec![0.25, 0.5],
            tip_slope: -0.5,
            body_slope: -1.5,
            pole: 0.375,
        },
    }
}
fn expected(x: f64, y: f64, p: &CurvedParams) -> f64 {
    let a = x.abs();
    let depth = p.refined.profile.depth;
    let transverse = if a <= 0.25 {
        depth
    } else if a <= 0.28125 {
        depth + (a - 0.25) / 0.03125 * (0.75 * depth - depth)
    } else if a <= 0.3125 {
        0.75 * depth * (0.3125 - a) / 0.03125
    } else {
        0.
    };
    let outside = (-2.625 - y).max(y + 1.625).max(0.);
    // Every transverse sample shares the authored longitudinal fade length;
    // expanded wall-tip contours remain flat beyond that interval.
    let u = (outside / 0.25).clamp(0., 1.);
    let h = 2. * u.powi(3) - 3. * u.powi(2)
        + 1.
        + (u.powi(3) - 2. * u.powi(2) + u) * p.end_blend.body_slope
        + (u.powi(3) - u.powi(2)) * p.end_blend.tip_slope;
    transverse * h
}
#[test]
fn nonzero_endpoint_slopes_cover_all_generated_floor_wall_and_end_vertices() {
    let (source, faces, edges) = fixture();
    for depth in [-0.25, 0.25] {
        let p = controls(depth);
        let recipe = quad_profile_network::build_curved(&source, &faces, &edges, &p).unwrap();
        let out = evaluate_reference(&recipe).unwrap();
        validate(&out).unwrap();
        for id in &recipe.output_roles["faces"] {
            let f = &out.faces[id];
            assert_eq!(f.material, 7);
            for (corner, v) in f.vertices.iter().enumerate() {
                let q = out.vertices[v].map(f64::from);
                assert!((q[2] - expected(q[0], q[1], &p)).abs() < 3e-7, "{q:?}");
                for (actual, expected) in f.corner_uvs[corner].iter().zip([q[0] / 16., q[1] / 16.])
                {
                    assert!((f64::from(*actual) - expected).abs() < 2e-7);
                }
                assert_eq!(out.game_attributes.colors[id][corner][2..], [0.25, 1.]);
            }
        }
        for (id, f) in source.faces.iter().filter(|(id, _)| !faces.contains(id)) {
            assert_eq!(out.faces[id], *f);
            assert_eq!(out.game_attributes.uv1[id], source.game_attributes.uv1[id]);
            assert_eq!(
                out.game_attributes.colors[id],
                source.game_attributes.colors[id]
            );
            for v in &f.vertices {
                assert_eq!(out.vertices[v], source.vertices[v]);
            }
        }
    }
}

#[test]
fn translated_rotated_charts_either_match_physical_profile_or_reject_precision() {
    let (base, faces, edges) = fixture();
    for (c, s, tx, ty, tz) in [(0., 1., 2., 1., 0.5), (0.6, 0.8, 0.125, -0.25, 0.5)] {
        let mut source = base.clone();
        for q in source.vertices.values_mut() {
            let x = f64::from(q[0]);
            let y = f64::from(q[1]);
            *q = [
                (c * x - s * y + tx) as f32,
                (s * x + c * y + ty) as f32,
                tz as f32,
            ];
        }
        let p = controls(0.25);
        match quad_profile_network::build_curved(&source, &faces, &edges, &p) {
            Ok(recipe) => {
                eprintln!("chart c={c} s={s}: accepted");
                let out = evaluate_reference(&recipe).unwrap();
                validate(&out).unwrap();
                for id in &recipe.output_roles["faces"] {
                    for v in &out.faces[id].vertices {
                        let q = out.vertices[v].map(f64::from);
                        let x = c * (q[0] - tx) + s * (q[1] - ty);
                        let y = -s * (q[0] - tx) + c * (q[1] - ty);
                        assert!((q[2] - tz - expected(x, y, &p)).abs() < 3e-6, "{q:?}");
                    }
                }
            }
            Err(error) => {
                let text = error.to_string();
                assert!(c != 0., "exact quarter-turn must remain supported: {text}");
                eprintln!("chart c={c} s={s}: {text}");
                assert!(
                    text.contains("precision")
                        || text.contains("represented")
                        || text.contains("convex"),
                    "unexpected rejection: {text}"
                );
            }
        }
    }
}

#[test]
fn receiver_rows_and_poles_follow_authored_physical_fractions() {
    let (source, faces, edges) = fixture();
    for pole in [0.375, 0.625] {
        let mut p = controls(0.25);
        p.end_blend.pole = pole;
        let recipe = quad_profile_network::build_curved(&source, &faces, &edges, &p).unwrap();
        let out = evaluate_reference(&recipe).unwrap();
        let poles = recipe.vertex_roles["cap_poles"]
            .iter()
            .map(|v| out.vertices[v].map(f64::from))
            .collect::<Vec<_>>();
        assert_eq!(poles.len(), 4);
        for (root, sign) in [(-2.625, -1.), (-1.625, 1.)] {
            // The floor collar retreats the cap front by .09375, leaving
            // a .15625-long rectangle with half width .15625.
            let coarse = [
                [0., root],
                [-0.15625, root],
                [-0.15625, root + sign * 0.15625],
                [0.15625, root + sign * 0.15625],
                [0.15625, root],
            ];
            let center = [0., root + sign * 0.078125];
            for fraction in [0.25, 0.5] {
                for j in 0..5 {
                    for t in [0., 0.5] {
                        let edge = std::array::from_fn::<_, 2, _>(|k| {
                            coarse[j][k] + t * (coarse[(j + 1) % 5][k] - coarse[j][k])
                        });
                        let target = std::array::from_fn::<_, 2, _>(|k| {
                            edge[k] + fraction * (center[k] - edge[k])
                        });
                        assert!(
                            out.vertices
                                .values()
                                .any(|q| (f64::from(q[0]) - target[0]).abs() < 1e-7
                                    && (f64::from(q[1]) - target[1]).abs() < 1e-7),
                            "missing row point {target:?}"
                        );
                    }
                }
            }
            for side in [-1., 1.] {
                let target = [
                    side * 0.078125 * pole,
                    root + sign * (0.0390625 + pole * 0.078125),
                ];
                assert!(poles.iter().any(|q| (q[0]-target[0]).abs()<1e-7&&(q[1]-target[1]).abs()<1e-7),"missing pole {target:?}, actual {poles:?}");
            }
        }
    }
}
