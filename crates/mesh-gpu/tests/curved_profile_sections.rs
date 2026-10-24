//! Actual-adapter recipe parity for authored wall sections and sampled end blends.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    quad_profile_network::{Cap, CurvedParams, EndBlend, Params, RefinedParams, WallKnot},
    *,
};
fn fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
    let mut text = String::new();
    for y in [-4.875, -3.875, -2.875, -1.875, -1.1875] {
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
    let ids: Vec<_> = [[0., -2.875, 0.], [0., -1.875, 0.]]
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

#[test]
fn actual_gpu_curved_profiles_match_reference_for_signed_depths() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("curved profile actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (mesh, faces, edges) = fixture();
    for depth in [0.25, -0.25] {
        for row_spacing in [vec![], vec![0.25], vec![0.25, 0.5]] {
            let params = CurvedParams {
                refined: RefinedParams {
                    profile: Params {
                        width: 0.3125,
                        floor_width: 0.25,
                        depth,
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
                    depth: depth * 0.75,
                }],
                end_blend: EndBlend {
                    row_spacing,
                    body_slope: 0.,
                    tip_slope: 0.,
                    pole: 0.375,
                },
            };
            let recipe = plan(
                &mesh,
                &Operation::QuadProfileNetworkCurved {
                    faces: faces.clone(),
                    edges: edges.clone(),
                    params,
                },
            )
            .unwrap();
            let reference = evaluate_reference(&recipe).unwrap();
            let gpu = executor
                .evaluate(&ctx, &recipe)
                .unwrap()
                .finish(&ctx)
                .unwrap();
            assert_eq!(gpu.mesh(), &reference);
            validate(gpu.mesh()).unwrap();
            assert!(reference.faces.values().all(|f| f.vertices.len() == 4));
            assert_eq!(recipe.vertex_roles["cap_poles"].len(), 4);
            assert!(
                reference
                    .vertices
                    .values()
                    .all(|p| f64::from(p[2]).abs() <= depth.abs())
            );
        }
    }
}
