//! Device execution and independent volumes for precise joined detailing.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    ProfileStation, QuadDiagonal,
    precise::{
        self, PreciseMeshV1, PreciseOperationPlanV1,
        profile_solid::{self, ProfileSource},
        solid_detail::{self, Params, Profile, RimBoundary, RimChamferParams},
    },
};
use std::collections::BTreeMap;

fn source(translation: [f64; 2], hollow: bool) -> PreciseOperationPlanV1 {
    profile_solid::build(
        &PreciseMeshV1::default(),
        &ProfileSource {
            outer: [[-3., -2.], [3., -2.], [3., 2.], [-3., 2.]]
                .map(|p| [p[0] + translation[0], p[1] + translation[1]])
                .to_vec(),
            holes: vec![],
            detail_roles: true,
            material: 7,
            shading: Default::default(),
            colors: Some(vec![[0.25, 0.5, 0.75, 1.]; 4]),
            uv1: true,
        },
        &if hollow {
            profile_solid::Params::Hollow {
                wall: 0.5,
                floor: 0.5,
                stations: vec![
                    ProfileStation {
                        height: 0.,
                        offset: 0.,
                    },
                    ProfileStation {
                        height: 3.,
                        offset: 0.,
                    },
                ],
            }
        } else {
            profile_solid::Params::Draft {
                height: 3.,
                top_offset: 0.,
            }
        },
    )
    .unwrap()
}

fn volume(mesh: &PreciseMeshV1) -> f64 {
    let mut sum = 0.;
    for f in mesh.faces.values() {
        let triangles = match (f.vertices.len(), f.quad_diagonal) {
            (3, _) => vec![[0, 1, 2]],
            (4, Some(QuadDiagonal::OneThree)) => vec![[0, 1, 3], [1, 2, 3]],
            (4, _) => vec![[0, 1, 2], [0, 2, 3]],
            _ => panic!("precise detailing must emit triangles/quads"),
        };
        for triangle in triangles {
            let [a, b, c] = triangle.map(|i| mesh.vertices[&f.vertices[i]]);
            sum += (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.;
        }
    }
    sum
}

fn verify(plan: &PreciseOperationPlanV1, expected_volume: f64, ctx: Option<&GpuContext>) {
    let expected = precise::execute_reference(plan).unwrap();
    let actual = if let Some(ctx) = ctx {
        let executor = GpuModelExecutor::new(ctx).unwrap();
        let (mesh, stats) = executor.execute_precise_with_stats(ctx, plan).unwrap();
        assert_eq!(stats.constructed_vertices, plan.positions.len());
        assert_eq!(
            stats.geometry_readback_bytes,
            (plan.positions.len() * 24) as u64
        );
        assert!(stats.plan_bytes > 0 && stats.output_bytes > 0);
        mesh
    } else {
        expected.clone()
    };
    assert_eq!(
        serde_json::to_vec(&actual).unwrap(),
        serde_json::to_vec(&expected).unwrap()
    );
    assert!(
        (volume(&actual) - expected_volume).abs() < 2e-6,
        "volume {} expected {expected_volume}",
        volume(&actual)
    );
    precise::validate(&actual).unwrap();
    let mut incidence = BTreeMap::new();
    for face in actual.faces.values() {
        for (a, b) in face.boundary_corner_pairs().unwrap() {
            let mut pair = [face.vertices[a], face.vertices[b]];
            pair.sort();
            *incidence.entry(pair).or_insert(0) += 1;
        }
        assert_eq!(face.material, 7);
    }
    assert!(incidence.values().all(|n| *n == 2));
    assert_eq!(actual.faces.len(), actual.game_attributes.colors.len());
    assert_eq!(actual.faces.len(), actual.game_attributes.uv1.len());
    assert!(plan.authored_anchors.is_empty());
    assert!(!plan.output_roles["chamfer"].is_empty());
    for (id, p) in &plan.source.vertices {
        if !plan.positions.iter().any(|recipe| recipe.vertex == *id)
            && let Some(q) = actual.vertices.get(id)
        {
            assert_eq!(p.map(f64::to_bits), q.map(f64::to_bits));
        }
    }
}

fn exercise(ctx: Option<&GpuContext>) {
    let width: f64 = 0.1;
    for translation in [[0., 0.], [0.1, 1. / 7.]] {
        let base = source(translation, false);
        let profile = Profile {
            points: [[-1., -0.5], [1., -0.5], [1., 0.5], [-1., 0.5]]
                .map(|p| [p[0] + translation[0], p[1] + translation[1], 3.])
                .to_vec(),
        };
        // Integrals of the rectangular cross-sections of each 45-degree chamfer.
        let cut_bevel = 3. * width.powi(2) + 4. * width.powi(3) / 3.;
        let pad_bevel = 3. * width.powi(2) - 4. * width.powi(3) / 3.;
        for (params, expected) in [
            (
                Params::Pocket {
                    depth: 1.,
                    chamfer: width,
                },
                72. - 2. - cut_bevel,
            ),
            (Params::Through { chamfer: width }, 72. - 6. - cut_bevel),
            (
                Params::Pad {
                    height: 1.,
                    chamfer: width,
                },
                72. + 2. - pad_bevel,
            ),
        ] {
            let exit = if matches!(params, Params::Through { .. }) {
                base.output_roles["bottom"].as_slice()
            } else {
                &[]
            };
            let plan = solid_detail::plan(
                &base.topology,
                &base.output_roles["top"],
                exit,
                &profile,
                &params,
            )
            .unwrap();
            verify(&plan, expected, ctx);
        }
        let base = source(translation, true);
        for (boundary, removed) in [
            (
                RimBoundary::Outer,
                10. * width.powi(2) - 4. * width.powi(3) / 3.,
            ),
            (
                RimBoundary::Inner,
                8. * width.powi(2) + 4. * width.powi(3) / 3.,
            ),
        ] {
            let plan = solid_detail::plan_rim_chamfer(
                &base.topology,
                &base.output_roles["rim.ring_0"],
                &RimChamferParams { width, boundary },
            )
            .unwrap();
            verify(&plan, 34.5 - removed, ctx);
        }
    }
}

#[test]
fn precise_solid_details_reference_geometry() {
    exercise(None)
}

#[test]
fn precise_solid_details_actual_device_matches_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("precise detailing adapter: {:?}", ctx.adapter_info());
    exercise(Some(&ctx));
}
