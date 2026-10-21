use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::{boolean::CutSide, mechanical::MechanicalFeature, *};
#[test]
fn gpu_cut_concave_operand_face_frame_and_partial_fillets_match_reference() {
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
        Operation::Primitive(Primitive::Box { size: [4.; 3] }),
    );
    run(
        &m,
        Operation::PlaneCut {
            origin: [0.; 3],
            normal: [1., 2., 3.],
            keep: CutSide::Both,
            cap: true,
            cap_material: 5,
            separation: 1.,
        },
    );
    let (cut, roles) = run(
        &m,
        Operation::PlaneCut {
            origin: [0., 0., 1.],
            normal: [0., 1., 2.],
            keep: CutSide::Negative,
            cap: true,
            cap_material: 5,
            separation: 0.,
        },
    );
    run(
        &cut,
        Operation::FaceFeature {
            face: roles["caps"][0],
            feature: MechanicalFeature::Countersink {
                bore_radius: 0.25,
                head_radius: 0.5,
                depth: 4.,
                sink_depth: 0.5,
                segments: 8,
            },
            anchor: [0., 0., 1.],
            tangent: [1., 0., 0.],
            offset: [0., 0., 0.125],
            material: 7,
        },
    );
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let vertices = &m.faces[&top].vertices;
    let edges = m
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| vertices.contains(v)))
        .map(|(&id, _)| id)
        .collect();
    let (rounded, _) = run(
        &m,
        Operation::FilletEdges {
            edges,
            radius: 0.25,
            segments: 4,
        },
    );
    let (profile, _) = run(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Polygon {
                    points: vec![
                        [-1., -1.],
                        [1., -1.],
                        [1., 0.],
                        [0., 0.],
                        [0., 1.],
                        [-1., 1.],
                    ],
                },
                holes: vec![],
            },
        }),
    );
    let f = *profile.faces.keys().next().unwrap();
    let (operand, _) = run(
        &profile,
        Operation::ExtrudeProfile {
            face: f,
            height: 1.,
        },
    );
    run(
        &rounded,
        Operation::BooleanSolid {
            kind: BooleanKind::Difference,
            operand: Box::new(operand),
            operand_roles: Default::default(),
        },
    );
}
