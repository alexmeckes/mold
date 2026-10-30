//! Actual configured-executor construction, with independent volume expectations.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    ProfileStation, QuadDiagonal,
    precise::{
        self, PreciseMeshV1,
        profile_solid::{self, Params, ProfileHole, ProfileSource},
    },
};

fn source() -> ProfileSource {
    ProfileSource {
        outer: vec![
            [0., 0.],
            [12., 0.],
            [12., 8.],
            [8., 8.],
            [8., 10.],
            [0., 10.],
        ],
        holes: vec![ProfileHole {
            name: "slot".into(),
            points: vec![[3., 3.], [3., 5.], [6., 5.], [6., 3.]],
        }],
        material: 3,
        shading: Default::default(),
        colors: Some((0..10).map(|i| [i as f32 / 10., 0.5, 0.75, 1.]).collect()),
        uv1: true,
        detail_roles: false,
    }
}
fn stations(changed: bool) -> Vec<ProfileStation> {
    [
        (0., 0.),
        (3., if changed { 0.25 } else { 0.375 }),
        (3., 0.625),
        (if changed { 4. } else { 3.5 }, 0.625),
    ]
    .into_iter()
    .map(|(height, offset)| ProfileStation { height, offset })
    .collect()
}
fn volume(mesh: &PreciseMeshV1) -> f64 {
    let mut total = 0.;
    for f in mesh.faces.values() {
        let triangles = match (f.vertices.len(), f.quad_diagonal) {
            (3, _) => vec![[0, 1, 2]],
            (4, Some(QuadDiagonal::OneThree)) => vec![[0, 1, 3], [1, 2, 3]],
            (4, _) => vec![[0, 1, 2], [0, 2, 3]],
            _ => panic!("constructor must emit triangles/quads"),
        };
        for t in triangles {
            let [a, b, c] = t.map(|i| mesh.vertices[&f.vertices[i]]);
            total += (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.;
        }
    }
    total
}
fn check(ctx: Option<&GpuContext>) {
    let cases = [
        (
            Params::Draft {
                height: 3.,
                top_offset: 0.375,
            },
            348.375,
        ),
        (
            Params::Stepped {
                stations: stations(false),
            },
            418.25,
        ),
        (
            Params::Hollow {
                wall: 0.5,
                floor: 0.5,
                stations: stations(false),
            },
            134.84375,
        ),
        (
            Params::Hollow {
                wall: 0.625,
                floor: 0.5,
                stations: stations(true),
            },
            171.6875,
        ),
        (
            Params::Hollow {
                wall: 0.5,
                floor: 0.,
                stations: stations(false),
            },
            94.5,
        ),
    ];
    for (params, expected_volume) in cases {
        // Additional translated fixture proves authored profile coordinates are
        // not silently widened from an ordinary f32 profile.
        for translation in [[0., 0.], [0.1, 1. / 7.]] {
            let mut profile = source();
            for p in profile
                .outer
                .iter_mut()
                .chain(profile.holes.iter_mut().flat_map(|h| h.points.iter_mut()))
            {
                for k in 0..2 {
                    p[k] += translation[k];
                }
            }
            let plan = profile_solid::build(&PreciseMeshV1::default(), &profile, &params).unwrap();
            assert!(plan.source.vertices.is_empty());
            assert_eq!(plan.authored_anchors.len(), plan.positions.len());
            let expected = precise::execute_reference(&plan).unwrap();
            let actual = if let Some(ctx) = ctx {
                let executor = GpuModelExecutor::new(ctx).unwrap();
                let (mesh, stats) = executor.execute_precise_with_stats(ctx, &plan).unwrap();
                assert_eq!(stats.constructed_vertices, plan.positions.len());
                assert_eq!(
                    stats.geometry_readback_bytes,
                    (plan.positions.len() * 24) as u64
                );
                mesh
            } else {
                expected.clone()
            };
            assert_eq!(actual, expected);
            assert!(
                (volume(&actual) - expected_volume).abs() < 2e-6,
                "volume {} expected {}",
                volume(&actual),
                expected_volume
            );
            assert_eq!(actual.faces.len(), actual.game_attributes.colors.len());
            assert_eq!(actual.faces.len(), actual.game_attributes.uv1.len());
            assert!(actual.faces.values().all(|f| f.material == 3));
            assert!(!plan.output_roles["hole_walls.slot"].is_empty());
            for (&id, f) in &actual.faces {
                for uv in [&f.corner_uvs, &actual.game_attributes.uv1[&id]] {
                    let twice_area = (0..uv.len())
                        .map(|i| {
                            let j = (i + 1) % uv.len();
                            f64::from(uv[i][0]) * f64::from(uv[j][1])
                                - f64::from(uv[j][0]) * f64::from(uv[i][1])
                        })
                        .sum::<f64>();
                    assert!(twice_area.abs() > 0.);
                }
            }
        }
    }
}
#[test]
fn precise_profile_solids_reference() {
    check(None)
}
#[test]
fn precise_profile_solids_actual_gpu_matches_reference() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("precise profile solids adapter: {:?}", ctx.adapter_info());
    check(Some(&ctx));
}
