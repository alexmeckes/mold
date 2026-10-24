//! Actual adapter validation of detailing first, then directional shelling.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::directional_quad_shell::DirectionalQuadShellParams;
use mesh_model::variable_shell::ShellPlacement;
use mesh_model::*;
use std::collections::BTreeMap;

fn curved_fixture() -> (PolyMesh, Vec<FaceId>, Vec<EdgeId>) {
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
fn refined_params() -> mesh_model::quad_profile_network::RefinedParams {
    mesh_model::quad_profile_network::RefinedParams {
        profile: mesh_model::quad_profile_network::Params {
            width: 0.3125,
            floor_width: 0.25,
            depth: 0.25,
            support: vec![],
            max_displacement: 0.3,
            stations: vec![],
            cap: mesh_model::quad_profile_network::Cap::Taper { length: 0.25 },
        },
        floor_collar: 0.0625,
        shoulder_collar: 0.03125,
        cap_pole: Some(0.5),
    }
}

fn execute(ctx: &GpuContext, executor: &GpuModelExecutor, recipe: &OperationPlan) -> PolyMesh {
    let reference = evaluate_reference(recipe).unwrap();
    let actual = executor.evaluate(ctx, recipe).unwrap().finish(ctx).unwrap();
    assert_eq!(actual.mesh(), &reference);
    assert!(actual.stats().constructed_vertices > 0);
    validate(actual.mesh()).unwrap();
    reference
}
#[test]
fn actual_gpu_curved_detail_then_shell_matches_reference_with_closed_oriented_topology() {
    use mesh_model::quad_profile_network::{self, CurvedParams, EndBlend, WallKnot};
    let ctx = GpuContext::new().unwrap();
    eprintln!("directional shell actual adapter: {:?}", ctx.adapter_info());
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (source, faces, edges) = curved_fixture();
    for sign in [-1., 1.] {
        let mut refined = refined_params();
        refined.cap_pole = None;
        refined.floor_collar = 0.09375;
        refined.profile.depth *= sign;
        let profile = quad_profile_network::build_curved(
            &source,
            &faces,
            &edges,
            &CurvedParams {
                refined,
                wall_profile: vec![WallKnot {
                    offset: 0.03125,
                    depth: sign * 0.1875,
                }],
                end_blend: EndBlend {
                    row_spacing: vec![0.5],
                    tip_slope: 0.,
                    body_slope: 0.,
                    pole: 0.375,
                },
            },
        )
        .unwrap();
        let detailed = execute(&ctx, &executor, &profile);
        assert!(
            detailed
                .vertices
                .values()
                .any(|p| f64::from(p[2]) * sign > 0.24)
        );
        for placement in [
            ShellPlacement::Inward,
            ShellPlacement::Outward,
            ShellPlacement::Centered,
        ] {
            let recipe = plan(
                &detailed,
                &Operation::DirectionalQuadShell {
                    faces: detailed.faces.keys().copied().collect(),
                    params: DirectionalQuadShellParams {
                        thickness: 0.0625,
                        placement,
                        direction: [0., 0., 1.],
                    },
                },
            )
            .unwrap();
            let actual = execute(&ctx, &executor, &recipe);
            assert_eq!(recipe.output_roles["front"].len(), detailed.faces.len());
            assert_eq!(recipe.output_roles["back"].len(), detailed.faces.len());
            let mut incidence = BTreeMap::<[VertexId; 2], (usize, i32)>::new();
            for f in actual.faces.values() {
                assert_eq!(f.vertices.len(), 4);
                for (i, j) in f.boundary_corner_pairs().unwrap() {
                    let mut pair = [f.vertices[i], f.vertices[j]];
                    let sign = if pair[0] < pair[1] { 1 } else { -1 };
                    pair.sort();
                    let n = incidence.entry(pair).or_default();
                    n.0 += 1;
                    n.1 += sign;
                }
            }
            assert!(incidence.values().all(|&n| n == (2, 0)));
            assert_eq!(
                actual.vertices.len() as isize - actual.edges.len() as isize
                    + actual.faces.len() as isize,
                2
            );
            for (&a, &b) in recipe.vertex_roles["front"]
                .iter()
                .zip(&recipe.vertex_roles["back"])
            {
                let [front, back] = [actual.vertices[&a], actual.vertices[&b]];
                assert_eq!(front[0], back[0]);
                assert_eq!(front[1], back[1]);
                assert!((front[2] - back[2] - 0.0625).abs() < 2e-7);
            }
        }
    }
}
