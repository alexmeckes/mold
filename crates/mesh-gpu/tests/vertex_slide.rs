use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn actual_gpu_vertex_slide_matches_attached_attributes_and_snapshot_continuation() {
    let context = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", context.adapter_info());
    let gpu = GpuModelExecutor::new(&context).unwrap();
    for warped in [false, true] {
        let mut source = evaluate_reference(
            &plan(
                &PolyMesh::default(),
                &Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
            )
            .unwrap(),
        )
        .unwrap();
        let face = *source.faces.keys().next().unwrap();
        if warped {
            source.faces.get_mut(&face).unwrap().quad_diagonal = Some(QuadDiagonal::ZeroTwo);
            let corner = *source
                .vertices
                .iter()
                .find(|(_, p)| **p == [1., 1., 0.])
                .unwrap()
                .0;
            source.vertices.get_mut(&corner).unwrap()[2] = 0.25;
        }
        source
            .game_attributes
            .uv1
            .insert(face, source.faces[&face].corner_uvs.clone());
        source.game_attributes.colors.insert(
            face,
            source.faces[&face]
                .corner_uvs
                .iter()
                .map(|uv| [uv[0], uv[1], 0.5, 1.])
                .collect(),
        );
        for edge in source.edges.values_mut() {
            edge.seam = true;
            edge.crease = 0.375;
        }
        let from = *source
            .vertices
            .iter()
            .find(|(_, p)| **p == [-1., -1., 0.])
            .unwrap()
            .0;
        let to = *source
            .vertices
            .iter()
            .find(|(_, p)| **p == [1., -1., 0.])
            .unwrap()
            .0;
        let p = plan(
            &source,
            &Operation::VertexSlide {
                vertices: vec![from],
                rails: vec![[from, to]],
                factor: 0.25,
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
        let next = plan(
            &expected,
            &Operation::VertexSlide {
                vertices: vec![from],
                rails: vec![[from, to]],
                factor: 0.5,
            },
        )
        .unwrap();
        let continued = gpu
            .evaluate_from_snapshot(&context, &snapshot, &next)
            .unwrap()
            .finish(&context)
            .unwrap();
        assert_eq!(continued.mesh(), &evaluate_reference(&next).unwrap());
    }
}
