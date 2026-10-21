use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn section(scale: f32, origin: [f32; 3]) -> LoftSection {
    LoftSection {
        profile: Profile {
            outer: ProfileShape::Rectangle {
                center: [0.; 2],
                size: [2. * scale; 2],
            },
            holes: vec![ProfileHole {
                name: "bore".into(),
                shape: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [scale; 2],
                },
            }],
        },
        origin,
        axis_u: [1., 0., 0.],
        axis_v: [0., 1., 0.],
        seam_offsets: vec![],
    }
}
fn volume(m: &PolyMesh) -> f64 {
    let mesh = triangulate(m).unwrap().mesh;
    mesh.triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
#[test]
fn actual_gpu_loft_hollow_taper_and_bent_outlet_preserve_caps_quads_uv_and_attributes() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut middle = section(1., [0., 0., 3.]);
    let a = 20f32.to_radians();
    middle.axis_u = [a.cos(), 0., -a.sin()];
    let mut end = section(0.75, [2., 0., 6.]);
    let b = 35f32.to_radians();
    let t = 15f32.to_radians();
    end.axis_u = [b.cos() * t.cos(), t.sin(), -b.sin() * t.cos()];
    end.axis_v = [-b.cos() * t.sin(), t.cos(), b.sin() * t.sin()];
    for sections in [
        vec![section(1., [0.; 3]), section(0.5, [0., 0., 3.])],
        vec![section(1., [0.; 3]), middle, end],
    ] {
        let p = plan(
            &PolyMesh::default(),
            &Operation::Loft {
                sections,
                material: 17,
            },
        )
        .unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let snapshot = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        let actual = snapshot.mesh();
        assert_eq!(actual, &expected);
        assert!(actual.faces.values().all(|f| f.material == 17));
        assert_eq!(
            actual
                .faces
                .values()
                .filter(|f| !f.hole_starts.is_empty())
                .count(),
            2
        );
        assert!(spatial::check_intersections(actual).unwrap().is_empty());
        if actual.vertices.len() == 16 {
            assert!((volume(actual) - 5.25).abs() < 1e-6);
        }
        let metadata = plan(
            actual,
            &Operation::SetFaceShading {
                faces: p.output_roles["outer_walls"].clone(),
                shading: FaceShading::Smooth,
            },
        )
        .unwrap();
        let expected = evaluate_reference(&metadata).unwrap();
        let result = gpu
            .evaluate_from_snapshot(&ctx, &snapshot, &metadata)
            .unwrap()
            .finish(&ctx)
            .unwrap();
        assert_eq!(result.mesh(), &expected);
    }
}
