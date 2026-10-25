use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

mod tangent_fixture {
    use super::*;
    use tangent_junction_patch::{Incoming, Params};
    pub(super) fn fixture(curved: bool) -> (PolyMesh, Vec<FaceId>) {
        let mut text = String::new();
        for y in 0..7 {
            for x in 0..7 {
                let z = if curved {
                    0.01 * ((x as f64 - 3.).powi(2) + (y as f64 - 3.).powi(2))
                } else {
                    0.
                };
                text.push_str(&format!("v {x} {y} {z}\n"));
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
        for (&id, f) in &mut mesh.faces {
            f.material = 7;
            f.shading = FaceShading::Smooth;
            f.corner_uvs = f
                .vertices
                .iter()
                .map(|v| {
                    let p = mesh.vertices[v];
                    [p[0] / 6., p[1] / 6.]
                })
                .collect();
            mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
            mesh.game_attributes.colors.insert(
                id,
                f.vertices
                    .iter()
                    .map(|v| {
                        let p = mesh.vertices[v];
                        [p[0] / 6., p[1] / 6., 0.25, 1.]
                    })
                    .collect(),
            );
        }
        let faces = mesh
            .faces
            .iter()
            .filter(|(_, f)| {
                f.vertices.iter().all(|v| {
                    let p = mesh.vertices[v];
                    p[0] >= 1. && p[0] <= 5. && p[1] >= 1. && p[1] <= 5.
                })
            })
            .map(|(&id, _)| id)
            .collect();
        (mesh, faces)
    }
    pub(super) fn params(curved: bool) -> Params {
        Params {
            base: generated_pole_patch::Params {
                boundary_anchor: [1., 1., if curved { 0.08 } else { 0. }],
                anchor_tolerance: 0.001,
                short_side: 4,
                pole_cell: [1, 1],
                max_distance: 1.,
                iterations: 4096,
                tolerance: 1e-5,
                reference: None,
            },
            incoming: vec![
                Incoming {
                    boundary_station: 2,
                    direction: [0., 1., 0.],
                    cross_section: [1., 0., 0.],
                },
                Incoming {
                    boundary_station: 6,
                    direction: [-1., 0., 0.],
                    cross_section: [0., 1., 0.],
                },
                Incoming {
                    boundary_station: 10,
                    direction: [0., -1., 0.],
                    cross_section: [-1., 0., 0.],
                },
            ],
            blend_extent: 1.,
            max_boundary_angle_radians: 0.5,
            allow_sheet_boundary: false,
        }
    }
}
mod shoulder_fixture {
    use super::*;
    pub(super) fn shoulder_fixture() -> (PolyMesh, Vec<EdgeId>, Vec<EdgeId>) {
        let (n, m) = (8usize, 12usize);
        let mut text = String::new();
        for (count, radius) in [(n, 1.), (m, 2.), (m, 3.)] {
            for i in 0..count {
                let angle = i as f64 * std::f64::consts::TAU / count as f64;
                text.push_str(&format!(
                    "v {} {} 0\n",
                    radius * angle.cos(),
                    radius * angle.sin()
                ));
            }
        }
        text.push_str("f 1 2 3 4 5 6 7 8\n");
        for i in 0..m {
            text.push_str(&format!(
                "f {} {} {} {}\n",
                n + i + 1,
                n + m + i + 1,
                n + m + (i + 1) % m + 1,
                n + (i + 1) % m + 1
            ));
        }
        let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
            .unwrap()
            .mesh;
        for (&id, f) in &mut mesh.faces {
            f.material = 7;
            mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
            mesh.game_attributes.colors.insert(
                id,
                f.vertices
                    .iter()
                    .map(|v| {
                        let p = mesh.vertices[v];
                        [(p[0] + 4.) / 8., (p[1] + 4.) / 8., 0.25, 1.]
                    })
                    .collect(),
            );
        }
        let ring = |radius: f32| {
            mesh.edges
                .iter()
                .filter(|(_, e)| {
                    e.vertices.iter().all(|v| {
                        let p = mesh.vertices[v];
                        ((p[0] * p[0] + p[1] * p[1]).sqrt() - radius).abs() < 1e-5
                    })
                })
                .map(|(&id, _)| id)
                .collect::<Vec<_>>()
        };
        let (a, b) = (ring(1.), ring(2.));
        (mesh, a, b)
    }
}

#[test]
fn actual_gpu_surface_topology_transitions_match_complete_reference_meshes() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "surface topology transitions adapter: {:?}; executor: {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    let (curved, selected) = tangent_fixture::fixture(true);
    let base = tangent_fixture::params(true).base;
    let generated = generated_pole_patch::build(&curved, &selected, &base).unwrap();
    let tangent =
        tangent_junction_patch::build(&curved, &selected, &tangent_fixture::params(true)).unwrap();
    let (rails, first, second) = shoulder_fixture::shoulder_fixture();
    let shoulder = controlled_shoulder_transition::build(
        &rails,
        &first,
        &second,
        &[],
        &controlled_shoulder_transition::Params {
            first_anchor: [1., 0., 0.],
            second_anchor: [2., 0., 0.],
            anchor_tolerance: 0.001,
            spacing: vec![0.35, 0.7],
            transition_row: 1,
            transition_starts: vec![1, 5],
            pole_bias: None,
            reference: None,
        },
    )
    .unwrap();
    for (name, source, plan) in [
        ("generated_pole_patch", &curved, generated),
        ("tangent_junction_patch", &curved, tangent),
        ("controlled_shoulder_transition", &rails, shoulder),
    ] {
        let expected = evaluate_reference(&plan).unwrap();
        let output = gpu.evaluate(&ctx, &plan).unwrap().finish(&ctx).unwrap();
        assert_eq!(
            output.mesh(),
            &expected,
            "complete mesh mismatch for {name}"
        );
        validate(output.mesh()).unwrap();
        let boundary = plan.vertex_roles.get("boundary");
        if let Some(boundary) = boundary {
            for v in boundary {
                assert_eq!(output.mesh().vertices[v], source.vertices[v]);
            }
        }
        for role in ["poles_3", "poles_5"] {
            assert_eq!(plan.vertex_roles[role].len(), 2);
        }
    }
}
