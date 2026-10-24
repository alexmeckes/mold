//! Fixed physical fixture for independent finite subdivision quality review.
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
#[test]
fn extended_controls_support_finite_subdivision_and_export_same_target_variants() {
    let (source, faces, edges) = fixture();
    for depth in [-0.25, 0.25] {
        let mut section = controls(depth);
        section.end_blend.row_spacing.clear();
        section.end_blend.tip_slope = 0.;
        section.end_blend.body_slope = 0.;
        for (name, spacing, pole) in [
            ("baseline", vec![], 0.375),
            ("extended", vec![], 0.375),
            ("supported", vec![0.5], 0.375),
            ("pole", vec![0.5], 0.625),
        ] {
            section.end_blend.pole = pole;
            let plan = if name == "baseline" {
                quad_profile_network::build_blended(&source, &faces, &edges, &section)
            } else {
                quad_profile_network::build_extended(
                    &source,
                    &faces,
                    &edges,
                    &quad_profile_network::ExtendedParams {
                        section: section.clone(),
                        shoulder_spacing: spacing,
                    },
                )
            }
            .unwrap();
            let cage = evaluate_reference(&plan).unwrap();
            validate(&cage).unwrap();
            let sub = mesh_model::plan(
                &cage,
                &Operation::Subdivide {
                    faces: cage.faces.keys().copied().collect(),
                },
            )
            .unwrap();
            let mesh = evaluate_reference(&sub).unwrap();
            validate(&mesh).unwrap();
            if let Ok(path) = std::env::var("MESH_EXTENDED_REVIEW_OUT") {
                let sign = if depth > 0. { "rib" } else { "channel" };
                let path = std::path::Path::new(&path);
                std::fs::write(
                    path.join(format!("{name}-{sign}-cage.json")),
                    serde_json::to_vec(&cage).unwrap(),
                )
                .unwrap();
                std::fs::write(
                    path.join(format!("{name}-{sign}.json")),
                    serde_json::to_vec(&mesh).unwrap(),
                )
                .unwrap();
            }
        }
    }
}
