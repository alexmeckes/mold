//! Actual GPU construction of simultaneous edge strips and shared corner patches.
use mesh_gpu::{GpuContext, modeling::GpuModelExecutor};
use mesh_model::*;
fn volume(m: &PolyMesh) -> f64 {
    let triangles = triangulate(m).unwrap();
    triangles
        .mesh
        .triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|i| triangles.mesh.positions[i as usize].map(f64::from));
            (a[0] * (b[1] * c[2] - b[2] * c[1])
                + a[1] * (b[2] * c[0] - b[0] * c[2])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.
        })
        .sum()
}
fn compare(
    gpu: &GpuModelExecutor,
    ctx: &GpuContext,
    source: &PolyMesh,
    edges: Vec<EdgeId>,
    expected_volume: f64,
    corner_count: usize,
) {
    let p = plan(source, &Operation::BevelEdges { edges, width: 0.1 }).unwrap();
    let reference = evaluate_reference(&p).unwrap();
    let candidate = gpu.evaluate(ctx, &p).unwrap();
    let snapshot = candidate.finish(ctx).unwrap();
    let actual = snapshot.mesh();
    assert!(gpu.backend_name().contains("wgpu"));
    assert!(snapshot.stats().geometry_readback_bytes > 0);
    assert_eq!(p.output_roles["corner_faces"].len(), corner_count);
    assert_eq!(actual.faces, reference.faces);
    assert_eq!(actual.edges, reference.edges);
    assert_eq!(actual.next_id, reference.next_id);
    assert_eq!(
        actual.vertices.keys().collect::<Vec<_>>(),
        reference.vertices.keys().collect::<Vec<_>>()
    );
    for (id, position) in &actual.vertices {
        for (axis, value) in position.iter().enumerate() {
            assert!(
                (*value - reference.vertices[id][axis]).abs() <= 2e-6,
                "{id:?} {position:?} vs {:?}",
                reference.vertices[id]
            );
        }
    }
    assert!((volume(actual) - expected_volume).abs() < 2e-5);
    assert!((volume(actual) - volume(&reference)).abs() < 2e-5);
    for axis in 0..3 {
        let low = actual
            .vertices
            .values()
            .map(|p| p[axis])
            .fold(f32::INFINITY, f32::min);
        let high = actual
            .vertices
            .values()
            .map(|p| p[axis])
            .fold(f32::NEG_INFINITY, f32::max);
        let expected = [[-2., 2.], [-1.5, 1.5], [-1., 1.]][axis];
        assert!((low - expected[0]).abs() <= 2e-6 && (high - expected[1]).abs() <= 2e-6);
    }
    for (&face, source_face) in &source.faces {
        assert_eq!(actual.faces[&face].material, source_face.material);
        let expected = &reference.faces[&face];
        assert_eq!(
            actual.faces[&face]
                .corner_uvs
                .iter()
                .flatten()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>(),
            expected
                .corner_uvs
                .iter()
                .flatten()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>()
        );
    }
    for face in &p.output_roles["corner_faces"] {
        assert_eq!(p.provenance[face].len(), 3);
    }
    assert!(spatial::check_intersections(actual).unwrap().is_empty());
    validate(actual).unwrap();
}
#[test]
fn bottom_ring_and_degree_three_corner_construct_on_gpu_with_attributes() {
    let ctx = GpuContext::new().unwrap();
    let gpu = GpuModelExecutor::new(&ctx).unwrap();
    let p = plan(
        &PolyMesh::default(),
        &Operation::Primitive(Primitive::Box { size: [4., 3., 2.] }),
    )
    .unwrap();
    let mut source = gpu.execute(&ctx, &p).unwrap();
    for (&face, polygon) in &mut source.faces {
        polygon.material = face.0 as u32;
        polygon.corner_uvs = polygon
            .vertices
            .iter()
            .map(|v| [source.vertices[v][0], source.vertices[v][1]])
            .collect();
    }
    let ring = source
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.iter().all(|v| source.vertices[v][2] == -1.))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(ring.len(), 4);
    let protected = *source
        .edges
        .iter()
        .find(|(_, e)| e.vertices.iter().all(|v| source.vertices[v][2] == 1.))
        .unwrap()
        .0;
    let mut ring_source = source.clone();
    ring_source.edges.get_mut(&protected).unwrap().seam = true;
    ring_source.edges.get_mut(&protected).unwrap().crease = 0.625;
    let w = 0.1f64;
    compare(
        &gpu,
        &ctx,
        &ring_source,
        ring,
        24. - w * w * (4. + 3.) + 4. * w.powi(3) / 3.,
        0,
    );
    let corner = *source.vertices.keys().next().unwrap();
    let edges = source
        .edges
        .iter()
        .filter(|(_, e)| e.vertices.contains(&corner))
        .map(|(&id, _)| id)
        .collect::<Vec<_>>();
    assert_eq!(edges.len(), 3);
    compare(
        &gpu,
        &ctx,
        &source,
        edges,
        24. - 0.5 * w * w * (4. + 3. + 2.) + 2. * w.powi(3) / 3.,
        1,
    );
}
