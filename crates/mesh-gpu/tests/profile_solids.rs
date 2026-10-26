//! Actual-device profile-solid construction with authored fields.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

#[test]
fn drafted_stepped_hollow_and_sleeve_match_reference_on_device() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("Adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Polygon {
                        points: vec![
                            [0., 0.],
                            [12., 0.],
                            [12., 8.],
                            [8., 8.],
                            [8., 10.],
                            [0., 10.],
                        ],
                    },
                    holes: vec![ProfileHole {
                        name: "slot".into(),
                        shape: ProfileShape::Rectangle {
                            center: [4.5, 4.],
                            size: [3., 2.],
                        },
                    }],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *source.faces.keys().next().unwrap();
    let count = source.faces[&face].vertices.len();
    source.faces.get_mut(&face).unwrap().material = 3;
    source
        .game_attributes
        .uv1
        .insert(face, vec![[7., 8.]; count]);
    source.game_attributes.colors.insert(
        face,
        (0..count)
            .map(|i| [i as f32 / 16., 0.25, 0.75, 1.])
            .collect(),
    );
    let stations = vec![
        ProfileStation {
            height: 0.,
            offset: 0.,
        },
        ProfileStation {
            height: 3.,
            offset: 0.375,
        },
        ProfileStation {
            height: 3.,
            offset: 0.625,
        },
        ProfileStation {
            height: 3.5,
            offset: 0.625,
        },
    ];
    for operation in [
        Operation::ProfileExtrudeDraft {
            face,
            params: ProfileExtrudeDraftParams {
                height: 3.,
                top_offset: 0.375,
            },
        },
        Operation::ProfileExtrudeStepped {
            face,
            params: ProfileExtrudeSteppedParams {
                stations: stations.clone(),
            },
        },
        Operation::ProfileHollow {
            face,
            params: ProfileHollowParams {
                wall: 0.5,
                floor: 0.5,
                stations: stations.clone(),
            },
        },
        Operation::ProfileHollow {
            face,
            params: ProfileHollowParams {
                wall: 0.5,
                floor: 0.,
                stations,
            },
        },
    ] {
        let plan = plan(&source, &operation).unwrap();
        let expected = evaluate_reference(&plan).unwrap();
        let actual = gpu.evaluate(&ctx, &plan).unwrap().finish(&ctx).unwrap();
        assert_eq!(actual.mesh(), &expected);
        validate(actual.mesh()).unwrap();
        assert!(actual.mesh().edges.values().all(|e| e.seam));
        for (&id, f) in &actual.mesh().faces {
            assert_eq!(f.material, 3);
            assert_eq!(actual.mesh().game_attributes.uv1[&id], f.corner_uvs);
            assert_eq!(
                actual.mesh().game_attributes.colors[&id].len(),
                f.vertices.len()
            );
            assert!(
                actual.mesh().game_attributes.colors[&id]
                    .iter()
                    .all(|c| source.game_attributes.colors[&face].contains(c))
            );
        }
    }
}
