//! Actual configured-adapter execution; adapter absence fails without fallback.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    precise::{self, PreciseMeshV1},
    *,
};
fn fixture() -> (PreciseMeshV1, Vec<FaceId>, VertexId) {
    let mut obj = String::new();
    for y in 0..10 {
        for x in 0..10 {
            obj.push_str(&format!("v {x} {y} 0\n"));
        }
    }
    for y in 0..9 {
        for x in 0..9 {
            let a = y * 10 + x + 1;
            obj.push_str(&format!("f {a} {} {} {}\n", a + 1, a + 11, a + 10));
        }
    }
    let mut mesh = obj::import_obj(&obj, &obj::ImportOptions::default(), 1)
        .unwrap()
        .mesh;
    for (&id, f) in &mut mesh.faces {
        f.quad_diagonal = Some(QuadDiagonal::ZeroTwo);
        f.material = 17;
        f.shading = FaceShading::Smooth;
        f.corner_uvs = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        mesh.game_attributes.uv1.insert(id, f.corner_uvs.clone());
        mesh.game_attributes
            .colors
            .insert(id, vec![[0.2, 0.4, 0.8, 1.]; 4]);
    }
    let pin = *mesh
        .vertices
        .iter()
        .find(|(_, p)| **p == [1., 1., 0.])
        .unwrap()
        .0;
    let mut source = PreciseMeshV1::from(&mesh);
    for p in source.vertices.values_mut() {
        p[0] += 1000.000000000123;
    }
    source.vertices.get_mut(&pin).unwrap()[2] = -0.;
    let faces = source.faces.keys().copied().collect();
    (source, faces, pin)
}
#[test]
fn actual_gpu_broad_f64_fit_matches_reference_and_preserves_attributes_and_fixed_bits() {
    let ctx = GpuContext::new().unwrap();
    eprintln!(
        "precise reconstruction actual adapter: {:?}",
        ctx.adapter_info()
    );
    let executor = GpuModelExecutor::new(&ctx).unwrap();
    let (source, faces, pin) = fixture();
    let before = source.clone();
    let sample = subdivision_surface::Sample {
        face: faces[40],
        corner: 0,
        triangle: 0,
        barycentric: [0., 0., 1.],
    };
    // The source is a plane; this child's centroid and triangle axes are known
    // independently of the fitting implementation.
    let actual =
        precise::fairing::evaluate_samples(&source, std::slice::from_ref(&sample)).unwrap()[0];
    assert_eq!(actual, [1004.500000000123, 4.5, 0.]);
    let params = precise::reconstruction::Params {
        constraints: subdivision_constraint::JointFitParams {
            positions: vec![subdivision_constraint::Position {
                sample: sample.clone(),
                target: [actual[0], 4.5, 0.01000000000001],
            }],
            frames: vec![subdivision_form::Frame {
                sample: sample.clone(),
                normal: [0., 0., 1.],
                tangent: Some([1., 0., 0.]),
                center: None,
            }],
            views: vec![],
            max_angle_radians: 0.1,
            solver: subdivision_surface::Params {
                regularization: 0.01,
                iterations: 256,
                tolerance: 0.0001,
                max_displacement: 0.2,
                max_error: 0.02,
            },
        },
        bending_weight: 0.001,
        frame_mode: Default::default(),
    };
    let plan = precise::plan(
        &source,
        &Operation::SubdivisionSurfaceFit {
            faces: faces.clone(),
            pins: vec![pin],
            params: Box::new(params),
        },
    )
    .unwrap();
    assert!(!plan.positions.is_empty());
    let expected = precise::execute_reference(&plan).unwrap();
    let (actual, stats) = executor.execute_precise_with_stats(&ctx, &plan).unwrap();
    assert_eq!(
        serde_json::to_vec(&actual).unwrap(),
        serde_json::to_vec(&expected).unwrap()
    );
    assert_eq!(stats.constructed_vertices, plan.positions.len());
    assert_eq!(
        stats.geometry_readback_bytes,
        (plan.positions.len() * 24) as u64
    );
    assert_eq!(actual.faces, source.faces);
    assert_eq!(actual.edges, source.edges);
    assert_eq!(actual.game_attributes, source.game_attributes);
    let boundary = source
        .vertices
        .iter()
        .filter(|(_, p)| {
            p[0] == 1000.000000000123 || p[0] == 1009.000000000123 || p[1] == 0. || p[1] == 9.
        })
        .map(|(&v, _)| v)
        .chain(std::iter::once(pin));
    for v in boundary {
        assert_eq!(
            actual.vertices[&v].map(f64::to_bits),
            source.vertices[&v].map(f64::to_bits)
        );
    }
    assert_eq!(actual.vertices[&pin][2].to_bits(), (-0f64).to_bits());
    let fitted = precise::fairing::evaluate_samples(&actual, &[sample]).unwrap()[0];
    assert!((fitted[2] - 0.01000000000001).abs() <= 0.02);
    assert!(
        actual
            .vertices
            .values()
            .any(|p| p.iter().any(|&x| x != f64::from(x as f32)))
    );
    assert_eq!(source, before);
}
