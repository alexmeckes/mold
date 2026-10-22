use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{
    mechanical::{Axis, MechanicalFeature},
    *,
};
#[test]
fn gpu_region_holes_connected_fillets_and_axial_features_match_oracle() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let run = |m: &PolyMesh, op: Operation| {
        let p = plan(m, &op).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let output = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(output.mesh(), &expected);
        validate(output.mesh()).unwrap();
        (expected, p.output_roles)
    };
    let (m, _) = run(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [2.; 3] }),
    );
    run(
        &m,
        Operation::FilletNetwork {
            edges: m.edges.keys().copied().collect(),
            radius: 0.25,
            segments: 4,
        },
    );
    for axis in [
        Axis::PositiveX,
        Axis::NegativeX,
        Axis::PositiveY,
        Axis::NegativeY,
        Axis::PositiveZ,
        Axis::NegativeZ,
    ] {
        let matrix = axis.matrix();
        let origin = matrix.map(|row| -row[2]);
        let (q, _) = run(
            &m,
            Operation::MechanicalFeature {
                feature: MechanicalFeature::Countersink {
                    bore_radius: 0.25,
                    head_radius: 0.5,
                    depth: 2.25,
                    sink_depth: 0.5,
                    segments: 8,
                },
                origin,
                axis,
                material: 7,
            },
        );
        assert!(q.faces.values().any(|f| f.material == 7));
    }
    let (m, _) = run(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [6.; 2],
                },
                holes: vec![ProfileHole {
                    name: "window".into(),
                    shape: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [2.; 2],
                    },
                }],
            },
        }),
    );
    let face = *m.faces.keys().next().unwrap();
    let (m, roles) = run(&m, Operation::ExtrudeProfile { face, height: 1. });
    let (m, roles) = run(
        &m,
        Operation::InsetRegion {
            attribute_policy: Default::default(),
            faces: roles["top"].clone(),
            distance: 0.25,
        },
    );
    let (m, roles) = run(
        &m,
        Operation::ExtrudeRegion {
            attribute_policy: Default::default(),
            faces: roles["cap"].clone(),
            distance: 0.5,
        },
    );
    assert_eq!(roles["hole_walls.window"].len(), 4);
    assert!(m.faces.values().any(|f| f.hole_names == ["window"]));
}
