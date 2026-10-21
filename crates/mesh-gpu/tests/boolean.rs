use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn cube(size: f32, offset: [f32; 3]) -> PolyMesh {
    let m = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [size; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    evaluate_reference(
        &plan(
            &m,
            &Operation::Transform {
                vertices: m.vertices.keys().copied().collect(),
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset,
            },
        )
        .unwrap(),
    )
    .unwrap()
}
fn volume(m: &PolyMesh) -> f64 {
    let t = triangulate(m).unwrap();
    t.mesh
        .triangles
        .iter()
        .map(|f| {
            let p = f.map(|i| t.mesh.positions[i as usize].map(f64::from));
            (p[0][0] * (p[1][1] * p[2][2] - p[1][2] * p[2][1])
                + p[0][1] * (p[1][2] * p[2][0] - p[1][0] * p[2][2])
                + p[0][2] * (p[1][0] * p[2][1] - p[1][1] * p[2][0]))
                / 6.
        })
        .sum()
}
#[test]
fn actual_gpu_builds_boolean_clipped_solids_cavity_and_empty_result() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let source = cube(2., [0.; 3]);
    for (kind, size, offset, expected) in [
        (BooleanKind::Union, 2., [1., 0., 0.], 12.),
        (BooleanKind::Difference, 2., [1., 0., 0.], 4.),
        (BooleanKind::Intersection, 2., [1., 0., 0.], 4.),
        (BooleanKind::Difference, 1., [0.; 3], 7.),
        (BooleanKind::Intersection, 2., [4., 0., 0.], 0.),
    ] {
        let mut operand = cube(size, offset);
        for f in operand.faces.values_mut() {
            f.material = 9;
            f.shading = FaceShading::Smooth;
        }
        let p = plan(
            &source,
            &Operation::Boolean {
                kind,
                operand: Box::new(operand),
            },
        )
        .unwrap();
        assert!(
            p.positions.iter().all(|r| r.terms.is_empty()),
            "Boolean clipping is host work; GPU constructs literal output"
        );
        let snapshot = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        let actual = snapshot.mesh();
        assert_eq!(actual, &evaluate_reference(&p).unwrap());
        assert!((volume(actual) - expected).abs() < 1e-8);
        for id in &p.output_roles["operand_surfaces"] {
            assert_eq!(actual.faces[id].material, 9);
        }
        if !actual.vertices.is_empty() {
            let moved = plan(
                actual,
                &Operation::Transform {
                    vertices: actual.vertices.keys().copied().collect(),
                    matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                    offset: [0., 0., 2.],
                },
            )
            .unwrap();
            let chained = gpu
                .evaluate_from_snapshot(&ctx, &snapshot, &moved)
                .unwrap()
                .finish(&ctx)
                .unwrap();
            assert_eq!(chained.mesh(), &evaluate_reference(&moved).unwrap());
        }
    }
}

#[test]
fn actual_gpu_nonbox_convex_intersection_has_independent_volume() {
    let source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Cylinder {
                radius: 1.,
                height: 2.,
                segments: 8,
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let operand = evaluate_reference(
        &plan(
            &source,
            &Operation::Transform {
                vertices: source.vertices.keys().copied().collect(),
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset: [0., 0., 1.],
            },
        )
        .unwrap(),
    )
    .unwrap();
    let p = plan(
        &source,
        &Operation::Boolean {
            kind: BooleanKind::Intersection,
            operand: Box::new(operand),
        },
    )
    .unwrap();
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let actual = gpu.execute(&ctx, &p).unwrap();
    assert_eq!(actual, evaluate_reference(&p).unwrap());
    assert!((volume(&actual) - 4. * std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-5);
}
