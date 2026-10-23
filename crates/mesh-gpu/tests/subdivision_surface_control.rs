//! Actual-adapter equality for finite subdivision control recipes.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    subdivision_fit::*,
    subdivision_surface::{self, Sample},
    *,
};
fn source() -> PolyMesh {
    let mut text = String::new();
    for y in 0..5 {
        for x in 0..5 {
            text.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..4 {
        for x in 0..4 {
            let a = y * 5 + x + 1;
            text.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 6, a + 5));
        }
    }
    let mut mesh = obj::import_obj(&text, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for f in mesh.faces.values_mut() {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn solver() -> subdivision_surface::Params {
    subdivision_surface::Params {
        regularization: 0.01,
        iterations: 256,
        tolerance: 0.001,
        max_displacement: 0.5,
        max_error: 0.01,
    }
}
fn sample(mesh: &PolyMesh) -> Sample {
    Sample {
        face: *mesh.faces.keys().nth(5).unwrap(),
        corner: 2,
        triangle: 0,
        barycentric: [0., 0., 1.],
    }
}

#[test]
fn actual_gpu_surface_handles_contour_and_patch_match_reference() {
    let mesh = source();
    let s = sample(&mesh);
    let p = subdivision_surface::evaluate_samples(&mesh, std::slice::from_ref(&s)).unwrap()[0];
    let target = [p[0] as f32, p[1] as f32, 0.1];
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let reference = obj::import_obj(
        "v 0 0 0.1\nv 4 0 0.1\nv 4 4 0.1\nv 0 4 0.1\nf 1 2 3 4\n",
        &obj::ImportOptions::default(),
        1,
    )
    .unwrap()
    .mesh;
    let operations = [
        Operation::SubdivisionSurfaceHandles {
            faces: faces.clone(),
            pins: vec![],
            handles: vec![subdivision_surface::Handle {
                sample: s.clone(),
                target,
            }],
            params: solver(),
        },
        Operation::SubdivisionContourFit {
            faces: faces.clone(),
            pins: vec![],
            params: Box::new(ContourParams {
                points: vec![target, [target[0] + 1., target[1], target[2]]],
                closed: false,
                samples: vec![ContourSample {
                    sample: s.clone(),
                    at: 0.,
                }],
                solver: solver(),
            }),
        },
        Operation::SubdivisionPatchFit {
            faces,
            pins: vec![],
            params: Box::new(PatchParams {
                reference: character_topology::ReferenceSurface {
                    faces: reference.faces.keys().copied().collect(),
                    mesh: reference,
                    max_distance: 0.2,
                },
                samples: vec![s],
                solver: solver(),
            }),
        },
    ];
    let context = GpuContext::new().unwrap();
    eprintln!(
        "subdivision surface control actual adapter: {:?}",
        context.adapter_info()
    );
    let executor = GpuModelExecutor::new(&context).unwrap();
    for operation in operations {
        let plan = plan(&mesh, &operation).unwrap();
        let expected = evaluate_reference(&plan).unwrap();
        let actual = executor
            .evaluate(&context, &plan)
            .unwrap()
            .finish(&context)
            .unwrap();
        assert_eq!(actual.mesh(), &expected);
        validate(actual.mesh()).unwrap();
        assert_eq!(expected.faces, mesh.faces);
        assert_eq!(expected.edges, mesh.edges);
    }
}
