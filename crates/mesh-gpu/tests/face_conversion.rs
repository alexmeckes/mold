use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;

fn reference(source: &PolyMesh, op: Operation) -> PolyMesh {
    evaluate_reference(&plan(source, &op).unwrap()).unwrap()
}
fn compare(
    ctx: &GpuContext,
    gpu: &GpuModelExecutor,
    source: &PolyMesh,
    op: Operation,
) -> (OperationPlan, PolyMesh) {
    let p = plan(source, &op).unwrap();
    let expected = evaluate_reference(&p).unwrap();
    let actual = gpu.execute(ctx, &p).unwrap();
    assert_eq!(actual, expected);
    validate(&actual).unwrap();
    (p, actual)
}
#[test]
fn actual_gpu_polygon_hole_and_warped_diagonal_conversions_match_full_reference_mesh() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    eprintln!(
        "face conversion actual GPU: {:?}; {}",
        ctx.adapter_info(),
        gpu.backend_name()
    );
    for diagonal in [QuadDiagonal::ZeroTwo, QuadDiagonal::OneThree] {
        let mut source = reference(
            &PolyMesh::default(),
            Operation::Primitive(Primitive::Plane { size: [2.; 2] }),
        );
        let parent = *source.faces.keys().next().unwrap();
        let vertex = source.faces[&parent].vertices[3];
        source.vertices.get_mut(&vertex).unwrap()[2] = 0.5;
        let face = source.faces.get_mut(&parent).unwrap();
        face.quad_diagonal = Some(diagonal);
        face.material = 7;
        face.shading = FaceShading::Smooth;
        face.corner_uvs = vec![[0., 0.], [1., 0.], [0., 0.], [0., 1.]];
        source
            .game_attributes
            .uv1
            .insert(parent, face.corner_uvs.clone());
        source.game_attributes.colors.insert(
            parent,
            vec![
                [0., 0., 0., 1.],
                [1., 0., 0., 1.],
                [0., 1., 0., 1.],
                [0., 0., 1., 1.],
            ],
        );
        for edge in source.edges.values_mut() {
            edge.seam = true;
            edge.crease = 0.625;
        }
        let (p, triangles) = compare(
            &ctx,
            &gpu,
            &source,
            Operation::TriangulateFaces {
                faces: vec![parent],
            },
        );
        assert_eq!(triangles.vertices, source.vertices);
        assert_eq!(triangles.faces.len(), 2);
        let (p, quad) = compare(
            &ctx,
            &gpu,
            &triangles,
            Operation::TrianglesToQuads {
                edges: p.edge_roles["diagonals"].clone(),
            },
        );
        assert_eq!(quad.faces.len(), 1);
        assert_eq!(quad.edges, source.edges);
        assert_eq!(quad.vertices, source.vertices);
        let (_, again) = compare(
            &ctx,
            &gpu,
            &quad,
            Operation::TriangulateFaces {
                faces: p.output_roles["quads"].clone(),
            },
        );
        assert_eq!(again.faces.len(), 2);
        assert_eq!(again.vertices, source.vertices);
    }
    let mut source = reference(
        &PolyMesh::default(),
        Operation::Primitive(Primitive::Profile {
            profile: Profile {
                outer: ProfileShape::Rectangle {
                    center: [0.; 2],
                    size: [6., 4.],
                },
                holes: vec![ProfileHole {
                    name: "vent".into(),
                    shape: ProfileShape::Rectangle {
                        center: [0.; 2],
                        size: [2., 1.],
                    },
                }],
            },
        }),
    );
    let parent = *source.faces.keys().next().unwrap();
    source
        .game_attributes
        .uv1
        .insert(parent, source.faces[&parent].corner_uvs.clone());
    source
        .game_attributes
        .colors
        .insert(parent, vec![[0.2, 0.4, 0.8, 1.]; 8]);
    let (p, out) = compare(
        &ctx,
        &gpu,
        &source,
        Operation::TriangulateFaces {
            faces: vec![parent],
        },
    );
    assert_eq!(out.faces.len(), 8);
    assert_eq!(p.edge_roles["hole.vent"].len(), 4);
    // Independent hole-area expectation (outer 24 minus inner 2).
    let t = triangulate(&out).unwrap();
    let area: f64 = t
        .mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| t.mesh.positions[i as usize].map(f64::from));
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.
        })
        .sum();
    assert!((area - 22.).abs() < 1e-10);
}
