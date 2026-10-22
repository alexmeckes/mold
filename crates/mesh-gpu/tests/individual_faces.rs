use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn actual_gpu_individual_face_recipes_match_reference_and_continue_from_snapshot() {
    let context = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", context.adapter_info());
    let gpu = GpuModelExecutor::new(&context).unwrap();
    let mut source = evaluate_reference(
        &plan(
            &PolyMesh::default(),
            &Operation::Primitive(Primitive::Box { size: [2.; 3] }),
        )
        .unwrap(),
    )
    .unwrap();
    for (&id, face) in &source.faces {
        source
            .game_attributes
            .uv1
            .insert(id, face.corner_uvs.clone());
        source.game_attributes.colors.insert(
            id,
            face.corner_uvs
                .iter()
                .map(|uv| [uv[0], uv[1], 0.25, 1.])
                .collect(),
        );
    }
    let p = plan(
        &source,
        &Operation::InsetFacesIndividual {
            faces: source.faces.keys().copied().collect(),
            distance: 0.25,
        },
    )
    .unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let snapshot = gpu
        .evaluate(&context, &p)
        .unwrap()
        .finish(&context)
        .unwrap();
    assert_eq!(snapshot.mesh(), &expected);
    for (distance, scale) in [(0.5, 1.), (-0.25, 0.75), (0.5, 1.25)] {
        let p = plan(
            &expected,
            &Operation::ExtrudeFacesIndividual {
                faces: p.output_roles["cap"].clone(),
                distance,
                scale,
            },
        )
        .unwrap();
        let reference = evaluate_reference(&p).unwrap();
        let out = gpu
            .evaluate_from_snapshot(&context, &snapshot, &p)
            .unwrap()
            .finish(&context)
            .unwrap();
        assert_eq!(out.mesh(), &reference);
    }
}
