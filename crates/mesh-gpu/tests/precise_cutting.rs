//! Independent solid/section measurements on reference and actual device execution.
//! Exact intersections are CPU construction; GPU recipes transport frozen f64 targets.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    FaceId, QuadDiagonal, VertexId,
    boolean::CutSide,
    precise::{self, PreciseMeshV1, PreciseOperationPlanV1, cutting, profile_solid},
};
use std::collections::BTreeMap;

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn volume(m: &PreciseMeshV1) -> f64 {
    m.faces
        .values()
        .map(|f| {
            let ts = match (f.vertices.len(), f.quad_diagonal) {
                (3, _) => vec![[0, 1, 2]],
                (4, Some(QuadDiagonal::OneThree)) => vec![[0, 1, 3], [1, 2, 3]],
                (4, _) => vec![[0, 1, 2], [0, 2, 3]],
                _ => panic!("unexpected precise face"),
            };
            ts.into_iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| m.vertices[&f.vertices[i]]);
                    dot(a, cross(b, c)) / 6.
                })
                .sum::<f64>()
        })
        .sum()
}
fn closed(m: &PreciseMeshV1, expected: f64) {
    assert!(
        (volume(m) - expected).abs() < 2e-11,
        "volume {} != {expected}",
        volume(m)
    );
    let mut edges = BTreeMap::<[VertexId; 2], Vec<[VertexId; 2]>>::new();
    for f in m.faces.values() {
        for (a, b) in f.boundary_corner_pairs().unwrap() {
            let d = [f.vertices[a], f.vertices[b]];
            let mut k = d;
            k.sort();
            edges.entry(k).or_default().push(d);
        }
    }
    assert!(
        edges
            .values()
            .all(|owners| owners.len() == 2 && owners[0] == [owners[1][1], owners[1][0]])
    );
    precise::validate(m).unwrap();
}
fn execute(plan: &PreciseOperationPlanV1, ctx: Option<&GpuContext>) -> PreciseMeshV1 {
    let reference = precise::execute_reference(plan).unwrap();
    if let Some(ctx) = ctx {
        let (actual, stats) = GpuModelExecutor::new(ctx)
            .unwrap()
            .execute_precise_with_stats(ctx, plan)
            .unwrap();
        assert_eq!(stats.constructed_vertices, plan.positions.len());
        assert_eq!(
            stats.geometry_readback_bytes,
            (plan.positions.len() * 24) as u64
        );
        if !plan.positions.is_empty() {
            assert!(stats.plan_bytes > 0 && stats.peak_bytes > 0);
        }
        assert_eq!(
            serde_json::to_vec(&actual).unwrap(),
            serde_json::to_vec(&reference).unwrap()
        );
        actual
    } else {
        reference
    }
}
fn tube(ctx: Option<&GpuContext>) -> PreciseMeshV1 {
    let p:profile_solid::ProfileSource=serde_json::from_value(serde_json::json!({"outer":[[-1.,-1.],[1.,-1.],[1.,1.],[-1.,1.]],"holes":[{"name":"bore","points":[[-0.5,-0.5],[-0.5,0.5],[0.5,0.5],[0.5,-0.5]]}],"material":3,"uv1":true,"colors":vec![[0.25,0.5,0.75,1.];8]})).unwrap();
    execute(
        &profile_solid::build(
            &PreciseMeshV1::default(),
            &p,
            &profile_solid::Params::Draft {
                height: 2.,
                top_offset: 0.,
            },
        )
        .unwrap(),
        ctx,
    )
}
fn signed_area(r: &[[f64; 2]]) -> f64 {
    (0..r.len())
        .map(|i| {
            let a = r[i];
            let b = r[(i + 1) % r.len()];
            (a[0] * b[1] - b[0] * a[1]) * 0.5
        })
        .sum()
}
fn suite(ctx: Option<&GpuContext>) {
    let source = tube(ctx);
    closed(&source, 6.);
    let faces: Vec<FaceId> = source.faces.keys().copied().collect();
    let source_bytes = serde_json::to_vec(&source).unwrap();
    let plane = cutting::Plane {
        origin: [0., 0., 1.03125],
        normal: [-0.25, 0., 1.],
    };
    let section = cutting::inspect_section(&source, &faces, &plane).unwrap();
    assert_eq!(section.regions.len(), 1);
    assert_eq!(section.regions[0].holes.len(), 1);
    let region = &section.regions[0];
    let expected_area = 3. * (1.0625_f64).sqrt();
    let section_area = signed_area(&region.profile.outer).abs()
        - region
            .profile
            .holes
            .iter()
            .map(|h| signed_area(&h.points).abs())
            .sum::<f64>();
    assert!((section_area - expected_area).abs() < 2e-12);
    for p in region.outer.iter().chain(region.holes.iter().flatten()) {
        assert!(dot(plane.normal, sub(*p, plane.origin)).abs() < 2e-12);
    }
    let extrusion = profile_solid::build(
        &PreciseMeshV1::default(),
        &region.profile,
        &profile_solid::Params::Draft {
            height: 0.125,
            top_offset: 0.,
        },
    )
    .unwrap();
    closed(&execute(&extrusion, ctx), expected_area * 0.125);
    let trim = cutting::plan_trim(
        &source,
        &faces,
        &cutting::TrimParams {
            plane,
            keep: CutSide::Negative,
            cap: true,
            material: 9,
        },
    )
    .unwrap();
    let trimmed = execute(&trim, ctx);
    closed(&trimmed, 3. * 1.03125);
    assert_eq!(
        trimmed.vertices.len() as i64 - trimmed.edges.len() as i64 + trimmed.faces.len() as i64,
        0
    );
    assert!(!trim.output_roles["caps"].is_empty());
    let split = cutting::plan_bisect(
        &source,
        &faces,
        &cutting::BisectParams {
            plane: cutting::Plane {
                origin: [0., 0., 0.75],
                normal: [0., 0., 1.],
            },
            cap: true,
            material: 9,
            separation: 0.375,
        },
    )
    .unwrap();
    let halves = execute(&split, ctx);
    closed(&halves, 6.);
    for (role, low, high) in [("positive", 0.9375, 2.1875), ("negative", -0.1875, 0.5625)] {
        let points = split.output_roles[role]
            .iter()
            .flat_map(|id| halves.faces[id].vertices.iter().map(|v| halves.vertices[v]));
        assert!(points.clone().all(|p| p[2] >= low && p[2] <= high));
        assert!(points.count() > 0);
    }
    // A rectangular prism removes a corner spanning two outer source facets.
    // Its XY overlap is .25*.25; it passes through the entire height2 annulus.
    let cut = cutting::plan_profile_cut(
        &source,
        &faces,
        &cutting::ProfileCutParams {
            profile: vec![
                [0.75, 0.75, -0.5],
                [1.5, 0.75, -0.5],
                [1.5, 1.5, -0.5],
                [0.75, 1.5, -0.5],
            ],
            direction: [0., 0., 1.],
            depth: 3.,
            material: 11,
        },
    )
    .unwrap();
    let notched = execute(&cut, ctx);
    closed(&notched, 6. - 0.25 * 0.25 * 2.);
    assert!(!cut.output_roles["walls"].is_empty());
    assert_eq!(serde_json::to_vec(&source).unwrap(), source_bytes);
}
#[test]
fn precise_cutting_independent_reference_geometry_and_section_reuse() {
    suite(None);
}
#[test]
fn precise_cutting_actual_device_matches_independent_reference() {
    let ctx = GpuContext::new().expect("actual adapter required; no reference fallback");
    eprintln!("precise cutting adapter: {:?}", ctx.adapter_info());
    suite(Some(&ctx));
}
