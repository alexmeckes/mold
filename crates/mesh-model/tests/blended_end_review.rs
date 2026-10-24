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
#[test]
fn refined_end_caps_preserve_fields_and_support_finite_subdivision() {
    let (source, faces, edges) = fixture();
    for depth in [-0.25, 0.25] {
        let mut p = controls(depth);
        p.end_blend.row_spacing = vec![];
        p.end_blend.tip_slope = 0.;
        p.end_blend.body_slope = 0.;
        let new_plan = quad_profile_network::build_blended(&source, &faces, &edges, &p).unwrap();
        let out = evaluate_reference(&new_plan).unwrap();
        validate(&out).unwrap();
        assert_eq!(new_plan.vertex_roles["end_grid_controls"].len(), 8);
        for (id, f) in source.faces.iter().filter(|(id, _)| !faces.contains(id)) {
            assert_eq!(&out.faces[id], f);
            assert_eq!(out.game_attributes.uv1[id], source.game_attributes.uv1[id]);
            assert_eq!(
                out.game_attributes.colors[id],
                source.game_attributes.colors[id]
            );
            for v in &f.vertices {
                assert_eq!(out.vertices[v], source.vertices[v]);
            }
        }
        let subdivide = |m: &PolyMesh| {
            let p = plan(
                m,
                &Operation::Subdivide {
                    faces: m.faces.keys().copied().collect(),
                },
            )
            .unwrap();
            let result = evaluate_reference(&p).unwrap();
            validate(&result).unwrap();
            result
        };
        let evaluated = subdivide(&out);
        if let Ok(path) = std::env::var("MESH_END_REVIEW_OUT") {
            let dir = std::path::Path::new(&path);
            let sign = if depth > 0. { "rib" } else { "channel" };
            std::fs::write(
                dir.join(format!("new-{sign}-0-rows.json")),
                serde_json::to_vec(&evaluated).unwrap(),
            )
            .unwrap();
            std::fs::write(
                dir.join(format!("new-{sign}-cage.json")),
                serde_json::to_vec(&out).unwrap(),
            )
            .unwrap();
            for rows in [vec![], vec![0.5]] {
                let mut old = p.clone();
                old.end_blend.row_spacing = rows.clone();
                let old =
                    quad_profile_network::build_curved(&source, &faces, &edges, &old).unwrap();
                let old = evaluate_reference(&old).unwrap();
                let evaluated = subdivide(&old);
                std::fs::write(
                    dir.join(format!("old-{sign}-{}-rows.json", rows.len())),
                    serde_json::to_vec(&evaluated).unwrap(),
                )
                .unwrap();
            }
        }
    }
}

#[test]
fn inset_rows_build_valid_cages_but_finite_subdivision_keeps_precision_bound() {
    let (source, faces, edges) = fixture();
    for depth in [-0.25, 0.25] {
        let mut p = controls(depth);
        p.end_blend.row_spacing = vec![0.5];
        p.end_blend.tip_slope = 0.;
        p.end_blend.body_slope = 0.;
        let built = quad_profile_network::build_blended(&source, &faces, &edges, &p).unwrap();
        let mesh = evaluate_reference(&built).unwrap();
        validate(&mesh).unwrap();
        assert_eq!(built.output_roles["end_blend_rows"].len(), 28);
        assert_eq!(built.output_roles["end_blend_core"].len(), 20);
        let error = plan(
            &mesh,
            &Operation::Subdivide {
                faces: mesh.faces.keys().copied().collect(),
            },
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("source-edge-relative f32 error bound"),
            "{error}"
        );
    }
}
