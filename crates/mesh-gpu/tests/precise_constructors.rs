//! Independent represented-volume checks and actual-device construction coverage.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    QuadDiagonal,
    precise::{self, PreciseMeshV1, PreciseOperationPlanV1, constructors, profile_solid},
};
use std::collections::BTreeMap;

fn profile(radius: f64, hole: bool) -> profile_solid::ProfileSource {
    serde_json::from_value(serde_json::json!({
        "outer":[[-radius,-radius],[radius,-radius],[radius,radius],[-radius,radius]],
        "holes":if hole { vec![serde_json::json!({"name":"bore",
            "points":[[-0.25,-0.25],[-0.25,0.25],[0.25,0.25],[0.25,-0.25]]})] } else {vec![]},
        "material":7,"shading":"flat","uv1":true,
        "colors":vec![[0.25,0.5,0.75,1.];if hole {8} else {4}]
    }))
    .unwrap()
}

fn volume(mesh: &PreciseMeshV1) -> f64 {
    mesh.faces
        .values()
        .map(|f| {
            let triangles = match (f.vertices.len(), f.quad_diagonal) {
                (3, _) => vec![[0, 1, 2]],
                (4, Some(QuadDiagonal::OneThree)) => vec![[0, 1, 3], [1, 2, 3]],
                (4, _) => vec![[0, 1, 2], [0, 2, 3]],
                _ => panic!("constructor must emit triangles or quads"),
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

fn verify(
    plan: &PreciseOperationPlanV1,
    expected_volume: Option<f64>,
    closed: bool,
    ctx: Option<&GpuContext>,
) -> PreciseMeshV1 {
    let reference = precise::execute_reference(plan).unwrap();
    let actual = if let Some(ctx) = ctx {
        let executor = GpuModelExecutor::new(ctx).unwrap();
        let (actual, stats) = executor.execute_precise_with_stats(ctx, plan).unwrap();
        assert_eq!(stats.constructed_vertices, plan.positions.len());
        assert_eq!(
            stats.geometry_readback_bytes,
            (plan.positions.len() * 24) as u64
        );
        assert!(stats.plan_bytes > 0 && stats.output_bytes > 0);
        actual
    } else {
        reference.clone()
    };
    assert_eq!(
        serde_json::to_vec(&actual).unwrap(),
        serde_json::to_vec(&reference).unwrap()
    );
    precise::validate(&actual).unwrap();
    if let Some(expected) = expected_volume {
        assert!(
            (volume(&actual) - expected).abs() < 2e-6,
            "represented volume {} != {expected}",
            volume(&actual)
        );
    }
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
            .all(|p| { (!closed && p.len() == 1) || (p.len() == 2 && p[0] == [p[1][1], p[1][0]]) })
    );
    assert_eq!(actual.game_attributes.colors.len(), actual.faces.len());
    assert_eq!(actual.game_attributes.uv1.len(), actual.faces.len());
    assert_eq!(plan.output_roles["faces"].len(), actual.faces.len());
    actual
}

fn exercise(ctx: Option<&GpuContext>) {
    let empty = PreciseMeshV1::default();
    // A rectangular radial section has a polygonal-annulus volume. This oracle
    // uses the angular sector area rather than the generated triangle soup.
    for angle in [180_f64, 360.] {
        let source = serde_json::from_value(serde_json::json!({
            "points":[[1.,0.],[2.,0.],[2.,3.],[1.,3.]],
            "material":7,"shading":"flat","uv1":true,
            "colors":vec![[0.25,0.5,0.75,1.];4]
        }))
        .unwrap();
        let n = 12;
        let plan = constructors::revolve(
            &empty,
            &source,
            &constructors::RevolveParams {
                angle_degrees: angle,
                segments: n,
            },
        )
        .unwrap();
        let expected = 0.5 * f64::from(n) * (angle.to_radians() / f64::from(n)).sin() * 3. * 3.;
        verify(&plan, Some(expected), true, ctx);
    }
    // Axis contact must use shared poles, not coincident rings of vertices.
    let axis_source = serde_json::from_value(serde_json::json!({
        "points":[[0.,0.],[1.,0.],[1.,2.],[0.,2.]],
        "material":7,"shading":"flat","uv1":true,
        "colors":vec![[0.25,0.5,0.75,1.];4]
    }))
    .unwrap();
    let plan = constructors::revolve(
        &empty,
        &axis_source,
        &constructors::RevolveParams {
            angle_degrees: 360.,
            segments: 12,
        },
    )
    .unwrap();
    let mesh = verify(
        &plan,
        Some(12. * (std::f64::consts::TAU / 12.).sin()),
        true,
        ctx,
    );
    assert_eq!(
        mesh.vertices
            .values()
            .filter(|p| p[0] == 0. && p[1] == 0.)
            .count(),
        2
    );

    let plan = constructors::profile_sweep(
        &empty,
        &profile(1., true),
        &constructors::SweepParams {
            path: vec![[0., 0., 0.], [0., 0., 1.], [0., 0., 3.]],
            up: [0., 1., 0.],
            cap_ends: true,
        },
    )
    .unwrap();
    verify(&plan, Some((4. - 0.25) * 3.), true, ctx);

    // A square frustum has area quadratic in height; Simpson's rule is exact.
    let plan = constructors::loft(
        &empty,
        &constructors::LoftSource {
            sections: vec![profile(1., true), profile(2., true)],
        },
        &constructors::LoftParams {
            heights: vec![0., 3.],
            cap_ends: true,
        },
    )
    .unwrap();
    verify(
        &plan,
        Some(3. / 6. * (4. + 4. * 9. + 16.) - 0.25 * 3.),
        true,
        ctx,
    );

    // Uncapped constructors retain outer/bore sheets and named end boundaries.
    let uncapped_sweep = constructors::profile_sweep(
        &empty,
        &profile(1., true),
        &constructors::SweepParams {
            path: vec![[0., 0., 0.], [0., 0., 3.]],
            up: [0., 1., 0.],
            cap_ends: false,
        },
    )
    .unwrap();
    let uncapped_loft = constructors::loft(
        &empty,
        &constructors::LoftSource {
            sections: vec![profile(1., true), profile(2., true)],
        },
        &constructors::LoftParams {
            heights: vec![0., 3.],
            cap_ends: false,
        },
    )
    .unwrap();
    for plan in [uncapped_sweep, uncapped_loft] {
        verify(&plan, None, false, ctx);
        assert_eq!(plan.output_roles["faces"].len(), 8);
        assert!(plan.output_roles["start_cap"].is_empty());
        assert!(plan.output_roles["end_cap"].is_empty());
        assert_eq!(plan.edge_roles["start"].len(), 8);
        assert_eq!(plan.edge_roles["end"].len(), 8);
    }

    // Disconnected uncapped loops must retain their authored nesting after
    // compensated decoding; face altitudes alone cannot bound wall clearance.
    let radius = 1.123456789012345f64;
    let thin_profile = |inner: f64| {
        let mut source = profile(radius, true);
        source.holes[0].points = vec![
            [-inner, -inner],
            [-inner, inner],
            [inner, inner],
            [inner, -inner],
        ];
        source
    };
    let params = constructors::SweepParams {
        path: vec![[0., 0., 0.], [0., 0., 3.]],
        up: [0., -1., 0.],
        cap_ends: false,
    };
    assert!(
        constructors::profile_sweep(
            &empty,
            &thin_profile(f64::from_bits(radius.to_bits() - 1)),
            &params,
        )
        .unwrap_err()
        .to_string()
        .contains("authored-clearance")
    );
    let inner = radius - 1e-4;
    let plan = constructors::profile_sweep(&empty, &thin_profile(inner), &params).unwrap();
    let mesh = verify(&plan, None, false, ctx);
    for (role, expected) in [("outer_walls", radius), ("hole_walls.bore", inner)] {
        for id in &plan.output_roles[role] {
            for vertex in &mesh.faces[id].vertices {
                let p = mesh.vertices[vertex];
                assert!((p[0].abs() - expected).abs() < 1e-10);
                assert!((p[1].abs() - expected).abs() < 1e-10);
            }
        }
    }

    let source = serde_json::from_value(serde_json::json!({
        "points":[[-1.,0.],[0.,0.],[1.,0.]],
        "material":7,"shading":"flat","uv1":true,
        "colors":vec![[0.25,0.5,0.75,1.];3]
    }))
    .unwrap();
    let plan = constructors::open_sweep(
        &empty,
        &source,
        &constructors::OpenSweepParams {
            path: vec![[0., 0., 0.], [0., 0., 3.]],
            up: [0., 1., 0.],
        },
    )
    .unwrap();
    let sheet = verify(&plan, None, false, ctx);
    assert_eq!(sheet.faces.len(), 2);
    let shell = precise::plan_quad_shell(
        &sheet,
        &plan.output_roles["faces"],
        &serde_json::from_value(serde_json::json!({"thickness":0.125,"placement":"outward"}))
            .unwrap(),
    )
    .unwrap();
    let reference = precise::execute_reference(&shell).unwrap();
    assert!((volume(&reference) - 0.75).abs() < 2e-6);
    if let Some(ctx) = ctx {
        let actual = GpuModelExecutor::new(ctx)
            .unwrap()
            .execute_precise_with_stats(ctx, &shell)
            .unwrap()
            .0;
        assert_eq!(
            serde_json::to_vec(&actual).unwrap(),
            serde_json::to_vec(&reference).unwrap()
        );
    }
}

#[test]
fn precise_constructor_reference_oracles() {
    exercise(None);
}

#[test]
fn precise_constructor_actual_device_matches_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("precise constructors adapter: {:?}", ctx.adapter_info());
    exercise(Some(&ctx));
}
