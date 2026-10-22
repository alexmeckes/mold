use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
#[test]
fn gpu_segmented_extrusions_match_reference_geometry_attributes_and_continuation() {
    let context = GpuContext::new().unwrap();
    eprintln!("actual GPU adapter: {:?}", context.adapter_info());
    let gpu = GpuModelExecutor::new(&context).unwrap();
    for boundary in [false, true] {
        let primitive = if boundary {
            Primitive::Plane { size: [2.; 2] }
        } else {
            Primitive::Box { size: [2.; 3] }
        };
        let mut source = evaluate_reference(
            &plan(&PolyMesh::default(), &Operation::Primitive(primitive)).unwrap(),
        )
        .unwrap();
        for (&id, f) in &source.faces {
            source.game_attributes.uv1.insert(id, f.corner_uvs.clone());
            source
                .game_attributes
                .colors
                .insert(id, vec![[0.3, 0.5, 0.7, 1.]; f.vertices.len()]);
        }
        let operation = if boundary {
            Operation::ExtrudeEdges {
                edges: source.edges.keys().copied().collect(),
                offset: [0., 0., 1.],
                segments: 3,
            }
        } else {
            Operation::ExtrudeRegionTransform {
                faces: select_normal(&source, [0., 0., 1.], 0.999).unwrap(),
                params: region_extrude_transform::Params {
                    offset: [0., 0., 1.],
                    scale: [0.75, 1.25],
                    twist_degrees: 30.,
                    segments: 3,
                    pivot: [0., 0., 1.],
                    tangent: [1., 0., 0.],
                },
            }
        };
        let p = plan(&source, &operation).unwrap();
        let expected = evaluate_reference(&p).unwrap();
        let snapshot = gpu
            .evaluate(&context, &p)
            .unwrap()
            .finish(&context)
            .unwrap();
        assert_eq!(snapshot.mesh(), &expected);
        let next = plan(
            &expected,
            &Operation::Transform {
                vertices: expected.vertices.keys().copied().collect(),
                matrix: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
                offset: [2., 0., 0.],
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
