//! Independent review checks for chart orientation, signed depth and outlet scope.
use mesh_model::{authored_surface_profiles as paths, *};

fn source() -> PolyMesh {
    let mut obj = String::new();
    for y in -4..=4 {
        for x in -4..=4 {
            obj.push_str(&format!(
                "v {} {} {}\n",
                x * 2,
                y * 2,
                f64::from(x * x) / 32.
            ));
        }
    }
    for y in 0..8 {
        for x in 0..8 {
            let a = y * 9 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 10, a + 9));
        }
    }
    obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh
}

fn outlet() -> paths::FinishedParams {
    serde_json::from_value(serde_json::json!({
        "base": {
            "nodes": [{"position":[-8.,2.,0.],"radius":0.}, {"position":[2.,2.,0.],"radius":0.}],
            "paths": [{"nodes":[0,1],"closed":false}],
            "section": {"width":1.5,"floor_width":0.875,"depth":0.25,
                "wall_profile":[{"offset":0.3125,"depth":0.125}],
                "floor_collar":0.25,"shoulder_collar":0.5,"max_displacement":0.5},
            "turn_segments":2,"direction":[0.,0.,1.],
            "max_normal_angle_degrees":30.,"max_source_deviation":0.25
        },
        "interior":null,"junction":null,"endings":[],
        "outlets":[{"node":0,"tolerance":1e-7}]
    }))
    .unwrap()
}

fn rotate(p: [f64; 3]) -> [f64; 3] {
    [p[2], p[0], p[1]]
}

#[test]
fn actual_boundary_outlet_supports_rotated_charts_and_both_depth_signs() {
    for rotated in [false, true] {
        for sign in [-1., 1.] {
            let mut source = source();
            let mut params = outlet();
            let marked = source
                .edges
                .iter()
                .find_map(|(id, edge)| {
                    edge.vertices
                        .iter()
                        .all(|v| source.vertices[v][0] == 8.)
                        .then_some(*id)
                })
                .unwrap();
            source.edges.get_mut(&marked).unwrap().seam = true;
            source.edges.get_mut(&marked).unwrap().crease = 0.75;
            params.base.section.depth *= sign;
            params.base.section.wall_profile[0].depth *= sign;
            if rotated {
                for p in source.vertices.values_mut() {
                    *p = rotate(p.map(f64::from)).map(|v| v as f32);
                }
                for n in &mut params.base.nodes {
                    n.position = rotate(n.position);
                }
                params.base.direction = rotate(params.base.direction);
            }
            let faces = source.faces.keys().copied().collect::<Vec<_>>();
            let plan = paths::build_finished(&source, &faces, &params)
                .unwrap_or_else(|e| panic!("rotation={rotated}, sign={sign}: {e}"));
            let mesh = evaluate_reference(&plan).unwrap();
            validate(&mesh).unwrap();
            assert_eq!(mesh.edges[&marked], source.edges[&marked]);
            assert_eq!(
                mesh.vertices.len() as isize - mesh.edges.len() as isize
                    + mesh.faces.len() as isize,
                1
            );
            let joins = &plan.vertex_roles["outlet_joins"];
            assert_eq!(joins.len(), 2);
            for id in joins {
                assert_eq!(mesh.vertices[id], source.vertices[id]);
                assert!(plan.vertex_roles["shoulder_collar"].contains(id));
                assert!(
                    plan.edge_roles["shoulder_collar"]
                        .iter()
                        .any(|edge| mesh.edges[edge].vertices.contains(id))
                );
            }
            let mouth = &plan.vertex_roles["outlet_mouth"];
            assert!(mouth.len() > 2);
            for id in mouth {
                let p = mesh.vertices[id];
                let along = if rotated { p[2] } else { p[1] };
                assert!(
                    (0. ..=4.).contains(&along),
                    "mouth role includes remote rim: {p:?}"
                );
            }
            // Other rim vertices retain both their identity and exact positions.
            for (id, p) in &source.vertices {
                let (x, y) = if rotated { (p[1], p[2]) } else { (p[0], p[1]) };
                if (x.abs() == 8. || y.abs() == 8.) && !(x == -8. && y > 0. && y < 4.) {
                    assert_eq!(mesh.vertices[id], *p);
                }
            }
        }
    }
}
