use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn actual_gpu_builds_all_sampled_constructors_with_analytic_volumes() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let n = 8;
    let factor = n as f64 * (std::f64::consts::TAU / n as f64).sin();
    for (primitive, expected) in [
        (
            Primitive::Sphere {
                radius: 1.,
                segments: n,
                rings: 2,
            },
            factor / 3.,
        ),
        (
            Primitive::Cone {
                radius: 1.,
                height: 2.,
                segments: n,
            },
            factor / 3.,
        ),
        (
            Primitive::Frustum {
                bottom_radius: 2.,
                top_radius: 1.,
                height: 2.,
                segments: n,
            },
            factor * 7. / 3.,
        ),
        (
            Primitive::Torus {
                major_radius: 3.,
                minor_radius: 1.,
                segments: n,
                minor_segments: 4,
            },
            factor * 6.,
        ),
        (
            Primitive::Capsule {
                radius: 1.,
                cylinder_height: 2.,
                segments: n,
                hemisphere_rings: 1,
            },
            factor * 4. / 3.,
        ),
    ] {
        let p = plan(&PolyMesh::default(), &Operation::Primitive(primitive)).unwrap();
        let actual = gpu.execute(&ctx, &p).unwrap();
        assert_eq!(actual, evaluate_reference(&p).unwrap());
        validate(&actual).unwrap();
        let t = triangulate(&actual).unwrap();
        let volume: f64 = t
            .mesh
            .triangles
            .iter()
            .map(|f| {
                let p = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
                (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                    + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                    + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                    / 6.
            })
            .sum();
        assert!((volume - expected).abs() < expected * 2e-6);
        assert!(
            actual
                .faces
                .values()
                .all(|f| f.material == 0 && f.corner_uvs.iter().flatten().all(|v| v.is_finite()))
        );
        assert!(actual.edges.values().any(|e| e.seam));
    }
}
