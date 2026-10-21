use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    deform::Deformation,
    profile::{Profile, ProfileShape},
    *,
};
#[test]
fn actual_gpu_new_primitives_and_operations_match_recipe_oracle() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let run = |m: &PolyMesh, op: Operation| {
        let p = plan(m, &op).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let output = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        let m = output.mesh();
        assert_eq!(m.faces, expected.faces);
        assert_eq!(m.edges, expected.edges);
        for (id, p) in &m.vertices {
            for (a, b) in p.iter().zip(expected.vertices[id]) {
                assert!((*a - b).abs() < 2e-6);
            }
        }
        validate(m).unwrap();
        m.clone()
    };
    for shape in [
        ProfileShape::RoundedRectangle {
            center: [0.; 2],
            size: [6., 4.],
            radius: 0.5,
            segments: 3,
        },
        ProfileShape::Slot {
            center: [0.; 2],
            length: 6.,
            width: 2.,
            segments: 4,
        },
        ProfileShape::RegularPolygon {
            center: [0.; 2],
            radius: 3.,
            sides: 6,
            rotation_degrees: 0.,
        },
    ] {
        let mut m = run(
            &PolyMesh::default(),
            Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: shape,
                    holes: vec![],
                },
            }),
        );
        let face = *m.faces.keys().next().unwrap();
        m = run(
            &m,
            Operation::ProfileOffset {
                face,
                distance: 0.1,
            },
        );
        let m = run(
            &m,
            Operation::HollowExtrude {
                face,
                height: 2.,
                wall: 0.25,
                floor: 0.5,
            },
        );
        assert!(m.faces.values().any(|f| !f.hole_starts.is_empty()));
    }
    let m = run(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [0.3; 2],
                },
                holes: vec![],
            },
        }),
    );
    let face = *m.faces.keys().next().unwrap();
    run(
        &m,
        Operation::ClosedSweep {
            face,
            path: vec![[-2., -2., 0.], [2., -2., 0.], [2., 2., 0.], [-2., 2., 0.]],
            initial_up: [0., 0., 1.],
            twist_degrees: 0.,
        },
    );
    let m = run(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    let m = run(
        &m,
        Operation::Transform {
            vertices: m.vertices.keys().copied().collect(),
            matrix: [[1., 0.2, 0.], [0., 1., 0.], [0., 0., 1.]],
            offset: [0.; 3],
        },
    );
    run(
        &m,
        Operation::ChamferNetwork {
            edges: m.edges.keys().copied().collect(),
            width: 0.2,
        },
    );
    let m = run(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Cylinder {
            radius: 0.5,
            height: 2.,
            segments: 8,
        }),
    );
    let m = run(
        &m,
        Operation::SetQuadDiagonal {
            faces: m
                .faces
                .iter()
                .filter(|(_, f)| f.vertices.len() == 4)
                .map(|(id, _)| *id)
                .collect(),
            diagonal: Some(QuadDiagonal::ZeroTwo),
        },
    );
    for d in [
        Deformation::Bend {
            origin: [0.; 3],
            length: 2.,
            angle_degrees: 45.,
        },
        Deformation::Twist {
            origin: [0.; 3],
            length: 2.,
            angle_degrees: 60.,
        },
        Deformation::Taper {
            origin: [0.; 3],
            length: 2.,
            factor: 0.7,
        },
    ] {
        run(
            &m,
            Operation::Deform {
                vertices: m.vertices.keys().copied().collect(),
                deformation: d,
            },
        );
    }
}
