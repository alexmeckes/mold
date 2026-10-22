use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn actual_gpu_constructs_attributed_local_pad_and_through_cut_patterns() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("actual adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let initial = plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box {
            size: [12., 10., 4.],
        }),
    )
    .unwrap();
    let mut m = gpu.execute(&ctx, &initial).unwrap();
    let top = select_normal(&m, [0., 0., 1.], 0.999).unwrap()[0];
    let bottom = select_normal(&m, [0., 0., -1.], 0.999).unwrap()[0];
    m.faces.get_mut(&top).unwrap().material = 6;
    m.game_attributes
        .colors
        .insert(top, vec![[0.2, 0.3, 0.4, 1.]; 4]);
    m.game_attributes.uv1.insert(top, vec![[0.1, 0.2]; 4]);
    for feature in [
        feature_pattern::Feature::RaisedProfile {
            params: raised_profile::Params {
                anchor: [-3., 0., 2.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [1., 2.],
                },
                height: 0.75,
                name: "pads".into(),
            },
        },
        feature_pattern::Feature::Pocket {
            params: profile_pocket::Params {
                anchor: [-3., 0., 2.],
                tangent: [1., 0., 0.],
                profile: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [1., 2.],
                },
                termination: profile_pocket::Termination::Through { exit_face: bottom },
                name: "cuts".into(),
            },
        },
    ] {
        let p = plan(
            &m,
            &Operation::FeaturePattern {
                face: top,
                params: feature_pattern::Params {
                    feature,
                    placement: feature_pattern::Placement::Linear {
                        step: [3., 0.],
                        count: 3,
                    },
                },
            },
        )
        .unwrap();
        let actual = gpu.execute(&ctx, &p).unwrap();
        assert_eq!(actual, evaluate_reference(&p).unwrap());
        validate(&actual).unwrap();
        assert_eq!(actual.faces[&top].hole_starts.len(), 3);
        for face in &p.output_roles["walls"] {
            assert_eq!(actual.faces[face].material, 6);
            assert!(actual.game_attributes.colors.contains_key(face));
            assert!(actual.game_attributes.uv1.contains_key(face));
        }
    }
}
