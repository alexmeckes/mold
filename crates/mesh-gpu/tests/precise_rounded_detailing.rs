//! Actual-device execution plus independent sampled cross-section integrals.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    QuadDiagonal,
    precise::{
        self, PreciseMeshV1, PreciseOperationPlanV1,
        profile_solid::{self, ProfileSource},
        rounded_detail::{self, Params, Profile, RimFilletParams},
        solid_detail::RimBoundary,
    },
};
use std::collections::BTreeMap;

fn source(hollow: bool) -> PreciseOperationPlanV1 {
    let profile: ProfileSource = serde_json::from_value(serde_json::json!({
        "outer":[[-3.,-2.],[3.,-2.],[3.,2.],[-3.,2.]],"holes":[],"detail_roles":true,
        "material":7,"shading":"flat","colors":vec![[0.25,0.5,0.75,1.];4],"uv1":true
    }))
    .unwrap();
    let params = serde_json::from_value(if hollow {
        serde_json::json!({"kind":"hollow","wall":0.5,"floor":0.5,
            "stations":[{"height":0.,"offset":0.},{"height":3.,"offset":0.}]})
    } else {
        serde_json::json!({"kind":"draft","height":3.,"top_offset":0.})
    })
    .unwrap();
    profile_solid::build(&PreciseMeshV1::default(), &profile, &params).unwrap()
}

fn volume(mesh: &PreciseMeshV1) -> f64 {
    mesh.faces
        .values()
        .map(|f| {
            let triangles = match (f.vertices.len(), f.quad_diagonal) {
                (3, _) => vec![[0, 1, 2]],
                (4, Some(QuadDiagonal::OneThree)) => vec![[0, 1, 3], [1, 2, 3]],
                (4, _) => vec![[0, 1, 2], [0, 2, 3]],
                _ => panic!("rounded construction emits triangles/quads"),
            };
            triangles
                .into_iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| mesh.vertices[&f.vertices[i]]);
                    (a[0] * (b[1] * c[2] - b[2] * c[1])
                        + a[1] * (b[2] * c[0] - b[0] * c[2])
                        + a[2] * (b[0] * c[1] - b[1] * c[0]))
                        / 6.
                })
                .sum::<f64>()
        })
        .sum()
}

fn integral(rows: &[[f64; 2]], area: impl Fn(f64) -> f64) -> f64 {
    rows.windows(2)
        .map(|p| {
            (p[1][1] - p[0][1]).abs()
                * (area(p[0][0]) + 4. * area((p[0][0] + p[1][0]) / 2.) + area(p[1][0]))
                / 6.
        })
        .sum()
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
        "{} != {expected_volume}",
        volume(&actual)
    );
    precise::validate(&actual).unwrap();
    let mut incidence = BTreeMap::new();
    for f in actual.faces.values() {
        assert_eq!(f.material, 7);
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let pair = [f.vertices[a], f.vertices[b]];
            let mut key = pair;
            key.sort();
            incidence.entry(key).or_insert_with(Vec::new).push(pair);
        }
    }
    assert!(
        incidence
            .values()
            .all(|p| p.len() == 2 && p[0] == [p[1][1], p[1][0]])
    );
    assert_eq!(actual.game_attributes.colors.len(), actual.faces.len());
    assert_eq!(actual.game_attributes.uv1.len(), actual.faces.len());
    assert!(!plan.output_roles["fillet"].is_empty());
    assert_eq!(
        plan.output_roles["corner_patch"].is_empty(),
        !plan.vertex_roles.contains_key("opening")
    );
    for (id, p) in &plan.source.vertices {
        if !plan.positions.iter().any(|recipe| recipe.vertex == *id)
            && let Some(q) = actual.vertices.get(id)
        {
            assert_eq!(p.map(f64::to_bits), q.map(f64::to_bits));
        }
    }
}

fn exercise(ctx: Option<&GpuContext>) {
    let n = 4;
    let radius: f64 = 0.1;
    let base_radius: f64 = 0.075;
    let base = source(false);
    for corner_radius in [0.25, 0.5] {
        let profile = Profile {
            points: vec![
                [-1., -0.5, 3.],
                [1., -0.5, 3.],
                [1., 0.5, 3.],
                [-1., 0.5, 3.],
            ],
            corner_radius,
            corner_segments: n,
        };
        let area = |d: f64| {
            (2. + 2. * d) * (1. + 2. * d)
                - (4. - 2. * f64::from(n) * (std::f64::consts::FRAC_PI_2 / f64::from(n)).sin())
                    * (corner_radius + d).powi(2)
        };
        for kind in [0, 1, 2] {
            let params = match kind {
                0 => Params::Pocket {
                    depth: 1.,
                    rim_radius: radius,
                    base_radius,
                    segments: n,
                },
                1 => Params::Through {
                    rim_radius: radius,
                    segments: n,
                },
                _ => Params::Pad {
                    height: 1.,
                    rim_radius: radius,
                    base_radius,
                    segments: n,
                },
            };
            let mut rows = vec![];
            let first = if kind == 2 { base_radius } else { radius };
            for j in 0..=n {
                let angle = f64::from(j) * std::f64::consts::FRAC_PI_2 / f64::from(n);
                rows.push([first * (1. - angle.sin()), first * (1. - angle.cos())]);
            }
            let last = if kind == 0 {
                base_radius
            } else if kind == 2 {
                radius
            } else {
                0.
            };
            if kind == 1 {
                rows.push([0., 3.]);
            } else {
                for j in 0..=n {
                    let angle = f64::from(j) * std::f64::consts::FRAC_PI_2 / f64::from(n);
                    rows.push([-last * (1. - angle.cos()), 1. - last + last * angle.sin()]);
                }
            }
            let delta = integral(&rows, area) * if kind == 2 { 1. } else { -1. };
            let exit = if kind == 1 {
                base.output_roles["bottom"].as_slice()
            } else {
                &[]
            };
            let plan = rounded_detail::plan(
                &base.topology,
                &base.output_roles["top"],
                exit,
                &profile,
                &params,
            )
            .unwrap();
            verify(&plan, 72. + delta, ctx);
            assert_eq!(
                plan.vertex_roles["opening"].len(),
                if corner_radius == 0.5 {
                    4 * n + 2
                } else {
                    4 * (n + 1)
                } as usize
            );
        }
    }
    let base = source(true);
    for boundary in [RimBoundary::Outer, RimBoundary::Inner] {
        let mut rows = vec![];
        for j in 0..=n {
            let angle = f64::from(j) * std::f64::consts::FRAC_PI_2 / f64::from(n);
            rows.push([radius * (1. - angle.cos()), radius * (1. - angle.sin())]);
        }
        let outer = matches!(boundary, RimBoundary::Outer);
        let removed = integral(&rows, |d| {
            if outer {
                20. * d - 4. * d * d
            } else {
                16. * d + 4. * d * d
            }
        });
        let plan = rounded_detail::plan_rim_fillet(
            &base.topology,
            &base.output_roles["rim.ring_0"],
            &RimFilletParams {
                radius,
                segments: n,
                boundary,
            },
        )
        .unwrap();
        verify(&plan, 34.5 - removed, ctx);
    }
}

#[test]
fn rounded_detail_reference_geometry() {
    exercise(None);
}

#[test]
fn rounded_detail_actual_device_matches_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("rounded detailing adapter: {:?}", ctx.adapter_info());
    exercise(Some(&ctx));
}
