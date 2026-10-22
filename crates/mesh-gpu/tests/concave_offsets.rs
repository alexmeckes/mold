use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    profile::{Profile, ProfileHole, ProfileShape},
    *,
};
#[test]
fn actual_gpu_concave_offsets_with_holes_match_reference() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let shape = ProfileShape::Polygon {
        points: vec![[0., 0.], [6., 0.], [6., 2.], [2., 2.], [2., 6.], [0., 6.]],
    };
    let mut m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: shape,
                    holes: vec![ProfileHole {
                        name: "bore".into(),
                        shape: ProfileShape::Rectangle {
                            center: [1., 3.],
                            size: [0.5, 1.],
                        },
                    }],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    for distance in [0.125, -0.125, 0.] {
        let face = *m.faces.keys().next().unwrap();
        let p = plan(&m, &Operation::ProfileOffsetMiter { face, distance }).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let output = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(output.mesh(), &expected);
        validate(output.mesh()).unwrap();
        m = output.mesh().clone();
    }
    let p = plan(
        &m,
        &Operation::ExtrudeProfile {
            face: *m.faces.keys().next().unwrap(),
            height: 1.,
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let output = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
    assert_eq!(output.mesh(), &expected);
    validate(output.mesh()).unwrap();
}
