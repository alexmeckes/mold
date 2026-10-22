use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

fn apply(
    ctx: &GpuContext,
    gpu: &GpuModelExecutor,
    source: &PolyMesh,
    operation: Operation,
) -> (PolyMesh, OperationPlan) {
    let p = plan(source, &operation).unwrap();
    let expected = evaluate_reference(&p).unwrap();
    // Every constructor and edit runs recipes through the actual configured GPU.
    let actual = gpu.evaluate(ctx, &p).unwrap().finish(ctx).unwrap();
    assert_eq!(actual.mesh(), &expected);
    validate(actual.mesh()).unwrap();
    (actual.mesh().clone(), p)
}
fn params(
    boundary: pocket_finish::Boundary,
    width: f32,
    profile: opening_rim::Profile,
) -> pocket_finish::Params {
    pocket_finish::Params {
        boundary,
        width,
        segments: if profile == opening_rim::Profile::Round {
            4
        } else {
            1
        },
        profile,
    }
}

#[test]
fn actual_gpu_composed_attributed_blind_mouth_and_floor_and_integrated_lip() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let (mut source, _) = apply(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [8., 6., 4.] }),
    );
    let top = select_faces_by_normal(&source, [0., 0., 1.], 0.999).unwrap()[0];
    let f = &source.faces[&top];
    source.game_attributes.uv1.insert(
        top,
        f.corner_uvs
            .iter()
            .map(|p| [2. * p[0], 3. * p[1]])
            .collect(),
    );
    source.game_attributes.colors.insert(
        top,
        f.corner_uvs
            .iter()
            .map(|p| [p[0], p[1], 0.25, 1.])
            .collect(),
    );
    let (source, p) = apply(
        &ctx,
        &gpu,
        &source,
        Operation::ProfilePocket {
            face: top,
            params: profile_pocket::Params {
                anchor: [0., 0., 2.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [2.; 2],
                },
                termination: profile_pocket::Termination::Blind { depth: 1. },
                name: "pocket".into(),
            },
        },
    );
    let floor = p.output_roles["floor"][0];
    let (source, p) = apply(
        &ctx,
        &gpu,
        &source,
        Operation::PocketFinish {
            face: top,
            params: params(
                pocket_finish::Boundary::Hole {
                    name: "pocket".into(),
                },
                0.125,
                opening_rim::Profile::Round,
            ),
        },
    );
    assert_eq!(p.output_roles["finish_faces"].len(), 16);
    let (source, p) = apply(
        &ctx,
        &gpu,
        &source,
        Operation::PocketFinish {
            face: floor,
            params: params(
                pocket_finish::Boundary::Outer,
                0.125,
                opening_rim::Profile::Chamfer,
            ),
        },
    );
    assert_eq!(p.output_roles["finish_faces"].len(), 4);
    spatial::reject_intersections(&source).unwrap();
    let (source, _) = apply(
        &ctx,
        &gpu,
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Box { size: [6., 4., 1.] }),
    );
    let top = select_faces_by_normal(&source, [0., 0., 1.], 0.999).unwrap()[0];
    let exit = select_faces_by_normal(&source, [0., 0., -1.], 0.999).unwrap()[0];
    let (source, p) = apply(
        &ctx,
        &gpu,
        &source,
        Operation::IntegratedPanelSeat {
            face: top,
            params: integrated_panel::Params {
                anchor: [0., 0., 0.5],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [3., 2.],
                },
                exit_face: exit,
                recess_depth: 0.25,
                lip_width: 0.2,
                gap: 0.05,
                cover_thickness: 0.125,
                part_spacing: 2.,
                material: 2,
                gasket: Some(panel_seat::Gasket {
                    width: 0.075,
                    thickness: 0.03125,
                    material: 3,
                }),
            },
        },
    );
    let lip = p.output_roles["lip"][0];
    let hole = source.faces[&lip].hole_names[0].clone();
    let (source, _) = apply(
        &ctx,
        &gpu,
        &source,
        Operation::PocketFinish {
            face: lip,
            params: params(
                pocket_finish::Boundary::Outer,
                0.03125,
                opening_rim::Profile::Round,
            ),
        },
    );
    let (source, _) = apply(
        &ctx,
        &gpu,
        &source,
        Operation::PocketFinish {
            face: lip,
            params: params(
                pocket_finish::Boundary::Hole { name: hole },
                0.03125,
                opening_rim::Profile::Chamfer,
            ),
        },
    );
    spatial::reject_intersections(&source).unwrap();
}
