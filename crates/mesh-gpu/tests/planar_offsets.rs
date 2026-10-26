//! Actual-device construction for joined offsets, bands and empty results.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

#[test]
fn joined_offset_and_band_policies_match_reference_on_device() {
    let ctx = GpuContext::new().unwrap();
    eprintln!("Adapter: {:?}", ctx.adapter_info());
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let mut source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Profile {
                profile: Profile {
                    outer: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [4.; 2],
                    },
                    holes: vec![],
                },
            }),
        )
        .unwrap(),
    )
    .unwrap();
    let face = *source.faces.keys().next().unwrap();
    let n = source.faces[&face].vertices.len();
    source.game_attributes.uv1.insert(face, vec![[7., 8.]; n]);
    source
        .game_attributes
        .colors
        .insert(face, vec![[0.25, 0.5, 0.75, 1.]; n]);
    let run = |operation: Operation| {
        let p = plan(&source, &operation).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let result = gpu.evaluate(&ctx, &p).unwrap().finish(&ctx).unwrap();
        assert_eq!(result.mesh(), &expected);
        validate(result.mesh()).unwrap();
        for (&id, f) in &result.mesh().faces {
            assert_eq!(result.mesh().game_attributes.uv1[&id], f.corner_uvs);
            assert!(
                result.mesh().game_attributes.colors[&id]
                    .iter()
                    .all(|c| *c == [0.25, 0.5, 0.75, 1.])
            );
        }
        assert!(result.mesh().edges.values().all(|e| e.seam));
        result.mesh().clone()
    };
    for join in [
        ProfileOffsetJoin::Miter { limit: 4. },
        ProfileOffsetJoin::Bevel,
        ProfileOffsetJoin::Round { segments: 4 },
    ] {
        assert_eq!(
            run(Operation::ProfileOffsetJoined {
                face,
                params: ProfileOffsetJoinedParams {
                    distance: 0.5,
                    join: join.clone()
                }
            })
            .faces
            .len(),
            1
        );
        let band = run(Operation::ProfileOffsetBand {
            face,
            params: ProfileOffsetBandParams {
                inner_distance: -0.25,
                outer_distance: 0.25,
                join,
            },
        });
        assert_eq!(band.faces.len(), 1);
        assert_eq!(band.faces.values().next().unwrap().hole_starts.len(), 1);
    }
    let gone = run(Operation::ProfileOffsetJoined {
        face,
        params: ProfileOffsetJoinedParams {
            distance: -2.,
            join: ProfileOffsetJoin::Miter { limit: 4. },
        },
    });
    assert!(gone.faces.is_empty());
    assert!(gone.vertices.is_empty());
}
