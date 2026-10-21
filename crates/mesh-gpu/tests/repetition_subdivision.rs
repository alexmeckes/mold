use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn compare(ctx: &GpuContext, gpu: &GpuModelExecutor, m: &PolyMesh, op: Operation) -> PolyMesh {
    let p = plan(m, &op).unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let actual = gpu.execute(ctx, &p).unwrap();
    assert_eq!(actual.faces, expected.faces);
    assert_eq!(actual.edges, expected.edges);
    for (id, pos) in &actual.vertices {
        for (a, b) in pos.iter().zip(expected.vertices[id]) {
            assert!((a - b).abs() < 2e-6, "{pos:?} {:?}", expected.vertices[id]);
        }
    }
    validate(&actual).unwrap();
    actual
}
#[test]
fn actual_gpu_mirror_arrays_and_catmull_clark_masks_match_independent_fixtures() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let cube = compare(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    let faces = cube.faces.keys().copied().collect::<Vec<_>>();
    let linear = compare(
        &ctx,
        &gpu,
        &cube,
        Operation::LinearArray {
            faces: faces.clone(),
            offset: [4., 0., 0.],
            count: 3,
        },
    );
    assert_eq!(linear.faces.len(), 18);
    let mut shifted = cube.clone();
    for p in shifted.vertices.values_mut() {
        p[0] += 4.;
    }
    let reflected = compare(
        &ctx,
        &gpu,
        &shifted,
        Operation::Mirror {
            faces: faces.clone(),
            origin: [0.; 3],
            normal: [1., 0., 0.],
            keep_original: true,
        },
    );
    assert_eq!(reflected.vertices.len(), 16);
    let radial = compare(
        &ctx,
        &gpu,
        &shifted,
        Operation::RadialArray {
            faces: faces.clone(),
            axis_origin: [0.; 3],
            axis_direction: [0., 0., 1.],
            step_degrees: 90.,
            count: 4,
        },
    );
    assert_eq!(radial.faces.len(), 24);
    let smooth = compare(
        &ctx,
        &gpu,
        &cube,
        Operation::Subdivide {
            faces: faces.clone(),
        },
    );
    assert_eq!(smooth.faces.len(), 24);
    for (id, p) in &cube.vertices {
        for (a, b) in smooth.vertices[id].iter().zip(p) {
            assert!((a - b * 5. / 9.).abs() < 1e-6);
        }
    }
    let mut sharp = cube.clone();
    for e in sharp.edges.values_mut() {
        e.crease = 1.;
        e.seam = true;
    }
    let sharp_out = compare(&ctx, &gpu, &sharp, Operation::Subdivide { faces });
    for (id, p) in &sharp.vertices {
        assert_eq!(sharp_out.vertices[id], *p);
    }
    assert_eq!(
        sharp_out
            .edges
            .values()
            .filter(|e| e.crease == 1. && e.seam)
            .count(),
        24
    );
    let plane = compare(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Plane { size: [2., 2.] }),
    );
    let rounded = compare(
        &ctx,
        &gpu,
        &plane,
        Operation::Subdivide {
            faces: plane.faces.keys().copied().collect(),
        },
    );
    for (id, p) in &plane.vertices {
        for (a, b) in rounded.vertices[id][..2].iter().zip(&p[..2]) {
            assert!((a - b * 0.75).abs() < 1e-6);
        }
    }
}
