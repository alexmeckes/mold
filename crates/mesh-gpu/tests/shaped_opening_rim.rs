use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn real_gpu_matches_multi_port_chamfer_round_and_rotated_attribute_recipes() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let profile = Profile {
        outer: ProfileShape::Rectangle {
            center: [0.; 2],
            size: [14., 10.],
        },
        holes: vec![
            ProfileHole {
                name: "circle".into(),
                shape: ProfileShape::Circle {
                    center: [-4., 0.],
                    radius: 1.,
                    segments: 8,
                },
            },
            ProfileHole {
                name: "slot".into(),
                shape: ProfileShape::Slot {
                    center: [0., 0.],
                    length: 3.,
                    width: 1.,
                    segments: 3,
                },
            },
            ProfileHole {
                name: "access".into(),
                shape: ProfileShape::Polygon {
                    points: vec![[2., -1.], [5., -1.], [5., 0.], [4., 0.], [4., 1.], [2., 1.]],
                },
            },
        ],
    };
    let flat = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile { profile }),
        )
        .unwrap(),
    )
    .unwrap();
    let base = evaluate_reference(
        &plan(
            &flat,
            &Operation::ExtrudeProfile {
                face: *flat.faces.keys().next().unwrap(),
                height: 2.,
            },
        )
        .unwrap(),
    )
    .unwrap();
    let face = *base
        .faces
        .iter()
        .find(|(_, f)| {
            !f.hole_names.is_empty() && f.vertices.iter().all(|v| base.vertices[v][2] == 2.)
        })
        .unwrap()
        .0;
    for (profile, segments, rotated) in [
        (opening_rim::Profile::Chamfer, 1, false),
        (opening_rim::Profile::Round, 4, false),
        (opening_rim::Profile::Round, 4, true),
    ] {
        let mut m = base.clone();
        for (&id, f) in &m.faces {
            m.game_attributes.uv1.insert(
                id,
                f.corner_uvs
                    .iter()
                    .map(|uv| [uv[0] * 2., uv[1] * 3.])
                    .collect(),
            );
            m.game_attributes.colors.insert(
                id,
                f.vertices
                    .iter()
                    .map(|v| {
                        let q = m.vertices[v];
                        [(q[0] + 7.) / 14., (q[1] + 5.) / 10., q[2] / 2., 1.]
                    })
                    .collect(),
            );
        }
        if rotated {
            for q in m.vertices.values_mut() {
                let [x, y, z] = q.map(f64::from);
                let a = 0.6 * y - 0.8 * z;
                *q = [
                    (0.6 * x - 0.8 * a + 7.) as f32,
                    (0.8 * x + 0.6 * a - 4.) as f32,
                    (0.8 * y + 0.6 * z + 11.) as f32,
                ];
            }
        }
        for (hole, count) in [("circle", 8), ("slot", 8), ("access", 6)] {
            let p = plan(
                &m,
                &Operation::ShapedOpeningRim {
                    face,
                    hole: hole.into(),
                    width: 0.15,
                    segments,
                    profile,
                    corners: opening_rim::Corners::Miter,
                },
            )
            .unwrap_or_else(|error| panic!("{hole}, {profile:?}, rotated={rotated}: {error}"));
            let expected = evaluate_reference(&p).unwrap();
            let actual = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
            assert_eq!(actual.mesh(), &expected);
            assert!(
                actual
                    .mesh()
                    .game_attributes
                    .colors
                    .values()
                    .flatten()
                    .all(|c| c[3] == 1.)
            );
            validate(actual.mesh()).unwrap();
            assert_eq!(p.output_roles["rim_faces"].len(), count * segments as usize);
            m = actual.mesh().clone();
        }
    }
}
