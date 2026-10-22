//! Actual GPU recipe execution, independently checked against analytic cut volume.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn actual_gpu_nonorthogonal_rounded_bevel_matches_geometry_uv_and_analytic_volume() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut m = gpu
        .execute(
            &ctx,
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Box { size: [4., 4., 3.] }),
            )
            .unwrap(),
        )
        .unwrap();
    for p in m.vertices.values_mut() {
        p[0] += 0.5 * p[1];
    }
    let edge = *m
        .edges
        .iter()
        .find(|(_, e)| {
            e.vertices
                .iter()
                .all(|v| m.vertices[v][0] == -3. && m.vertices[v][1] == -2.)
        })
        .unwrap()
        .0;
    for segments in [1, 4, 16] {
        let p = plan(
            &m,
            &Operation::BevelProfile {
                edges: vec![edge],
                width: 0.4,
                segments,
                attribute_policy: Default::default(),
            },
        )
        .unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let actual = gpu.execute(&ctx, &p).unwrap();
        validate(&actual).unwrap();
        assert_eq!(actual.faces, expected.faces);
        assert_eq!(actual.edges, expected.edges);
        for (id, pos) in &actual.vertices {
            for (actual, expected) in pos.iter().zip(expected.vertices[id]) {
                assert!((actual - expected).abs() < 2e-6);
            }
        }
        let theta = (0.5f64 / 1.25f64.sqrt()).acos();
        let phi = std::f64::consts::PI - theta;
        let width = f64::from(0.4f32);
        let radius = width * (theta / 2.).tan();
        let cut = 0.5 * width * width * theta.sin()
            - 0.5
                * radius
                * radius
                * (f64::from(segments) * (phi / f64::from(segments)).sin() - phi.sin());
        assert!((volume(&actual) - (48. - 3. * cut)).abs() < 2e-5);
    }
}
