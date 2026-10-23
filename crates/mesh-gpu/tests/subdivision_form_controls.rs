//! Actual Metal construction for all three finite subdivision form controls.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    subdivision_directional::{self as directional, DirectionalHandle, Motion},
    subdivision_form::{self as form, Frame, OrthographicView, ViewCorrespondence},
    subdivision_surface::{self as surface, Sample},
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
    for face in mesh.faces.values_mut() {
        face.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
    }
    mesh
}
fn solver() -> surface::Params {
    surface::Params {
        regularization: 0.01,
        iterations: 256,
        tolerance: 0.001,
        max_displacement: 0.5,
        max_error: 0.01,
    }
}
#[test]
fn directional_frame_and_view_recipes_match_actual_gpu_and_preserve_fields() {
    let mesh = source();
    let sample = Sample {
        face: *mesh.faces.keys().nth(5).unwrap(),
        corner: 2,
        triangle: 0,
        barycentric: [0.25, 0.5, 0.25],
    };
    let source_frame = surface::evaluate_sample_frames(&mesh, std::slice::from_ref(&sample))
        .unwrap()
        .remove(0);
    let p = source_frame.point;
    let n = [0., -0.04, 1.];
    let n_length = f64::sqrt(n.iter().map(|x| x * x).sum());
    let normal = n.map(|v| v / n_length);
    let along: f64 = source_frame
        .tangent
        .iter()
        .zip(normal)
        .map(|(a, b)| a * b)
        .sum();
    let projected: [f64; 3] = std::array::from_fn(|i| source_frame.tangent[i] - normal[i] * along);
    let t_length = projected.iter().map(|x| x * x).sum::<f64>().sqrt();
    let tangent = projected.map(|x| x / t_length);
    let faces = mesh.faces.keys().copied().collect::<Vec<_>>();
    let operations = [
        Operation::SubdivisionDirectionalHandles {
            faces: faces.clone(),
            pins: vec![],
            params: Box::new(directional::Params {
                handles: vec![DirectionalHandle {
                    sample: sample.clone(),
                    motion: Motion::Normal { distance: 0.1 },
                }],
                solver: solver(),
            }),
        },
        Operation::SubdivisionFrameFit {
            faces: faces.clone(),
            pins: vec![],
            params: Box::new(form::FrameFitParams {
                frames: vec![Frame {
                    sample: sample.clone(),
                    normal,
                    tangent: Some(tangent),
                    center: Some([p[0], p[1], 0.02]),
                }],
                max_angle_radians: 0.03,
                solver: solver(),
            }),
        },
        Operation::SubdivisionViewContourFit {
            faces,
            pins: vec![],
            params: Box::new(form::ViewContourFitParams {
                view: OrthographicView {
                    origin: [0.; 3],
                    right: [1., 0., 0.],
                    up: [0., 0., 1.],
                },
                points: vec![[p[0] + 0.05, 0.1], [p[0] + 1., 0.1]],
                closed: false,
                samples: vec![ViewCorrespondence {
                    sample: sample.clone(),
                    at: 0.,
                }],
                max_depth_displacement: 0.001,
                solver: solver(),
            }),
        },
    ];
    let context = GpuContext::new().unwrap();
    eprintln!(
        "subdivision form actual adapter: {:?}",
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
        assert_eq!(expected.game_attributes, mesh.game_attributes);
        assert_ne!(expected.vertices, mesh.vertices);
    }
}
